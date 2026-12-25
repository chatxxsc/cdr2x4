// cdr2x4.js —— CorelDRAW 高版本 .cdr → X4(1400) 降级转换，wasm 网页入口的 JS 胶水（零依赖）
//
// 本文件是「经典脚本」写法（无 import/export），因此：
//   - 可以直接 <script src="cdr2x4.js"></script> 引入（含 file:// 双击打开场景）；
//   - 也可以通过 cdr2x4.mjs 以 ES Module 方式引入：
//       import { createConverter } from './cdr2x4.mjs';
//   两种方式都会得到 globalThis.CDR2X4 = { createConverter, loadModule }。
//
// 用法：
//   const conv = await CDR2X4.createConverter();          // 自动加载同目录 cdr2x4.wasm
//   const conv = await CDR2X4.createConverter({ wasmUrl: '/static/cdr/cdr2x4.wasm' });
//   const conv = await CDR2X4.createConverter({ bytes: wasmBytes });   // 自行提供 wasm 字节
//   const out = conv.convert(src, onProgress);            // 同步；返回 X4 .cdr 字节；失败 throw Error
//   const svg = conv.svg(src, onProgress);                // 同步；返回只含曲线/路径对象的 SVG 文本（mm 实尺）
//   const out = await conv.convertAsync(src, onProgress); // 异步：优先放进 Web Worker 跑（主线程可刷新 UI），失败退回主线程
//   const svg = await conv.svgAsync(src, onProgress);     // 同上
//
//   进度回调 onProgress(stage, permille)：
//     stage   阶段编号：1=读取解压 ZIP 2=解析文档结构 3=转换对象数据 4=生成 X4 文档流
//                      5=压缩打包 6=写入 ZIP 包 7=导出 SVG
//     permille 本次调用的总进度千分比 0..=1000（单调递增；同一 (stage, permille) 只回调一次）
//
// wasm ABI（rust/src/wasm.rs）：
//   cdr_alloc(len) -> ptr                分配 len 字节输入缓冲
//   cdr_free(ptr, len)                   释放（len 为分配时的字节数）
//   cdr_convert(srcPtr, srcLen) -> ptr   返回 [status u32][payloadLen u32][payload...]
//                                         status=0: payload 为 X4 文件；status=1: payload 为 UTF-8 错误信息
//   cdr_svg(srcPtr, srcLen) -> ptr       同约定；status=0 时 payload 为 UTF-8 SVG 文本
// wasm 导入（rust/src/progress.rs）：
//   env.cdr_progress(stage: i32, permille: i32)   转换过程中由 wasm 回调
(function (root) {
    'use strict';

    // 本脚本自身的 URL（经典脚本下可取到；ESM 包装器或 Node 下为 null，退回 document.baseURI）
    var SELF_URL = (typeof document !== 'undefined' && document.currentScript && document.currentScript.src) || null;

    function defaultWasmUrl() {
        var base = SELF_URL || (typeof document !== 'undefined' ? document.baseURI : null);
        if (!base) return 'cdr2x4.wasm';
        try { return new URL('cdr2x4.wasm', base).href; } catch (e) { return 'cdr2x4.wasm'; }
    }

    function loadClassicScript(url) {
        return new Promise(function (resolve, reject) {
            if (typeof document === 'undefined') return reject(new Error('非浏览器环境'));
            var s = document.createElement('script');
            s.src = url;
            s.onload = function () { resolve(); };
            s.onerror = function () { reject(new Error('加载 ' + url + ' 失败')); };
            document.head.appendChild(s);
        });
    }

    function b64ToBytes(b64) {
        b64 = String(b64).replace(/\s+/g, '');
        if (typeof atob === 'function') {
            var s = atob(b64), u = new Uint8Array(s.length);
            for (var i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
            return u;
        }
        /* istanbul ignore next */
        return new Uint8Array(Buffer.from(b64, 'base64'));
    }

    // 取 wasm 字节：优先 fetch；file:// 等 fetch 不可用时，退回同目录 cdr2x4.wasm.js（base64 内嵌版）
    async function fetchWasmBytes(wasmUrl) {
        if (typeof fetch === 'function') {
            try {
                var resp = await fetch(wasmUrl);
                if (resp.ok) return new Uint8Array(await resp.arrayBuffer());
            } catch (e) { /* file:// 下会抛错，走下面的内嵌回退 */ }
        }
        if (!root.CDR2X4_WASM_B64 && typeof document !== 'undefined') {
            var emb = new URL('cdr2x4.wasm.js', wasmUrl || defaultWasmUrl()).href;
            try { await loadClassicScript(emb); } catch (e) { /* 忽略，下面统一报错 */ }
        }
        if (root.CDR2X4_WASM_B64) return b64ToBytes(root.CDR2X4_WASM_B64);
        throw new Error('无法加载 wasm：' + wasmUrl + '（file:// 下请确认同目录存在 cdr2x4.wasm.js，或改用 HTTP 服务访问）');
    }

    /**
     * 底层模块句柄（一般用不到，供生产集成时自定义调度/内存池）。
     * 返回 { exports, memory, bytes, setProgress(cb) }。
     */
    async function loadModule(opts) {
        opts = opts || {};
        var wasmUrl = opts.wasmUrl || defaultWasmUrl();
        var bytes = opts.bytes ? (opts.bytes instanceof Uint8Array ? opts.bytes : new Uint8Array(opts.bytes)) : null;
        if (!bytes) bytes = await fetchWasmBytes(wasmUrl);
        var mod = await WebAssembly.compile(bytes);
        var prog = { cb: null };
        var imports = {
            env: {
                cdr_progress: function (stage, permille) {
                    var cb = prog.cb;
                    if (cb) { try { cb(stage, permille); } catch (e) { /* 回调异常不影响转换 */ } }
                },
            },
        };
        var inst = await WebAssembly.instantiate(mod, imports);
        var ex = inst.exports || inst.instance.exports;
        return {
            exports: ex,
            memory: ex.memory,
            bytes: bytes,
            setProgress: function (cb) { prog.cb = typeof cb === 'function' ? cb : null; },
        };
    }

    // ------------------------------------------------------------------ Web Worker 主体
    //
    // 必须完全自包含（不能引用外层闭包变量）：通过 Function.prototype.toString() 把源码塞进 Blob 起 Worker，
    // 这样 file:// 双击打开（无法 new Worker('相对文件.js')）的场景也能用。
    function cdrWorkerMain(self) {
        var ex = null, memory = null;
        var dec = new TextDecoder('utf-8');
        function init(wasmBytes) {
            return WebAssembly.instantiate(wasmBytes, {
                env: {
                    cdr_progress: function (stage, permille) {
                        self.postMessage({ type: 'progress', stage: stage, permille: permille });
                    },
                },
            }).then(function (inst) {
                ex = inst.exports || (inst.instance && inst.instance.exports);
                memory = ex.memory;
            });
        }
        function invoke(fnName, src) {
            var n = src.length;
            var inPtr = ex.cdr_alloc(n) >>> 0;
            if (!inPtr) throw new Error('wasm 内存分配失败（输入 ' + n + ' B）');
            var outPtr = 0, outLen = 0;
            try {
                new Uint8Array(memory.buffer, inPtr, n).set(src);
                outPtr = ex[fnName](inPtr, n) >>> 0;
                if (!outPtr) throw new Error('wasm 输出分配失败');
                var head = new DataView(memory.buffer, outPtr, 8);
                var status = head.getUint32(0, true);
                var plen = head.getUint32(4, true);
                outLen = 8 + plen;
                var payload = new Uint8Array(memory.buffer, outPtr + 8, plen);
                if (status !== 0) throw new Error(dec.decode(payload));
                if (fnName === 'cdr_svg') return { text: dec.decode(payload) };
                var out = new Uint8Array(plen);
                out.set(payload);
                return { buf: out.buffer };
            } finally {
                try { ex.cdr_free(inPtr, n); } catch (e1) { /* ignore */ }
                if (outPtr) { try { ex.cdr_free(outPtr, outLen); } catch (e2) { /* ignore */ } }
            }
        }
        self.onmessage = function (ev) {
            var msg = ev.data || {};
            var ready;
            if (ex) ready = Promise.resolve();
            else if (msg.wasm) ready = init(msg.wasm);
            else { self.postMessage({ type: 'done', ok: false, error: 'worker 未收到 wasm 字节' }); return; }
            ready.then(function () {
                var r = invoke(msg.fn, new Uint8Array(msg.src));
                if (r.text !== undefined) {
                    self.postMessage({ type: 'done', ok: true, isText: true, text: r.text });
                } else {
                    self.postMessage({ type: 'done', ok: true, isText: false, buf: r.buf }, [r.buf]);
                }
            }).catch(function (e) {
                self.postMessage({ type: 'done', ok: false, error: String((e && e.message) || e) });
            });
        };
    }

    var WORKER_SRC = '(' + cdrWorkerMain.toString() + ')(self);';

    /**
     * 创建转换器。
     * @param {{wasmUrl?:string, bytes?:ArrayBuffer|Uint8Array, worker?:boolean}} [opts]
     *        worker: 默认 true。设为 false 可禁用 Worker，让 *Async 方法退回主线程分拍执行。
     */
    async function createConverter(opts) {
        opts = opts || {};
        var m = await loadModule(opts);
        var ex = m.exports, memory = m.memory;
        var wasmBytes = m.bytes;
        if (typeof ex.cdr_convert !== 'function') throw new Error('wasm 缺少 cdr_convert 导出，产物不匹配');

        var dec = new TextDecoder('utf-8');

        // 统一调用约定：wasm 导出 fn(srcPtr, srcLen) -> [status u32][payloadLen u32][payload...]
        function invoke(fnName, src) {
            if (!(src instanceof Uint8Array)) {
                throw new TypeError(fnName + ' 需要 Uint8Array（源 .cdr 文件字节）');
            }
            var fn = ex[fnName];
            if (typeof fn !== 'function') throw new Error('wasm 缺少 ' + fnName + ' 导出，产物不匹配');
            var n = src.length;
            var inPtr = ex.cdr_alloc(n) >>> 0;
            if (!inPtr) throw new Error('wasm 内存分配失败（输入 ' + n + ' B）');
            var outPtr = 0;
            var outLen = 0;
            try {
                new Uint8Array(memory.buffer, inPtr, n).set(src); // 分配后 memory 可能已扩容，须重新取 buffer
                outPtr = fn(inPtr, n) >>> 0;
                if (!outPtr) throw new Error('wasm 输出分配失败');
                var head = new DataView(memory.buffer, outPtr, 8);
                var status = head.getUint32(0, true);
                var plen = head.getUint32(4, true);
                outLen = 8 + plen;
                var payload = new Uint8Array(memory.buffer, outPtr + 8, plen);
                if (status !== 0) {
                    throw new Error(dec.decode(payload));
                }
                var out = new Uint8Array(plen);
                out.set(payload);
                return out;
            } finally {
                try { ex.cdr_free(inPtr, n); } catch (e1) { /* ignore */ }
                if (outPtr) {
                    try { ex.cdr_free(outPtr, outLen); } catch (e2) { /* ignore */ }
                }
            }
        }

        function wrapErr(prefix, e) {
            return new Error(prefix + (e && e.message ? e.message : e));
        }

        /** 源 .cdr → X4 .cdr 文件字节；失败 throw Error。同步（阻塞当前线程）；onProgress 可选。 */
        function convert(src, onProgress) {
            m.setProgress(onProgress);
            try {
                return invoke('cdr_convert', src);
            } catch (e) {
                throw wrapErr('转换失败: ', e);
            } finally {
                m.setProgress(null);
            }
        }

        /**
         * 源 .cdr → SVG 文本（只含曲线/路径对象的纯 <path> SVG，单位 mm，1:1 实际尺寸，供 Illustrator / 画布粘贴）。
         * 位图、文字（非曲线）、渐变、描边不在导出范围。同步；onProgress 可选。
         */
        function svg(src, onProgress) {
            m.setProgress(onProgress);
            try {
                return dec.decode(invoke('cdr_svg', src));
            } catch (e) {
                throw wrapErr('SVG 导出失败: ', e);
            } finally {
                m.setProgress(null);
            }
        }

        // ----- 异步调度：优先用常驻 Web Worker（主线程不卡，进度条能实时动）；不可用/失败则退回主线程
        var wk = null; // { w, busy, sentWasm, onProgress, resolve, reject }

        function killWorker(reason) {
            if (!wk) return;
            var w = wk;
            wk = null;
            try { w.w.terminate(); } catch (e) { /* ignore */ }
            if (w.busy) {
                w.busy = false;
                var rej = w.reject;
                w.resolve = w.reject = w.onProgress = null;
                if (rej) rej(reason || new Error('worker 已终止'));
            }
        }

        function ensureWorker() {
            if (wk) return wk;
            if (opts.worker === false) return null;
            if (typeof Worker === 'undefined' || typeof Blob === 'undefined' || typeof URL === 'undefined' || !URL.createObjectURL) return null;
            var blobUrl = null;
            try {
                var blob = new Blob([WORKER_SRC], { type: 'text/javascript' });
                blobUrl = URL.createObjectURL(blob);
                var w = new Worker(blobUrl);
                var st = { w: w, busy: false, sentWasm: false, onProgress: null, resolve: null, reject: null };
                w.onmessage = function (ev) {
                    if (wk !== st) return;
                    var d = ev.data || {};
                    if (d.type === 'progress') {
                        var pcb = st.onProgress;
                        if (pcb) { try { pcb(d.stage, d.permille); } catch (e) { /* ignore */ } }
                        return;
                    }
                    if (d.type === 'done') {
                        var res = st.resolve, rej = st.reject, fnName = st.fn;
                        st.busy = false; st.resolve = st.reject = st.onProgress = st.fn = null;
                        if (!res) return;
                        if (d.ok) res(d.isText ? d.text : new Uint8Array(d.buf));
                        else rej(new Error((fnName === 'cdr_svg' ? 'SVG 导出失败: ' : '转换失败: ') + d.error));
                    }
                };
                w.onerror = function (ev) {
                    if (wk !== st) return;
                    try { if (ev && ev.preventDefault) ev.preventDefault(); } catch (e) { /* ignore */ }
                    killWorker(new Error('worker 运行出错：' + ((ev && ev.message) || '未知错误')));
                };
                wk = st;
                return st;
            } catch (e) {
                try { if (blobUrl) URL.revokeObjectURL(blobUrl); } catch (e2) { /* ignore */ }
                return null;
            }
        }

        function runInWorker(fnName, src, onProgress) {
            var st = ensureWorker();
            if (!st || st.busy) return null; // 交给调用方走同步回退
            return new Promise(function (resolve, reject) {
                var buf;
                try { buf = src.slice().buffer; } catch (e) { reject(e); return; }
                var transfer = [buf];
                var msg = { type: 'run', fn: fnName, src: buf };
                if (!st.sentWasm) {
                    var wb;
                    try { wb = wasmBytes.slice().buffer; } catch (e) { reject(e); return; }
                    msg.wasm = wb;
                    transfer.push(wb);
                    st.sentWasm = true;
                }
                st.busy = true;
                st.fn = fnName;
                st.onProgress = typeof onProgress === 'function' ? onProgress : null;
                st.resolve = resolve;
                st.reject = reject;
                try {
                    st.w.postMessage(msg, transfer);
                } catch (e) {
                    st.busy = false; st.resolve = st.reject = st.onProgress = null;
                    st.sentWasm = false;
                    reject(e);
                }
            });
        }

        // 主线程回退：先让出一拍再同步算（进度回调仍然会来，但期间页面不重绘）
        function runInline(fnName, src, onProgress) {
            return new Promise(function (resolve, reject) {
                setTimeout(function () {
                    try {
                        resolve(fnName === 'cdr_svg' ? svg(src, onProgress) : convert(src, onProgress));
                    } catch (e) { reject(e); }
                }, 0);
            });
        }

        function runAsync(fnName, src, onProgress) {
            if (!(src instanceof Uint8Array)) {
                return Promise.reject(new TypeError(fnName + ' 需要 Uint8Array（源 .cdr 文件字节）'));
            }
            var p = null;
            try { p = runInWorker(fnName, src, onProgress); } catch (e) { p = null; }
            if (p) {
                return p.catch(function (e) {
                    var msg = (e && e.message) || '';
                    // 业务错误（wasm 返回的报错）直接抛；worker 基础设施故障 → 退回主线程重试
                    if (msg.indexOf('转换失败') === 0 || msg.indexOf('SVG 导出失败') === 0) throw e;
                    return runInline(fnName, src, onProgress);
                });
            }
            return runInline(fnName, src, onProgress);
        }

        /** 异步转换（优先 Web Worker；onProgress(stage, permille) 实时回调）。 */
        function convertAsync(src, onProgress) {
            return runAsync('cdr_convert', src, onProgress);
        }

        /** 异步 SVG 导出（优先 Web Worker；onProgress(stage, permille) 实时回调）。 */
        function svgAsync(src, onProgress) {
            return runAsync('cdr_svg', src, onProgress);
        }

        return {
            convert: convert,
            convertAsync: convertAsync,
            svg: svg,
            svgAsync: svgAsync,
            /** 释放常驻 Worker（生产集成里销毁页面/实例时调用） */
            dispose: function () { killWorker(); },
            version: 'cdr2x4-wasm/0.3.0',
        };
    }

    var api = { createConverter: createConverter, loadModule: loadModule, defaultWasmUrl: defaultWasmUrl };
    root.CDR2X4 = api;
    if (typeof module !== 'undefined' && module.exports) module.exports = api;
})(typeof globalThis !== 'undefined' ? globalThis : typeof window !== 'undefined' ? window : this);