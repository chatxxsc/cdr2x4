# cdr2x4

** 在线 Demo / Live demo：https://chatxxsc.github.io/cdr2x4/ **　·　[MIT License](LICENSE)

![screenshot](web/screenshot.png)

## English

`cdr2x4` downgrades high-version CorelDRAW `.cdr` files (v1600+, i.e. CDR 12 – 2024) to the legacy **X4 (1400)** format, and exports curve-only SVG paths (mm true scale, pure `<path>`) that can be pasted straight into Illustrator or any canvas tool. Everything runs locally in the browser — no upload, no server.

Three implementations share the same format rules and are cross-checked byte-for-byte:

- **`rust/`** — production code: one crate builds the CLI (`cdr2x4`), a `cdylib` exposing the same C ABI, and a WebAssembly module (`cdr2x4.wasm`, hand-written ABI, no wasm-bindgen). Reports real per-stage progress via the single wasm import `env.cdr_progress(stage, permille)`.
- **`web/`** — dependency-free web UI (`index.html` + `cdr2x4.js`): drag & drop, conversion in a persistent Web Worker (page stays responsive), deterministic progress bar (percent · stage · elapsed), and an SVG panel with live preview, one-click copy and `.svg` download. Works from a static host or by double-clicking `index.html` (`file://`).
- **`src_python/`** — the original Python 3 prototype (`cdr2x4.py`, `x4_pack.py`, `cdr2svg.py` and helpers) kept as the reference implementation.

Input that is already X4 (1400) is passed through byte-for-byte; non-X4 legacy versions are rejected with a clear message. Bitmaps, non-outlined text, gradients and strokes are out of scope for SVG export (outlined text is a curve and is exported). Test vectors and generated artifacts are not included in the repo.

Build: `cd rust && cargo build --release` (CLI) / `cargo build --release --target wasm32-unknown-unknown` (wasm, then copy to `web/`, see below). License: MIT.

---

CorelDRAW 高版本 `.cdr`（CDR 12～2024，版本号 1600+）→ **X4（1400）降级转换**，并支持把文档里的**路径类对象（曲线）导出为 SVG**（纯 `<path>`、mm 实际尺寸，可直接粘贴进 Illustrator 等矢量工具）。全部在本地完成，不上传任何文件。

包含三套同口径实现（互为参照）：

| 目录 | 语言 | 说明 |
| --- | --- | --- |
| `src_python/` | Python 3 | 逆向阶段的原型实现：`cdr2x4.py`（X4 重建）、`x4_pack.py`（打包）、`cdr2svg.py`（SVG 导出），以及它们依赖的 `cdr_common.py / loda_lib.py / txsm_x4.py / tree_x4.py / cdr_svg_probe.py / flatten_x4.py / x4_meta.py / svg_stats.py` |
| `rust/` | Rust | 生产版：同一份代码编出 CLI（`cdr2x4.exe`）、动态库（`cdr2x4.dll`）与 WebAssembly（`cdr2x4.wasm`），进度回调经 `env.cdr_progress(stage, permille)` 导入 |
| `web/` | HTML + JS（零依赖） | 网页入口：`index.html` 双击即用（`file://`）或静态托管；转换在 Web Worker 中运行，带精确进度条（百分比 · 阶段 · 已用时间）；下方 SVG 模块支持效果图预览、复制 SVG、下载 `.svg` |

文档：
- [`Rust移植与Web入口说明.md`](Rust移植与Web入口说明.md)——Rust 移植、Web/wasm 入口、SVG 导出、X4 原生透传、进度条与 Worker 的完整交付说明
- [`web/README.md`](web/README.md)——Web 版部署与生产集成说明（JS API、wasm ABI、重新构建）
- [`CDR转换器_复刻与Web移植方案.md`](CDR转换器_复刻与Web移植方案.md)、[`样本对分析_X4转换复现.md`](样本对分析_X4转换复现.md)、[`最小复刻_原型对拍结果.md`](最小复刻_原型对拍结果.md)——格式逆向与对拍记录

## 支持的输入

- 高版本 `.cdr`（`content/root.dat` + data 池布局，1600+）：重建为 X4(1400) 的 `RIFF CDRE` + zip 包，输出可被 CorelDRAW X4 直接打开；
- 本身就是 X4(1400) 的 `.cdr`（`content/riffData.cdr` 原生布局）：`convert` 原样字节透传，`svg` 照常导出路径；
- 其它版本（非 1400 且无 `root.dat`）：明确报错「文件为 CDR 版本 N，不是 X4(1400)」。

## 快速开始

### Web（推荐）

- 在线 Demo：<https://chatxxsc.github.io/cdr2x4/>（GitHub Pages 直接托管 `web/`，由 `.github/workflows/pages.yml` 自动部署）
- 本地：直接双击 `web/index.html`（`file://` 会自动回退加载 base64 内嵌的 `web/cdr2x4.wasm.js`）；或把 `web/` 下 `index.html / cdr2x4.js / cdr2x4.wasm` 拷到自己的静态目录部署。

JS API（详见 `web/README.md`）：

```js
const conv = await CDR2X4.createConverter();               // 或 import { createConverter } from './cdr2x4.mjs'
const out  = await conv.convertAsync(src, (stage, permille) => { /* 1..7 阶段 + 0..1000 千分比 */ });
const svg  = await conv.svgAsync(src, (stage, permille) => {});
```

### Rust CLI

```sh
cd rust
cargo build --release                                     # CLI: target/release/cdr2x4.exe
cargo build --release --target wasm32-unknown-unknown     # wasm: target/wasm32-unknown-unknown/release/cdr2x4.wasm

# 降级重建 X4（可加 --progress 打印阶段进度）
target/release/cdr2x4 源.cdr 输出.X4.cdr
# 只导出路径类对象 SVG
target/release/cdr2x4 --svg 源.cdr 输出.svg
```

更新 wasm 后同步 `web/`（Windows PowerShell）：

```powershell
Copy-Item rust\target\wasm32-unknown-unknown\release\cdr2x4.wasm web\cdr2x4.wasm -Force
$b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes("$PWD\web\cdr2x4.wasm"))
[IO.File]::WriteAllText("$PWD\web\cdr2x4.wasm.js", 'globalThis.CDR2X4_WASM_B64="' + $b64 + '";', [Text.UTF8Encoding]::new($false))
```

### Python 原型

```sh
cd src_python
python x4_pack.py 源.cdr 输出.X4.cdr        # 高版本 → X4（调 cdr2x4.convert）
python cdr2svg.py 输入X4.cdr 输出.svg       # 从 X4 布局的 .cdr 导出路径 SVG（含原生 X4 / 重建稿）
```

## 测试

`web/test_*.mjs`（Node 18+，需要本机有 Edge 与测试样本）：

- `node web/test_wasm.mjs [源.cdr 参照.X4.cdr ...]`：wasm 输出与 Rust CLI 输出逐条目比对；
- `node web/test_svg.mjs`：`conv.svg()` 与 Rust CLI `--svg` 输出逐字节比对；
- `node web/test_ui_e2e.mjs [样本.cdr] [截图.png]`：CDP 驱动无头 Edge 走完页面拖拽 → 转换 → SVG 预览 → 真实点击「复制 SVG」；
- `node web/test_progress_e2e.mjs [样本.cdr] [截图前缀]`：采样进度条宽度 / 百分比 / 阶段名，验证 Worker 生效且进度单调。

脚本默认读取 `F:/Temp/Zworld/` 下的测试样本与 `out_rs/` 下的参照产物（样本与参照不随仓库分发，请按实际路径传参或自行用 CLI 生成）。

## 说明与限制

- 仓库不包含样本 `.cdr`、转换器 exe 与任何生成产物；`rust/target`、`__pycache__` 等已在 `.gitignore` 中忽略。
- SVG 导出只包含曲线对象（`loda chunkType=3`；已转曲文字也是曲线）；位图、未转曲文字、渐变/图案填充、描边不导出。
- wasm32 线性内存峰值约为源文件的 15～20 倍（55 MB 样本约 1.1 GB），桌面浏览器无压力，移动端建议单文件 ≤ 30 MB。
- 输出 X4 文件建议在 CorelDRAW X4 中打开核对文字与版式后再投入生产。

## License

[MIT](LICENSE) © 2026 chatxxsc
