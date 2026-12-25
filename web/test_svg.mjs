// SVG 导出验证脚本（Node 18+）：wasm 的 conv.svg() 输出与 Rust CLI（--svg）参考输出逐字节比对。
//   node test_svg.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createConverter } from './cdr2x4.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const conv = await createConverter({ bytes: fs.readFileSync(path.join(here, 'cdr2x4.wasm')) });

const pairs = [
  ['F:/Temp/Zworld/10.28锦旗.cdr', path.join(here, '../out_rs/10.28锦旗.rs.svg')],
  ['F:/Temp/Zworld/60x90cm锦旗各一面.cdr', path.join(here, '../out_rs/60x90cm锦旗各一面.rs.svg')],
  ['F:/Temp/Zworld/高档锦旗+锦盒.cdr', path.join(here, '../out_rs/高档锦旗+锦盒.rs.svg')],
  ['F:/Temp/Zworld/言传身教  良师益友_转曲.cdr', path.join(here, '../out_rs/言传身教_良师益友.rs.svg')], // X4 原生（无需转换的版本）
];

let bad = 0;
for (const [src, ref] of pairs) {
  const t0 = performance.now();
  const svg = conv.svg(new Uint8Array(fs.readFileSync(src)));
  const ms = performance.now() - t0;
  const refText = fs.readFileSync(ref, 'utf8');
  const paths = (svg.match(/<path /g) || []).length;
  const same = svg === refText;
  console.log(`${path.basename(ref)}  ${svg.length} chars  paths=${paths}  ${(ms / 1000).toFixed(2)}s  ` + (same ? 'IDENTICAL' : 'DIFF'));
  if (!same) {
    bad++;
    // 打印首个差异位置，便于排查
    let i = 0;
    while (i < svg.length && i < refText.length && svg[i] === refText[i]) i++;
    console.log('  first diff @', i, JSON.stringify(svg.slice(i, i + 60)), 'VS', JSON.stringify(refText.slice(i, i + 60)));
  }
}
process.exit(bad ? 1 : 0);