// cdr2x4.mjs —— ES Module 包装器（给打包器 / `import { createConverter } from './cdr2x4.mjs'` 用）
// 真正的实现位于同目录的经典脚本 cdr2x4.js（它也兼容 <script src> 直接引入）。
import './cdr2x4.js';

const api = globalThis.CDR2X4;
if (!api) throw new Error('cdr2x4.js 未正确加载');

/** 创建转换器：createConverter({ wasmUrl?, bytes? }) → { convert(Uint8Array): Uint8Array, svg(Uint8Array): string } */
export const createConverter = api.createConverter;
/** 底层 wasm 句柄：loadModule({ wasmUrl?, bytes? }) → { exports, memory } */
export const loadModule = api.loadModule;
export default createConverter;