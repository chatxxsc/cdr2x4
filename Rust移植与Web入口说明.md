# Rust 移植与 Web(wasm) 入口 · 交付说明

> 日期：2026-12-25　范围：`src_python/` 归档 · `rust/`（cdr2x4 CLI + 库 + wasm）· `web/`（网页入口）
> 功能：与 Python 原型完全一致 —— 高版本 CorelDRAW `.cdr` → X4(1400) 降级转换。

## 1. 目录一览

| 路径 | 内容 |
|---|---|
| `src_python/` | Python 原型归档（101 个文件：`.py/.ps1/.cs/txsm_src.bin/txsm_tgt.bin`），权威逻辑仍在 `cdr_common.py / cdr2x4.py / loda_lib.py / txsm_x4.py / x4_pack.py` |
| `rust/` | Rust 工程 `cdr2x4`（`rlib + cdylib + bin`）：`src/{ziprw,tree,doc,loda,txsm,meta,png}.rs` 为转换核心，`src/svg.rs` 为 CDR→SVG（只导出曲线路径）实现，`src/lib.rs` 暴露 `convert_cdr(&[u8]) -> Result<Vec<u8>, String>` 与 `convert_to_svg(&[u8]) -> Result<String, String>`，`src/wasm.rs` 为 wasm C ABI（`cdr_convert` / `cdr_svg`），`src/main.rs` 为 CLI（`--svg` 走 SVG 导出） |
| `rust/target/release/cdr2x4.exe` | 本地 CLI：`cdr2x4 <源.cdr> [输出.cdr]`；`cdr2x4 --svg <源.cdr> [输出.svg]` |
| `rust/target/release/cdr2x4.dll` | cdylib，导出 `cdr_alloc / cdr_convert / cdr_svg / cdr_free`，可被他语言直接调用 |
| `rust/target/wasm32-unknown-unknown/release/cdr2x4.wasm` | wasm 产物（约 1.55 MB，无任何导入） |
| `web/` | 网页入口：`cdr2x4.wasm` + `cdr2x4.js`（经典脚本胶水，`createConverter()` 返回 `convert/svg/convertAsync/svgAsync`）+ `cdr2x4.mjs`（ESM 包装）+ `cdr2x4.wasm.js`（base64 内嵌回退，供 `file://` 直开）+ `index.html`（拖拽/点击选择/多选/下载 + 页面下方 **SVG 路径导出模块**：只含曲线对象、带「复制 SVG」按钮可一键粘贴进 Illustrator）+ `test_wasm.mjs` + `test_svg.mjs` + `test_ui_e2e.mjs` + `README.md`（部署与集成说明） |
| `out/` | Python 原型产物（用户已验收） |
| `out_rs/` | Rust CLI 三样本产物（`*.X4.cdr` 与 `*.rs.svg`） |
| `out_svg/` | SVG 留档：三样本 SVG（Python/Rust 一致）+ Edge 渲染 PNG + CorelDRAW 窗口基准图（`corel_1028.png` / `corel_6090.png`） |
| `out_wasm/` | wasm 三样本产物（Node 下跑的，供比对留档） |

## 2. 验证结果

**① Rust CLI vs Python 原型（`src_python/verify_rust_output.py`）→ `ALL OK`**

- 三样本的 `content/riffData.cdr` 解压后内嵌的 4 个 CPng blob（bmpt / aux / doc / table）**逐字节一致**；
- 其余 zip 条目（mimetype、font/、embed/、metadata/thumbnails/*.bmp、textinfo.xml、metadata.xml、links.xml、container.xml）**全部逐字节一致**；
- 只有 zip 外层流的压缩字节不同（两者 zlib 实现不同，解压后一致，业务无关）。

| 样本 | 源 | Python 输出 | Rust 输出 | Rust 耗时 |
|---|---|---|---|---|
| 10.28锦旗（v1800） | — | 2,426,147 B | 2,432,656 B | 0.3 s |
| 60x90cm锦旗各一面（v1700） | — | 13,412,441 B | 13,375,353 B | 2.2 s |
| 高档锦旗+锦盒（v2000，54.8 MB） | — | 54,787,846 B | 54,600,234 B | 6.7 s |

**② wasm vs Rust CLI（`web/test_wasm.mjs`，Node 22）→ 三样本条目级 `IDENTICAL`**

- 解压后每个 zip 条目与 CLI 输出逐字节相同，仅 zip 本地头/中央目录里的 DOS 时间戳字节不同（两边都是取当前时间，属正常）。
- 耗时（Node 单线程）：0.47 s / 2.9 s / 8.1 s。

**③ CorelDRAW X4 实测打开 wasm 产物**

- `out_wasm/高档锦旗+锦盒.X4.cdr` 在 CorelDRAW X4（专业版）中 10 s 内打开：1 页，7 个对象 —— 6 个文字对象（方正隶书简体 / 方正行楷简体，含「专业高效尽职责 暖心助企显担当」、「江苏沪通集装箱码头有限公司 敬赠」等，字号/位置正确）+ 1 个位图（41.4 × 49）。
- `out_rs/` 与 `out_wasm/` 条目内容一致，因此 CLI 产物同理可用。

**④ 网页 demo 实测（Edge 159 无头 + CDP 驱动真实页面）**

- 页面加载 `cdr2x4.wasm` 成功（页脚显示 `cdr2x4-wasm/0.2.0`）；
- 通过文件框塞入 `10.28锦旗.cdr` → 状态「完成」→ 0.5 s → 下载链接 blob 2,432,656 B；
- 同一轮还验证了底部 SVG 模块：自动生成 239 条路径 / 1.35 MB / 0.4 s，「复制 SVG」真实鼠标点击后 toast 提示「SVG 已复制，去 Illustrator 里直接 Ctrl+V 粘贴」。

## 3. 本轮修掉的关键 bug（Rust 移植）

`doc.rs::resolve` 中 `0xFFFFFFFF` 类型记录（如 `stlt`）返回 `struct.pack('<I', C)`（4 B）；Rust 里 `c` 是 `usize`，`c.to_le_bytes()` 在 64 位/wasm32 上都是 **8 字节**，导致 doc 流每条多 4 B（10.28 样本 501 条 → 多 2004 B，table 首项也差 4）。改为用 `u32` 原值 `c32.to_le_bytes()` 后全部一致。
（这类 bug 只有靠「逐 blob 逐记录逐字节对拍」才能发现，单看能否打开是查不出来的 —— 8 字节零填充恰好仍被 X4 容忍。）

## 4. 集成方式（摘要，详见 `web/README.md`）

- 纯前端：静态托管 `web/` 即可（`cdr2x4.js` + `cdr2x4.wasm`）；嵌现有页面可用经典脚本 `CDR2X4.createConverter()`，或 `import { createConverter } from './cdr2x4.mjs'` → `conv.convert(Uint8Array)`。`file://` 直接双击 `index.html` 也能用（自动回退 base64 内嵌的 `cdr2x4.wasm.js`）。
- 服务端：`cdr2x4.exe` 命令行，或 `cdr2x4.dll` 的 `cdr_alloc/cdr_convert/cdr_free`。
- 重新构建：`cargo build --release` / `cargo build --release --target wasm32-unknown-unknown`，无需 wasm-pack / wasm-bindgen。

## 5. 已知限制与可选优化

- ~~转换是同步 CPU 计算：55 MB 样本在浏览器主线程约 8～15 s，期间页面冻结（demo 已有「转换中」提示 + 串行队列）。若要完全流畅，可把 `cdr2x4.js` 搬进 Web Worker（胶水本身无 DOM 依赖，可直接 `importScripts`/module worker 用）。~~ 已在第 8 节解决：`convertAsync/svgAsync` 放进常驻 Web Worker（Blob 内嵌源码，`file://` 可用），主线程不再冻结，并带阶段+千分比进度回调。
- wasm32 线性内存峰值约为源文件的 15～20 倍（55 MB 样本 ≈ 1.1 GB），桌面浏览器没问题；移动端建议限制 ≤ 30 MB。
- 输出的 zip 时间戳取当前时间（与 Python 原型行为一致）；若生产需要「同输入同哈希」，可把 `ziprw.rs` 的时间戳改成固定值。
- 仅做了「降级 X4」这一条链路；输入为已破损 zip、或非 CDR 文件时返回错误信息（wasm status=1），不做修复。

## 6. SVG 路径导出（本轮新增）

- 口径：**只导出路径类对象** = CDR 里 `loda chunkType=3` 的曲线对象（已转曲的文字也是曲线，一并导出）；位图（锦旗底图）、未转曲文字、渐变/图案填充、描边不在导出范围。
- 算法（`rust/src/svg.rs`，与 `src_python/cdr2svg.py` 同口径）：X4 doc 流按大小表建树 → 收集 `fild` 纯色表 → 对每个 `LIST:obj` 内曲线 `loda` 取几何 chunk + `trfd` 仿射 → 按类型字节（0xC0 控制点 / 0x80 曲线终点 / 0x40 直线终点 / 0x08 闭合）解码 → 世界坐标（英寸）×25.4 → mm、Y 翻转 → 按原 z 序输出 `<path fill="#rrggbb" d="…"/>`，viewBox 取内容包围盒 + 0.5 mm；`fill-rule="evenodd"`。
- 颜色：fild 两种实测布局（短版 / 多 24B 头长版）；model 2 = CMYK 0..100、3/17 = CMYK 0..255、5 = RGB、9 = GRAY，按 LE 字节序 c/m/y/k 换算 RGB。
- 验证：三样本 Rust `--svg` / wasm `conv.svg()` / Python 原型输出**逐字节一致**；10.28 = 239 路径（225 黄 + 8 黑 + 6 暗红）、60x90cm = 19（全黄）、高档 = 1（黄，同心圆成环）；与 CorelDRAW X4 COM 的填充统计、窗口截图目检一致（见 `out_svg/` 与 `web/README.md` 已验证节）。
- 网页：`index.html` 底部新增「SVG 路径导出（粘贴进 Illustrator / 画布）」模块 —— 转换完成后自动导出当前文件、显示路径数/大小/耗时，「复制 SVG」按钮（clipboard API 失败回退临时 textarea + execCommand）一键进剪贴板，「下载 .svg」留档，下方 320px 白底预览框用 blob `<img>` 直接渲染 SVG 效果图（即粘贴进 Illustrator 的内容，缩放适配）；已用 CDP 驱动无头 Edge 真实点击验证（`web/test_ui_e2e.mjs`，10.28 与 60x90 两样本通过），页脚版本 `cdr2x4-wasm/0.2.0`。

## 7. X4 原生 `.cdr` 支持（本轮新增）

- 背景：新样本 `言传身教  良师益友_转曲.cdr`（404,974 B）本身就是 X4(1400) 文件，用本地 CorelDRAW X4 可直接打开。它的 zip 布局是 **X4 原生**：只有 `content/riffData.cdr`（RIFF `CDRE`，`vrsn`=1400，内含 `CPng` zlib blob：`bmpt / aux / doc / table`），**没有**高版本源的 `content/root.dat` 与 `META-INF/*`，因此旧逻辑报「源包缺少 content/root.dat」。
- `rust/src/lib.rs` 新增：
  - `x4_blobs_from_riff`：扫 `CPng` + zlib 解压得原始 blob；`doc_table_from_blobs`：取前 20B 含 `doc ` 的为 doc 流、最后一个非 doc blob 为大小表；`riff_version`：读 `vrsn`（1400 = X4）。
  - `convert_cdr`：无 `root.dat` 且 `vrsn==1400` 且能解出 doc/table → **原样字节透传**（输出=输入）；`vrsn!=1400` → 明确报错「文件为 CDR 版本 N，不是 X4(1400)」。
  - `convert_to_svg`：有 `root.dat` 走高版本重建路径；无则直接从 `riffData.cdr` 的 doc/table 调 `svg::build_svg`（本工具重建出的 X4 文件同样可再喂给 SVG 导出）。
- 网页 `index.html`：`convert()` 输出与输入逐字节相同 → 行标签显示「已是 X4」+ 元信息「已是 X4(1400)，原样输出 · 大小」；拖拽区提示补充说明；SVG 模块/复制/预览/下载照常工作。
- 验证：CLI `--svg` = wasm `conv.svg()` = Python 原型输出（11 条路径全黄 `#ffff00`、159.0 KB）；`convert()` 输出与源 404,974 B 逐字节相同；与 CorelDRAW X4 COM 对拍：页面 13 形状 = 11 曲线（全黄）+ 1 黑字文本 + 1 位图（后两者按口径不导出），各曲线 W/H（in：1.054×2.190、0.878×4.152、1.063×3.105 等）与 SVG 路径包围盒一一对应；`web/test_wasm.mjs` / `test_svg.mjs` / `test_ui_e2e.mjs` 已把该样本纳入回归（截图 `shot_svg_ui_wycs.png`、`out_svg/fit_言传身教_良师益友.png`）。

## 8. 精确进度条 + Web Worker 异步（本轮新增）

- 目标：大文件转换耗时数秒到十几秒，页面需要能看出「正在干什么、到哪一步、是不是还活着」。
- Rust 侧（`rust/src/progress.rs` 新增）：`report(stage, permille)` 全局上报「阶段编号 1..7 + 整次调用总进度千分比 0..1000」（相同值去重），`Phase{stage,lo,hi}` 负责把子阶段映射到总进度区间；wasm 下经唯一导入 `env.cdr_progress(stage, permille)` 回调 JS（`#[link(wasm_import_module="env")]`），原生 CLI 为空操作（`--progress` 可打印到 stderr 校准）。
  - 各阶段打点：① 读/解压输入 zip（`ziprw::read_zip` 按条目解压后大小加权，inflate 每 128KB 报一次）② 解析结构/建目标树/字体表/bmpt ③ resolve+transform 全部叶记录（逐叶计数）④ measure+写 doc/table（按 span 字节）⑤ zlib 压缩打包（`cpng` 每 128KB，按 bmpt blob 与 doc+table 字节数切区间）⑥ 写输出 zip（`ziprw::write_zip` 分块 deflate 每 128KB）⑦ 导出 SVG（`svg::build_svg` 逐节点）。区间：① 0–100 ② 100–112 ③ 112–380 ④ 380–420 ⑤ 420–900 ⑥ 900–1000；SVG 导出走 ①0–100 ②–④同上，之后 ⑦ 420–1000（X4 原生输入：① 0–100 → ⑦ 100–1000）。
  - 顺带优化：`doc.rs` 拆出 `convert_doc`（只建 doc/table/bmpt blob，不做 zlib 打包与写包），`convert_to_svg` 高版本路径改走它——SVG 导出不再白做一遍 55 MB 的 zlib 压缩 + zip 重写，高档样本 SVG 导出 wasm 侧 7.6s → 1.1s（CLI 1.1s）。
- JS 侧（`web/cdr2x4.js` 0.3.0）：`loadModule` 实例化时注入 `env.cdr_progress`；`convert(src, onProgress)` / `svg(src, onProgress)` 同步带进度；`convertAsync(src, onProgress)` / `svgAsync(src, onProgress)` 优先用**常驻 Web Worker**（worker 源码由 `Blob` + `Function.toString()` 内嵌，`file://` 下也能起；首次消息携带 wasm 字节，结果缓冲 transfer 回来），Worker 起不来或中途崩则自动退回主线程 `setTimeout` 分拍；`dispose()` 回收 Worker。
- 页面（`web/index.html`）：行内进度条改为确定性推进（`.bar.det > i` 去掉来回滑动动画、按 `width:%` 过渡）+ 右侧文字「44% · 压缩打包 · 0.6s」（百分比 · 阶段名 · 已用时间，100ms 计时器保证没有新事件的阶段耗时也在走）；SVG 模块副标题同样显示「正在导出 SVG… 38% · 压缩打包 · 2.1s」+ 模块内进度条；页脚版本 `cdr2x4-wasm/0.3.0`，拖拽区提示改为「转换在后台线程运行…」。
- 验证：`test_wasm.mjs` / `test_svg.mjs` 四样本仍全部一致（含 X4 原生透传），且新编译产物与旧参照 `out_wasm/*.X4.cdr` 逐条目相同；`web/test_progress_e2e.mjs`（CDP 无头 Edge，`file://` 直开）：60x90 样本 3.1s 内采到 17 个不同百分比（43→89，单调不减，阶段「压缩打包」）、中途截图 `shot_progress_row.png`（44% · 压缩打包 · 0.6s）；高档 55MB 样本 8.7s 内采到 39 个样本（10→90，阶段：解析文档结构 → 压缩打包 → 写入 ZIP 包）、截图 `shot_progress_hd_row.png`；坏文件走 Worker 同样回报「转换失败: zip: 找不到 EOCD」；`test_ui_e2e.mjs` 10.28 与 X4 原生样本回归通过（0.5s / 0.0s、复制 toast 正常）。