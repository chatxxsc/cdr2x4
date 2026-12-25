// 验证脚本（Node 18+）：把 wasm 转换结果与 Rust CLI 参考输出逐条目比对（忽略 zip 时间戳字节）。
//   node test_wasm.mjs                 # 用默认三样本
//   node test_wasm.mjs <a.cdr> <ref.X4.cdr> [...]
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { createConverter } from './cdr2x4.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));

/** 极简 zip 读取：返回 [{name, data}]（stored / deflate，支持数据描述符）。 */
function unzip(buf) {
  let eocd = buf.length - 22;
  while (eocd >= 0 && buf.readUInt32LE(eocd) !== 0x06054b50) eocd--;
  if (eocd < 0) throw new Error('不是 zip');
  const total = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const out = [];
  for (let i = 0; i < total; i++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error('中央目录损坏');
    const method = buf.readUInt16LE(p + 10);
    const csize = buf.readUInt32LE(p + 20);
    const usize = buf.readUInt32LE(p + 24);
    const nlen = buf.readUInt16LE(p + 28), elen = buf.readUInt16LE(p + 30), clen = buf.readUInt16LE(p + 32);
    const lho = buf.readUInt32LE(p + 42);
    const name = buf.subarray(p + 46, p + 46 + nlen).toString('utf8');
    p += 46 + nlen + elen + clen;
    // 本地头 → 数据起点
    const ln = buf.readUInt16LE(lho + 26), le = buf.readUInt16LE(lho + 28);
    const start = lho + 30 + ln + le;
    const raw = buf.subarray(start, start + csize);
    let data;
    if (method === 0) data = raw;
    else if (method === 8) data = zlib.inflateRawSync(raw);
    else throw new Error('不支持的压缩方式 ' + method);
    if (usize !== data.length && method === 8) throw new Error('长度不符 ' + name);
    out.push({ name, data });
  }
  return out;
}

const conv = await createConverter({ bytes: fs.readFileSync(path.join(here, 'cdr2x4.wasm')) });
const arg = process.argv.slice(2);
const pairs = arg.length
  ? arg.reduce((a, v, i) => (i % 2 === 0 ? [...a, [v, arg[i + 1]]] : a), [])
  : [
      ['F:/Temp/Zworld/10.28锦旗.cdr', path.join(here, '../out_rs/10.28锦旗.X4.cdr')],
      ['F:/Temp/Zworld/60x90cm锦旗各一面.cdr', path.join(here, '../out_rs/60x90cm锦旗各一面.X4.cdr')],
      ['F:/Temp/Zworld/高档锦旗+锦盒.cdr', path.join(here, '../out_rs/高档锦旗+锦盒.X4.cdr')],
      // ref 为 null：源本身就是 X4(1400) 原生文件 → 期望原样字节透传
      ['F:/Temp/Zworld/言传身教  良师益友_转曲.cdr', null],
    ];

let bad = 0;
for (const [src, ref] of pairs) {
  const t0 = performance.now();
  const srcBytes = new Uint8Array(fs.readFileSync(src));
  const out = conv.convert(srcBytes);
  const ms = performance.now() - t0;
  if (ref === null) {
    const same = out.length === srcBytes.length && out.every((v, i) => v === srcBytes[i]);
    console.log(`${path.basename(src)}  ${out.length} B  ${(ms / 1000).toFixed(2)}s  ` + (same ? 'PASSTHROUGH IDENTICAL(原样透传)' : 'DIFF'));
    if (!same) bad++;
    continue;
  }
  const a = unzip(Buffer.from(out.buffer, out.byteOffset, out.length));
  const b = unzip(fs.readFileSync(ref));
  const same = a.length === b.length && a.every((e, i) => e.name === b[i].name && Buffer.compare(Buffer.from(e.data), Buffer.from(b[i].data)) === 0);
  console.log(`${path.basename(ref)}  ${out.length} B  ${(ms / 1000).toFixed(2)}s  entries=${a.length}  ` + (same ? 'IDENTICAL(条目级)' : 'DIFF'));
  if (!same) bad++;
}
process.exit(bad ? 1 : 0);