// E2E：用 CDP 驱动无头 Edge 打开 file:// 的 index.html，模拟拖拽一个样本 .cdr，验证底部 SVG 模块（效果图 + 复制按钮）。
//   node test_ui_e2e.mjs                           # 默认 10.28锦旗.cdr，截图存 ../shot_svg_ui_done.png
//   node test_ui_e2e.mjs F:/Temp/Zworld/60x90cm锦旗各一面.cdr ../shot_svg_ui_6090.png
import fs from 'node:fs';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const EDGE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const PORT = 9333;
const sample = process.argv[2] || 'F:/Temp/Zworld/10.28锦旗.cdr';
const shotPath = process.argv[3] ? path.resolve(process.argv[3]) : path.join(here, '..', 'shot_svg_ui_done.png');
const prof = path.join(process.env.TEMP || '/tmp', 'edge_cdp_svgt');
const pageUrl = 'file:///' + path.join(here, 'index.html').replace(/\\/g, '/');

const edge = spawn(EDGE, [
  '--headless=new', '--disable-gpu', '--no-first-run', '--hide-scrollbars',
  `--remote-debugging-port=${PORT}`, `--user-data-dir=${prof}`, '--window-size=1000,1250', 'about:blank',
], { stdio: 'ignore' });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function getWs() {
  for (let i = 0; i < 60; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${PORT}/json`);
      const list = await r.json();
      const t = list.find((x) => x.type === 'page');
      if (t) return t.webSocketDebuggerUrl;
    } catch (e) { /* retry */ }
    await sleep(250);
  }
  throw new Error('CDP not ready');
}

const wsUrl = await getWs();
const ws = new WebSocket(wsUrl);
await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
let seq = 0;
const pending = new Map();
const events = [];
ws.onmessage = (ev) => {
  const m = JSON.parse(ev.data);
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  else if (m.method) events.push(m);
};
function send(method, params = {}) {
  const id = ++seq;
  return new Promise((res) => { pending.set(id, res); ws.send(JSON.stringify({ id, method, params })); });
}

await send('Page.enable');
await send('Runtime.enable');
await send('Log.enable');
await send('Page.navigate', { url: pageUrl });
await sleep(3000); // 等 wasm.js 加载完成

const b64 = fs.readFileSync(sample).toString('base64');
const name = path.basename(sample);
const expr = `(async () => {
  const b64 = ${JSON.stringify(b64)};
  const s = atob(b64); const u = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  const file = new File([u], ${JSON.stringify(name)}, { type: 'application/octet-stream' });
  const dt = new DataTransfer(); dt.items.add(file);
  const drop = document.querySelector('#drop');
  for (const ev of ['dragenter', 'dragover', 'drop']) drop.dispatchEvent(new DragEvent(ev, { bubbles: true, cancelable: true, dataTransfer: dt }));
  const t0 = Date.now();
  while (Date.now() - t0 < 120000) {
    await new Promise(r => setTimeout(r, 150));
    if (document.querySelector('#svgSub').textContent.includes('条路径')) break;
  }
  // 等效果图加载出固有尺寸
  const t1 = Date.now();
  let img = document.querySelector('#svgPrev img');
  while (img && Date.now() - t1 < 5000 && !(img.complete && img.naturalWidth > 0)) await new Promise(r => setTimeout(r, 100));
  const res = {
    rows: document.querySelector('#list').children.length,
    rowText: (document.querySelector('#list').children[0] || {}).innerText,
    svgSub: document.querySelector('#svgSub').textContent,
    hasImg: !!img,
    imgSrcIsBlob: !!img && img.src.startsWith('blob:'),
    imgComplete: !!img && img.complete,
    imgNatural: img ? [img.naturalWidth, img.naturalHeight] : null,
    imgRendered: img ? [Math.round(img.getBoundingClientRect().width), Math.round(img.getBoundingClientRect().height)] : null,
    prevBox: (() => { const r = document.querySelector('#svgPrev').getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; })(),
    hasOldTextarea: !!document.querySelector('#svgText'),
    copyDisabled: document.querySelector('#btnCopySvg').disabled,
    linkHidden: document.querySelector('#linkSvg').hidden,
    linkDown: document.querySelector('#linkSvg').getAttribute('download'),
    ver: document.querySelector('#ver').textContent,
  };
  return JSON.stringify(res, null, 1);
})()`;
const r = await send('Runtime.evaluate', { expression: expr, awaitPromise: true, returnByValue: true, timeout: 150000 });
console.log(r.result && r.result.result ? r.result.result.value : JSON.stringify(r));
const errs = events.filter((e) => e.method === 'Runtime.exceptionThrown');
if (errs.length) console.log('PAGE EXCEPTIONS:', JSON.stringify(errs).slice(0, 800));

// 用 CDP 真实鼠标点击「复制 SVG」（isTrusted=true + 用户手势）
const rectInfo = await send('Runtime.evaluate', {
  expression: `(() => { const r = document.querySelector('#btnCopySvg').getBoundingClientRect(); return JSON.stringify({x: r.left + r.width/2, y: r.top + r.height/2}); })()`,
  returnByValue: true,
});
const rc = JSON.parse(rectInfo.result.result.value);
for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) {
  await send('Input.dispatchMouseEvent', { type, x: rc.x, y: rc.y, button: 'left', clickCount: 1 });
}
await sleep(800);
const after = await send('Runtime.evaluate', {
  expression: `JSON.stringify({ toast: document.querySelector('#toast').textContent })`,
  returnByValue: true,
});
console.log('REAL CLICK COPY:', after.result && after.result.result ? after.result.result.value : JSON.stringify(after));

// 截屏留档
const shot = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true });
if (shot.result && shot.result.data) {
  fs.writeFileSync(shotPath, Buffer.from(shot.result.data, 'base64'));
  console.log('shot saved:', shotPath);
}
// 优雅关闭整个浏览器（会把浏览器进程及其子进程一并收掉，避免残留占端口）
try { await Promise.race([send('Browser.close'), sleep(600)]); } catch (e) { /* ignore */ }
try { ws.close(); } catch (e) { /* ignore */ }
await sleep(400);
// 兜底：结束整个 Edge 进程树（并清理本测试 profile 下仍存活的子进程）
try { spawnSync('taskkill', ['/PID', String(edge.pid), '/T', '/F'], { stdio: 'ignore' }); } catch (e) { /* ignore */ }
try { spawnSync('powershell', ['-NoProfile', '-Command', `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -match 'edge_cdp_svgt' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`], { stdio: 'ignore' }); } catch (e) { /* ignore */ }
edge.kill();