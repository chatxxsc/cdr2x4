// E2E（进度条专项）：CDP 驱动无头 Edge 打开 file:// 的 index.html，拖入样本后每 120ms 采样一次页面上的
// 进度条宽度 / 百分比文字 / 阶段名，验证：
//   1) 转换期间主线程没被卡死（Worker 生效）：能连续采到多个不同的百分比样本；
//   2) 百分比单调不减、阶段名符合预期；SVG 模块进度条同样会动；
//   3) 中途截屏（行内进度 + SVG 进度）与最终截屏留档。
//   node test_progress_e2e.mjs [sample.cdr] [shotPrefix]
import fs from 'node:fs';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const EDGE = 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe';
const PORT = 9341;
const sample = process.argv[2] || 'F:/Temp/Zworld/60x90cm锦旗各一面.cdr';
const prefix = process.argv[3] ? path.resolve(process.argv[3]) : path.join(here, '..', 'shot_progress');
const prof = path.join(process.env.TEMP || '/tmp', 'edge_cdp_svgt_prog');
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
async function shot(file) {
  const s = await send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true });
  if (s.result && s.result.data) { fs.writeFileSync(file, Buffer.from(s.result.data, 'base64')); return true; }
  return false;
}

await send('Page.enable');
await send('Runtime.enable');
await send('Log.enable');
await send('Page.navigate', { url: pageUrl });
await sleep(3500);

// 拖入样本（不等待转换完成，立刻返回）
const b64 = fs.readFileSync(sample).toString('base64');
const name = path.basename(sample);
const dropExpr = `(() => {
  const s = atob(${JSON.stringify(b64)}); const u = new Uint8Array(s.length); for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  const file = new File([u], ${JSON.stringify(name)}, { type: 'application/octet-stream' });
  const dt = new DataTransfer(); dt.items.add(file);
  const drop = document.querySelector('#drop');
  for (const ev of ['dragenter', 'dragover', 'drop']) drop.dispatchEvent(new DragEvent(ev, { bubbles: true, cancelable: true, dataTransfer: dt }));
  return 'dropped';
})()`;
const dr = await send('Runtime.evaluate', { expression: dropExpr, returnByValue: true, timeout: 60000 });
console.log('DROP:', dr.result && dr.result.result ? dr.result.result.value : JSON.stringify(dr).slice(0, 300));

const snapExpr = `(() => {
  const row = document.querySelector('#list .row');
  const sel = (s) => document.querySelector(s);
  const barI = sel('#list .bar.det > i');
  const svgBar = sel('#svgBar');
  return JSON.stringify({
    row: row ? row.innerText.replace(/\\n+/g, ' | ') : '',
    rowW: barI ? barI.style.width : null,
    rowPct: row && row.querySelector('.pmeta') ? row.querySelector('.pmeta').textContent : null,
    svgSub: sel('#svgSub') ? sel('#svgSub').textContent : '',
    svgW: (svgBar && !svgBar.hidden) ? svgBar.querySelector('i').style.width : null,
    hasImg: !!sel('#svgPrev img'),
  });
})()`;

const t0 = Date.now();
const samples = [];
let shotRow = false, shotSvg = false, done = false;
let lastKey = '', lastRow = '';
while (Date.now() - t0 < 180000) {
  const r = await send('Runtime.evaluate', { expression: snapExpr, returnByValue: true, timeout: 20000 });
  const s = JSON.parse(r.result.result.value);
  const key = s.rowW + '|' + s.svgW + '|' + (s.hasImg ? 1 : 0) + '|' + s.svgSub;
  if (key !== lastKey) {
    lastKey = key;
    samples.push({ t: Date.now() - t0, rowW: s.rowW, rowPct: s.rowPct, svgW: s.svgW, svgSub: s.svgSub.slice(0, 60), hasImg: s.hasImg });
  }
  const rowNum = s.rowW ? parseInt(s.rowW, 10) : 0;
  const svgNum = s.svgW ? parseInt(s.svgW, 10) : 0;
  if (!shotRow && rowNum >= 40 && rowNum <= 90) { shotRow = await shot(prefix + '_row.png'); console.log('mid-row shot at', rowNum + '%', 't=' + (Date.now() - t0) + 'ms'); }
  if (!shotSvg && svgNum >= 35 && svgNum <= 90) { shotSvg = await shot(prefix + '_svg.png'); console.log('mid-svg shot at', svgNum + '%', 't=' + (Date.now() - t0) + 'ms'); }
  if (s.svgSub.includes('条路径') || s.svgSub.includes('失败') || s.row.includes('失败')) { lastRow = s.row; done = true; break; }
  await sleep(110);
}

const rowSamples = samples.filter((x) => x.rowPct && x.rowPct.includes('%')).map((x) => ({ t: x.t, pct: parseInt(x.rowPct, 10), text: x.rowPct }));
const svgSamples = samples.filter((x) => x.svgSub.includes('%')).map((x) => ({ t: x.t, text: x.svgSub }));
const stages = [...new Set(rowSamples.map((x) => x.text.split(' · ')[1]).filter(Boolean))];
let mono = true;
for (let i = 1; i < rowSamples.length; i++) if (rowSamples[i].pct < rowSamples[i - 1].pct) mono = false;
const res = {
  sample: name,
  done,
  totalMs: Date.now() - t0,
  rowSamples: rowSamples.length,
  rowPctSeries: rowSamples.map((x) => x.pct).join(','),
  stagesSeen: stages,
  svgSamples: svgSamples.length,
  svgTextSample: svgSamples.slice(0, 4).map((x) => x.text),
  monotonic: mono,
  midRowShot: shotRow,
  midSvgShot: shotSvg,
  finalSub: samples.length ? samples[samples.length - 1].svgSub : '',
  finalRow: lastRow,
};
console.log(JSON.stringify(res, null, 1));
const errs = events.filter((e) => e.method === 'Runtime.exceptionThrown');
if (errs.length) console.log('PAGE EXCEPTIONS:', JSON.stringify(errs).slice(0, 800));
await shot(prefix + '_final.png');
console.log('final shot:', prefix + '_final.png');

// 收尾：先优雅关浏览器，再清残留
try { await Promise.race([send('Browser.close'), sleep(600)]); } catch (e) { /* ignore */ }
try { ws.close(); } catch (e) { /* ignore */ }
await sleep(400);
try { spawnSync('taskkill', ['/PID', String(edge.pid), '/T', '/F'], { stdio: 'ignore' }); } catch (e) { /* ignore */ }
try { spawnSync('powershell', ['-NoProfile', '-Command', `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -match 'edge_cdp_svgt_prog' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`], { stdio: 'ignore' }); } catch (e) { /* ignore */ }
edge.kill();