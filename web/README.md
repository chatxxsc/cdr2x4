# cdr2x4・Web (wasm) 版部署与集成说明

把高版本 CorelDRAW `.cdr`（12～2024）降级成 X4（1400）`.cdr` 的纯前端实现：Rust 编译为 WebAssembly，**零依赖、无 wasm-bindgen、无网络请求**，文件不出浏览器。

> 另外也支持**本身就是 X4(1400) 的 .cdr**（无 `content/root.dat` 的原生布局）：`convert()` 原样字节透传（UI 行显示「已是 X4」标签 + 「已是 X4(1400)，原样输出」），`svg()` 照常解 `content/riffData.cdr` 里的 CPng doc/table 导出路径。

## 目录内容



| 文件               | 说明                                                                                              |
| ---------------- | ----------------------------------------------------------------------------------------------- |
| `cdr2x4.wasm`    | 编译产物（约 1.5 MB，**唯一导入** `env.cdr_progress(stage, permille)` 用于进度回调，`cdr2x4.js` 已内置提供）                                                                     |
| `cdr2x4.js`      | JS 胶水（**经典脚本**写法，零依赖；浏览器 `<script src>` 直接引、Node 可 require；挂到 `globalThis.CDR2X4`；同步 `convert/svg` + 异步 Worker `convertAsync/svgAsync`，均带进度回调）              |
| `cdr2x4.mjs`     | ES Module 包装器：`import { createConverter } from './cdr2x4.mjs'`（给打包器 / 现代前端工程用）                  |
| `cdr2x4.wasm.js` | `cdr2x4.wasm` 的 base64 内嵌版（约 2 MB），**仅在&#x20;**`file://`**&#x20;等无法 fetch 时自动回退加载**；HTTP 部署可不上传 |
| `index.html`     | 演示页：拖拽 / 点击选择（多选）→ **后台 Worker 转换 + 精确进度条（百分比 / 阶段 / 已用时间）** → 下载 `.X4.cdr`；页面下方另有 **SVG 路径导出模块**（转换完成后自动生成，只含曲线/路径对象，带进度条、渲染效果图、「复制 SVG」按钮 + 下载）；HTTP 与直接双击 `file://` 打开都可用                                 |
| `test_wasm.mjs`  | Node 18+ 验证脚本：wasm 输出与 Rust CLI 输出逐条目比对（走 `cdr2x4.mjs`）                                         |
| `test_svg.mjs`   | Node 18+ 验证脚本：`conv.svg()` 输出与 Rust CLI `--svg` 输出逐字节比对                                         |
| `test_ui_e2e.mjs` | CDP 驱动无头 Edge 打开 `index.html`，模拟拖入 `10.28锦旗.cdr`，验证 SVG 模块内容与「复制 SVG」真实点击可用（依赖本机 Edge 与 `F:/Temp/Zworld` 样本） |
| `test_progress_e2e.mjs` | CDP 驱动无头 Edge 打开 `index.html`，拖入样本后每 ~120ms 采样进度条宽度/百分比/阶段名，验证 Worker 生效（主线程不卡、百分比单调推进）并抓中途/终态截图：`node test_progress_e2e.mjs [样本.cdr] [截图前缀]` |

## 两种打开方式



| 方式                           | 需要的文件                                        | 说明                                                                                                                     |
| ---------------------------- | -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| HTTP (S) 部署（生产推荐）            | `cdr2x4.js` + `cdr2x4.wasm`（`cdr2x4.mjs` 可选） | `createConverter()` 直接 `fetch('./cdr2x4.wasm')`；`cdr2x4.wasm.js` 不会被请求                                                 |
| 直接双击 `index.html`（`file://`） | `cdr2x4.js` + `cdr2x4.wasm.js`               | `file://` 下浏览器禁止 `fetch` 本地文件、也禁止 ES Module；页面用经典 `<script>`，胶水检测到 fetch 不可用后自动注入同目录 `cdr2x4.wasm.js` 解码。全离线可用，无需任何服务器 |

## 部署（线下生产）

把 `cdr2x4.wasm`、`cdr2x4.js`（以及可选的 `cdr2x4.mjs`）拷进你的静态资源目录（与页面同源即可），`index.html` 可整页直接用，也可以只拿它的逻辑嵌入现有页面：



```
// 方式 A：经典脚本（<script src="/static/cdr/cdr2x4.js"></script>，不需要构建工具）
const conv = await CDR2X4.createConverter();     // 默认取同目录 cdr2x4.wasm

// 方式 B：ES Module
import { createConverter } from './cdr2x4.mjs';
const conv = await createConverter();            // 默认取同目录 cdr2x4.wasm
// 或：createConverter({ wasmUrl: '/static/cdr/cdr2x4.wasm' })
// 或：createConverter({ bytes: new Uint8Array(arrayBuffer) })   // 自行 fetch，便于做缓存/预加载

const src = new Uint8Array(await file.arrayBuffer());
const out = conv.convert(src);                   // 同步：Uint8Array，即 X4 .cdr 文件内容；失败会 throw Error
const blob = new Blob([out], { type: 'application/x-vnd.corel.draw.document+zip' });

// 推荐：异步（内部用 Web Worker，主线程不卡；进度回调实时刷新 UI）
const out2 = await conv.convertAsync(src, (stage, permille) => {
    // stage: 1 读取解压 ZIP / 2 解析文档结构 / 3 转换对象数据 / 4 生成 X4 文档流 / 5 压缩打包 / 6 写入 ZIP 包 / 7 导出 SVG
    // permille: 本次调用总进度 0..1000（单调递增）
    console.log(stage, (permille / 10).toFixed(0) + '%');
});
const out3 = conv.convert(src, onProgress);      // 同步版本同样支持进度回调（但阻塞期间页面不重绘，一般用 convertAsync）

// 可选：只导出 CDR 里的路径类对象（曲线）为 SVG 文本（mm 实尺、纯 <path>），用于粘贴进 Illustrator / 画布
const svgText = conv.svg(src);                   // 同步：string；失败 throw Error
const svgText2 = await conv.svgAsync(src, (stage, permille) => {});   // 异步 Worker 版
```

## 进度回调 + Web Worker（新增）

* **进度来源是真实计算进度**，不是定时器估算：Rust 侧 `rust/src/progress.rs` 在各阶段打点，经 wasm 导入 `env.cdr_progress(stage: i32, permille: i32)` 回调 JS（`cdr2x4.js` 实例化时注入）。
* 阶段编号（`stage`，两侧同表）：`1` 读取解压 ZIP（按条目解压后大小加权）、`2` 解析文档结构（建树 / bmpt / 字体表）、`3` 转换对象数据（逐条记录）、`4` 生成 X4 文档流（按字节）、`5` 压缩打包（zlib 每 128 KB）、`6` 写入 ZIP 包（deflate 每 128 KB）、`7` 导出 SVG（逐节点）。
* 进度区间（千分比，整次调用 0..1000）：`1`: 0–100，`2`: 100–112，`3`: 112–380，`4`: 380–420，`5`: 420–900，`6`: 900–1000；`convert_to_svg` 重建 doc 流后跳过 5/6，直接给 `7`: 420–1000（已是 X4 的输入：`1`: 0–100 → `7`: 100–1000）。
* 同步 `convert(src, onProgress)` / `svg(src, onProgress)`；异步 `convertAsync(src, onProgress)` / `svgAsync(src, onProgress)` 优先用**常驻 Web Worker**（worker 源码用 `Blob` + `Function.toString()` 内嵌，`file://` 下也能起；首次消息把 wasm 字节一起传过去），Worker 不可用或中途崩溃自动退回主线程执行；`conv.dispose()` 回收 Worker；`createConverter({ worker: false })` 可强制主线程模式。
* 顺带提速：`convert_to_svg` 高版本路径改用 `doc::convert_doc`（不再白做一遍 zlib 打包 + zip 重写），高档 55 MB 样本 SVG 导出 wasm 侧由 ~7.6 s 降到 **1.1 s**。
* 页面表现：文件行进度条变成确定性推进（宽度按百分比过渡）+「`44% · 压缩打包 · 0.6s`」（百分比 · 阶段名 · 已用时间；100 ms 计时器保证阶段内没有新事件时耗时也在走）；SVG 模块副标题同步显示「正在导出 SVG… 38% · 压缩打包 · 2.1s」+ 模块内进度条；页脚版本 `cdr2x4-wasm/0.3.0`。
* 实测（`web/test_progress_e2e.mjs`，CDP 无头 Edge，`file://` 直开）：60x90 样本 3.1 s 采到 17 个不同百分比（43→89，单调不减）、高档 55 MB 样本 8.7 s 采到 39 个样本（10→90，历经解析文档结构 → 压缩打包 → 写入 ZIP 包）；中途截图 `shot_progress_row.png` / `shot_progress_hd_row.png`；坏文件经 Worker 仍正确报「转换失败: zip: 找不到 EOCD」。

## SVG 路径导出（新增）

* 口径：**只导出路径类对象**——CDR 里 `loda chunkType=3` 的曲线（文字若已「转曲」也是曲线，会一起导出）；位图（锦旗底图等）、未转曲文字、渐变/图案填充、描边**不在导出范围**。
* 输入兼容：高版本源（1600+，`content/root.dat` 布局，先重建 X4 doc 流）与**已是 X4 的 .cdr**（无 root.dat，直接从 `content/riffData.cdr` 的 CPng blob 解出 doc 流 + 大小表）两条路径都支持。
* 输出：`<svg xmlns=... viewBox="minx miny w h" width="Wmm" height="Hmm">` + `<g fill-rule="evenodd">` + 按原 z 序逐条 `<path fill="#rrggbb" d="M/L/C/Z…"/>`；坐标 = 文档世界坐标 ×25.4（毫米实尺），Y 翻转成 SVG 向下；viewBox 为全部路径的内容包围盒 + 0.5 mm 边距。
* 颜色：只读 fild 的纯色填充（CMYK model 2→0..100、3/17→0..255、RGB、GRAY → `#rrggbb`）；其它填充类型输出 `fill="none"` / `#000000` 兜底。
* UI：`index.html` 转换成功后自动对同一份源字节在后台 Worker 再跑一次 SVG 导出（只重建 doc 流、不做 zlib 打包与写包，比一次完整转换快，55 MB 样本约 1 秒），SVG 模块副标题实时显示「正在导出 SVG… 百分比 · 阶段 · 耗时」+ 进度条；完成后显示路径条数、大小、耗时 + 「复制 SVG」（优先 `navigator.clipboard.writeText`，失败自动回退到临时 textarea 选中 + `execCommand('copy')`）+ 「下载 .svg」+ **下方 SVG 渲染效果图**（用 `blob:` URL 的 `<img>` 直接渲染导出结果，缩放适配 320px 高的白底预览框，所见即粘贴进 Illustrator 的路径内容）。
* 各语言入口：JS 胶水 `conv.svg(src)` / `conv.svgAsync(src)`；wasm 导出 `cdr_svg(srcPtr, srcLen)`；CLI `cdr2x4 --svg <源.cdr> [输出.svg]`；库函数 `cdr2x4::convert_to_svg(src) -> Result<String, String>`；Rust 实现见 `rust/src/svg.rs`。

注意事项：



* HTTP 部署时建议服务器给 `.wasm` 配 `Content-Type: application/wasm`（不配也能跑，只会多一条控制台警告）。

* 也可以不挂页面，把它当 Node 端的无头转换器用（`web/test_wasm.mjs` 就是例子，`createConverter({bytes})` 传 wasm 字节即可）。

* ~~转换是**同步 CPU 计算**，大文件（50 MB 级）期间页面会卡住约 8～15 秒~~：`index.html` 现用 `convertAsync/svgAsync`（常驻 Web Worker）跑转换，主线程保持流畅并实时显示阶段进度；任务仍走串行队列（多文件依次转，避免并发把内存打满）。若你的集成直接用同步 `convert()`，则仍是阻塞调用。

* 内存：wasm32 线性内存峰值约为源文件的 15～20 倍（55 MB 样本实测约 1.1 GB 峰值），桌面浏览器 64 位均无压力；移动端建议限制单文件 ≤ 30 MB。

* 浏览器要求：支持 WebAssembly 的任何现代浏览器（Chrome/Edge 90+、Safari 15+、Firefox 90+）。

* 页面布局要点：拖拽区是 `<label for="file">`，CSS 必须 `display:block`（label 默认 inline 会导致卡片塌陷、错位）；点击选文件靠 label 原生激活，**不要**用 JS `input.click()`（input 在 label 内时 click 会冒泡回来造成递归，选择框打不开）。

## 与后端 / 生产流程集成



* **纯前端方案**：页面里 `convert()` 后 `POST` 自己的接口或 `a[download]` 落盘，后端零改动。

* **服务端方案**：同一份 Rust 代码同时编出 CLI / 库 `cdr2x4`（`rust/target/release/cdr2x4.exe <src.cdr> [out.X4.cdr]`）与 `cdylib` 动态库 `cdr2x4.dll`；该 dll 导出同一套 C ABI `cdr_alloc / cdr_convert / cdr_free`（`rust/src/wasm.rs`），其它语言可直接 `LoadLibrary` / `dlopen` 调用。

## 重新构建



```
cd rust
cargo build --release                                   # 本地 CLI: target/release/cdr2x4.exe
cargo build --release --target wasm32-unknown-unknown   # wasm: target/wasm32-unknown-unknown/release/cdr2x4.wasm
Copy-Item target\wasm32-unknown-unknown\release\cdr2x4.wasm ..\web\cdr2x4.wasm -Force

# 重新生成 base64 内嵌版（改了 wasm 后必须重跑这一步）
cd ..\web
$b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\cdr2x4.wasm"))
[IO.File]::WriteAllText("$PWD\cdr2x4.wasm.js", 'globalThis.CDR2X4_WASM_B64="' + $b64 + '";', [Text.UTF8Encoding]::new($false))
```

wasm 目标只需 `rustup target add wasm32-unknown-unknown`，无需 wasm-pack /wasm-bindgen/ Emscripten。

## wasm 导出 ABI（`rust/src/wasm.rs`）



| 导出                            | 签名                              | 说明                                                                                                                                                           |
| ----------------------------- | ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `memory`                      | —                               | 线性内存                                                                                                                                                         |
| `cdr_alloc(len)`              | `(usize) -> *mut u8`            | 分配输入缓冲（清零）                                                                                                                                                   |
| `cdr_free(ptr, len)`          | `(*mut u8, usize)`              | 释放（`len` 为当初分配的字节数）                                                                                                                                          |
| `cdr_convert(srcPtr, srcLen)` | `(*const u8, usize) -> *mut u8` | 返回 `[status u32][payloadLen u32][payload…]`：status=0 时 payload 是 X4 文件字节；status=1 时是 UTF-8 错误信息。结果缓冲总长 `8 + payloadLen`，用 `cdr_free(ptr, 8 + payloadLen)` 释放 |
| `cdr_svg(srcPtr, srcLen)`     | `(*const u8, usize) -> *mut u8` | 同返回约定：status=0 时 payload 是 UTF-8 的 SVG 文本（只含曲线路径）；status=1 时是错误信息 |

调用要点：`cdr_alloc` 之后必须先重新取 `memory.buffer` 再写入（分配可能触发内存扩容导致旧 ArrayBuffer 失效）；`cdr2x4.js` 已处理。

## 已验证



* 三样本（10.28 锦旗 / 60x90cm 锦旗各一面 / 高档锦旗 + 锦盒）wasm 输出与 Rust CLI 输出**逐条目完全一致**（仅 zip 头里的时间戳字节不同，属业务无关差异）。

* wasm 输出的 `高档锦旗+锦盒.X4.cdr` 在 CorelDRAW X4 中实测正常打开：1 页 7 个对象（含 6 个文字对象 + 1 个位图），文字、字体、位置正确。

* `index.html` 在 Edge 159 无头模式下两条路径都走通：


  * HTTP：只请求 `cdr2x4.js` + `cdr2x4.wasm` → 点拖拽区弹出文件框 → 选 `10.28锦旗.cdr` → 0.4 s 完成 → 下载 blob 2,432,656 B；

  * `file://` 直开：自动回退 `cdr2x4.wasm.js` → 点拖拽区弹出文件框 → 同样 0.4 s 完成 → 下载 2,432,656 B；拖拽区渲染为整宽 820×119 卡片（`display:block`，居中）。

* SVG 导出（`web/test_svg.mjs`）：三样本的 wasm `conv.svg()` 与 Rust CLI `--svg` 输出、Python 原型（`src_python/cdr2svg.py`）输出**逐字节一致**；路径数 10.28 = 239（225 黄 + 8 黑 + 6 暗红）、60x90cm = 19（全黄）、高档锦旗 + 锦盒 = 1（黄，两个同心圆成环）。颜色/尺寸与 CorelDRAW X4 COM 读取的形状填充统计、窗口截图（`out_svg/corel_1028.png` / `corel_6090.png`）目检一致。

* 网页 SVG 模块（`web/test_ui_e2e.mjs`，CDP 驱动无头 Edge，`file://` 直开）：拖入 `10.28锦旗.cdr` → 0.4 s 完成 X4 → 自动导出 SVG（239 条路径 · 1.35 MB · 0.5 s）→ 模块副标题统计正确、预览框 `<img>`（blob URL）加载出固有尺寸 1710×376、缩放适应 786×320 预览框、下载名 `10.28锦旗.svg` → CDP 真实鼠标点击「复制 SVG」→ toast 显示「SVG 已复制，去 Illustrator 里直接 Ctrl+V 粘贴」（走 `navigator.clipboard.writeText`；非用户手势的脚本点击会自动回退到临时 textarea + `execCommand('copy')`）。`60x90cm锦旗各一面.cdr` 同样通过（19 条路径 · 366.9 KB · 2.4 s，效果图 4766×2693 缩放为 527×298 渲染）。页脚版本 `cdr2x4-wasm/0.2.0`。

* **X4 原生样本** `言传身教  良师益友_转曲.cdr`（v1400，RIFF `CDRE` + `CPng` doc/table，无 `content/root.dat`）：
  - CLI / wasm `convert()`：**原样字节透传**（404,974 B 不变，`test_wasm.mjs` 输出 `PASSTHROUGH IDENTICAL(原样透传)`）；网页行显示「已是 X4」标签 + 「已是 X4(1400)，原样输出 · 395.5 KB」；
  - SVG：wasm `conv.svg()` = Rust CLI `--svg` = Python 原型输出逐字节一致，**11 条路径全部为黄 `#ffff00`**、159.0 KB、viewBox 110.856×173.915 mm；与 CorelDRAW X4 COM 统计吻合（页面 13 个形状：11 个曲线全黄 + 1 个黑字文本 + 1 个位图，后两者按口径不导出），各路径包围盒尺寸与 COM 的 W/H 逐一对应（如 1.054×2.190 in、0.878×4.152 in、1.063×3.105 in），渲染图 `out_svg/fit_言传身教_良师益友.png` 目检「言传身教 良师益友 / 开心学车 轻松拿证 / 学员王羿 敬赠」排布正确；
  - 网页端到端（`test_ui_e2e.mjs`）：拖入后 0.0 s 完成透传 + 0.0 s 出 SVG（11 条路径 · 159.0 KB），预览图 419×657 缩放到 190×298，真实点击复制成功，截图 `shot_svg_ui_wycs.png`。