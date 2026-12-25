# CDR 版本转换器 3.5.1 —— 行为拆解与 Web 移植方案

分析对象：`64位CDR版本转换器351.exe`（24,933,376 字节，SHA-256 `7888b068e7e3fb143b430d954694726446d668076ca20ff1293e46780090ceb2`）

---

## 一、结论先说

| 问题 | 结论 |
| --- | --- |
| 功能能不能复刻 | **能**。核心是自研的 CDR（RIFF）读写引擎，不依赖安装 CorelDRAW |
| 能不能"反编译出来照搬" | **不能，也不建议**。程序被商业壳保护，核心代码静态不可读 |
| 移植到网页端可行吗 | **可行**，属于"重写一个 CDR 写库"，不是"把 exe 包成网页" |
| 主要成本在哪 | 不在 UI，在 CDR 记录级的**特性降级**与引用完整性（ID/样式/符号/PowerClip） |

一句话：这件事的本质是**写一个 CDR 的「降版写出器」**，工作量按"月"算，不按"周"算。

---

## 二、程序身份（从资源与字符串还原，均为实测）

| 项 | 值 |
| --- | --- |
| 产品名 | CDR版本转换器 / CDR Version Converter |
| 版本 | 3.5.1.1（界面显示 3.5.1） |
| 厂商标识 | 佛山芃程科技有限公司 · cdrviewer.com |
| 内部名 | `CDRFileMgr.exe`，源码路径 `c:\dev\cdrfilemgr\cdrfilemgr\` |
| 技术栈 | C++ / **wxWidgets 3.2 静态编译**（非 Qt、非 Electron、非 .NET） |
| 结构 | PE32+ x86-64，GUI 子系统，8 个节，图标/菜单/对话框资源齐全 |

### 功能清单（来自界面向导与菜单资源）

1. **一键转换版本**：主打 X4（1400）与 X8（1800），实际支持到 CDR 11（1100）、X5（1500）等任意低版本
2. **清理 CDR 垃圾数据**：去除冗余/无效节点，防止"异物污染"
3. **修复 outline ID 错误**：重建轮廓样式引用
4. 批量：拖拽进窗口、`OK:%i ERR:%i` 进度、日志窗口、托盘、全局热键
5. 输出策略三选一：源文件同目录 / 源文件下子目录 / 指定绝对目录；可改后缀
6. 可选开关「**擦除高版本软件信息**（如 X8 转 X4 时擦除 X8 相关信息）」
7. 可选的 `CorelDRAW.Application` COM 辅助项："用 CDR 软件一键转换曲线"——**只是锦上添花，主流程不需要装 CDR**

### 鉴权（了解即可，不要照搬）

- `https://www.cdrviewer.com/conv/auth/`、硬编码 IP `47.92.124.43`、二维码扫码开通会员
- "Win-Win 合作"：给分销者生成"专属安装包"，他人激活后分销者获得时长
- 自研产品请自己做账号体系，**不要接入对方鉴权**

---

## 三、它保护得有多严（决定"能不能照搬"）

四条独立证据，说明核心代码被商业加壳（类 Themida/Enigma 级别）：

1. **导入表只有 32 项**，且全是 GUI/注册表/网络壳函数：`MessageBeep`、`SetPixel`、`PrintDlgW`、`RegSetValueExW`、`LoadLibraryA`、`GetProcAddress`……**没有 `CreateFileW` / `ReadFile` / `WriteFile` / `VirtualAlloc` / `VirtualProtect` / 线程创建**。一个文件转换器不可能没有文件 IO，说明真实 API 是运行时解析的。
2. **3 个 TLS 回调**（`0x14146d542` / `0x1403afa0c` / `0x1403afcf8`）——保护壳在 `main` 之前解密与修复的典型手段。
3. **节熵**：`.ok0` = 7.885，`.ok2` = 7.996，连 `.pdata` 都是 7.996 → 内容已加密，运行时才还原。
4. **入口函数反编译**直接产出 `__unknown_continuation(); /* opaque memory: source bytes do not decode */`（用 Zword 实测）。

结论：`zword` / `IDA` 这类静态工具只能看到 wxWidgets 胶水层，**转换内核在加密节里**。要走"抄代码"路线只能动态脱壳 + 逆向机器码，成本极高且法律风险明显更高。**推荐行为级重写**。

---

## 四、转换内核在做什么（已确认的结构证据）

在未加密的 `.text`（文件偏移 0x74000–0x76000 一带）能直接看到 CDR RIFF 的块 ID 分派表：

```
vrsn  page  layr  obj␣  stlt  fill  outl  bmp␣  txsm  loda  flgs  disp  docu
```

以及 Corel 官方元数据命名空间与对象/效果类目：

```
http://namespace.corel.com/Cdr/metadata
cdr:CoreVersion   crl:LastAuthor   rdf:RDF
cdrinfo:CurveInfo   cdrinfo:FillInfo   cdrinfo:OutlineInfo
对象：Rect Ellipse Curve Polygon Text ArtisticText ParagraphText Group Bitmap
      MeshFill Envelope DropShadow Perspective Bevel Contour Blend Extrude
      Lens Transparency PowerClip Clone Distortion Connector
      SymbolDefinitions / SymbolInstances / OLEEmbedded / OLELinked
填充：inFill.Uniform/Fountain/Hatch/Pattern/Texture/Postscript/Palettes/SpotColors
轮廓：inOtl.Solid/Dashed/Enhanced/Hairline/BehindFill/ScalePen
```

也就是说：**它自带一个 CDR 解析器 + 写出器 + 特性降级策略**，和"第三方库"无关（没有 libcdr、没有 LibreOffice、没有 CDR COM 依赖）。

### 它自己的降版代价清单（程序内告警原文，等于现成的需求文档）

| 告警 | 含义（移植时必须实现的能力） |
| --- | --- |
| Convert rectangle to curve | 旧版本没有"参数化矩形"，必须转成 4 段贝塞尔 |
| The text font / text fill / text outline may have changed | 文本属性在旧版本里表达不了，需降级或丢弃 |
| The gradient fill may have changed | 复杂渐变（多色/锥形/网格）要转多段纯色或位图 |
| The transparency / DropShadow may have changed | 透明度、投影：丢弃或压成位图 |
| Variable outlines exist, the content has changed | 变量轮廓 → 固定宽度曲线 |
| Too many nodes, the content will change. X7 (1700) or higher is recommended | 旧版本有节点数上限，需抽稀 |
| The file is too large. X7 or higher is recommended | 体积/页数上限保护 |
| The object's location may have changed | 坐标/包围盒随父级缩放变化 |
| The connector was modified | 连接线在旧版里是特殊对象，需转普通曲线 |
| The blank PowerClip has been deleted | 容器降级后变空，需清理 |
| The outline ID was found to be incorrect and has been fixed | 轮廓样式引用重建 |
| The file contains junk data and will be cleaned up | 垃圾块清理 |
| The file version is already too old, no need to downgrade | 目标版本 ≥ 源版本时直接拒绝 |

---

## 五、CDR 格式与"降版"的真实原理（Web 端要实现的东西）

### 5.1 容器

CDR 是 RIFF 变体：

```
'RIFF' u32 size 'CDRx'        ← form type，x 编码版本
  'vrsn' u32 size  ...        ← 文档数值版本（900/1000/1100/1400/1500/1800…）
  'docu'  ...
  'page'  'layr'  'obj ' 'stlt' 'fill' 'outl' 'bmp ' 'txsm' 'loda' 'flgs' …
```

每块：4 字节 ID + 4 字节小端长度 + 负载；`LIST` 型块在负载前再嵌 4 字节列表类型。**块长度是局部的**，所以删块不会打乱全局偏移——这是"能在浏览器里安全重写"的前提。

### 5.2 版本号对照（业界通行，落地前需用真实样本核一遍）

| 显示版本 | 数值 | | 显示版本 | 数值 |
| --- | --- | --- | --- | --- |
| CDR 9 | 900 | | X5 | 1500 |
| CDR 10 | 1000 | | X6 | 1600 |
| CDR 11 | 1100 | | X7 / 2017 | 1700 |
| CDR 12 | 1200 | | X8 / 2018 | 1800 |
| X3 | 1300 | | 2019…2025 | 1900…2500 |
| X4 | 1400 | | | |

form type 的字母编码一般按 `CDR9 → CDRA(10) → CDRB(11) → …` 递推（本程序里能搜到 `CDRF`、`CDRI` 两个 form type）。**以 `vrsn` 数值为准，form type 只是冗余标记，两者必须同时改写。**

### 5.3 降版 = 三层改写

1. **版本标记**：form type + `vrsn` 数值 + 元数据里的 `cdr:CoreVersion` / 生产软件名 / 构建号。不做这层，CorelDRAW 会按高版本打开，等于没转。
2. **块级门控**：目标版本不认识的块 ID / 记录类型直接剔除；`stlt`、`fill`、`outl` 里的新字段要按旧结构重排（不是简单截断，旧版结构体长度不同）。
3. **特性降级**：上表那些"内容会变"的项——矩形/椭圆转曲线、效果压平或删除、节点抽稀、符号实例展开、PowerClip 展开或删除、连接线转曲线、ID 表与 outline 引用重建。

第 2 层是**大多数市面便宜转换器只做了这一层**（只改版本戳），所以在带效果的图上会直接打不开或错位；这个工具的价值在第 3 层。

---

## 六、Web 端实现路线对比

| 路线 | 做法 | 周期（单人） | 结果 |
| --- | --- | --- | --- |
| **A. 版本戳改写** | 只改 form type + `vrsn` + 元数据，剔除明显超版本的块 | 1–2 周 | 纯矢量、无效果的文件能开；带效果/文本/符号的大概率崩 |
| **B. 结构化重写（推荐）** | 完整 RIFF 树 + 对象记录解析 → 中间模型 → 按目标版本降级 → 重新序列化 | 2–4 个月 | 接近本程序的可用度 |
| **C. 找现成库** | libcdr、LibreOffice、Inkscape 导入器 | — | **全是只读**，没有开源 CDR 写库，也没有降版写库 → 必须自研 |

### 技术选型建议

- **引擎用 Rust → `wasm32-unknown-unknown`**（配 `wasm-bindgen`）：二进制解析性能接近原生，100 MB 文件可控在数秒内，也方便同一套代码出 CLI 做批处理与对拍。
- **纯 TypeScript 也能做**，但按 100 MB 级 CDR 估算会慢 2–5 倍，且大量 `DataView` 调用难优化；建议 TS 只做 UI 与文件编排。
- **放 Web Worker**，主线程只做进度与结果展示；大文件用 `ReadableStream` + OPFS 分块，避免一次读入内存。
- **默认纯前端本地处理**（隐私卖点，也省服务器钱）；服务端只做可选的"超大文件/批量"加速通道。
- **预览别承诺像素级还原**：只做"结构对比"（页数、对象数、被降级的特性逐条列出），这恰好是原程序"Details 日志"的等价物，用户认这个。

---

## 七、建议的落地顺序

1. **格式探测器**（1 周，可先上线）：读出 form type、数值版本、页数、对象/字/位图数量、用到的特性清单 → 直接能替代一部分付费场景，也是后续模块的公共底座。
2. **MVP：X8→X4 简单文档闭环**（4–6 周）：无效果、无变量轮廓、无符号的文件，转换后能被 CorelDRAW 打开。
3. **建立对拍流水线**（与 MVP 并行）：准备 20–50 份真实样本，同一份输入分别跑原程序与自研引擎，比对（a）能否打开（b）对象数/节点数（c）渲染差异。**这是唯一可靠的质量门禁**。
4. **特性降级逐个加**：矩形/椭圆→曲线 → 效果丢弃/压平 → 渐变降级 → 变量轮廓 → 节点抽稀 → 符号/PowerClip/连接线。
5. **多目标版本**：先 X4、X8 两个（覆盖绝大多数需求），再按需扩 X5/X6/X7。
6. **（可选）AI 文件**：原程序也收 `*.ai`，但 `.ai` 本身就是 PDF，路线完全不同，建议二期再评估。

### 合规提醒

- 只做**格式互操作**（读/写文件格式），不复制对方代码、不接入对方鉴权服务、不冒用"CDR版本转换器"品牌。
- Corel 对 `.cdr` 格式与 "CorelDRAW" 商标有主张；产品文案避免暗示"Corel 官方"，格式支持声明保持客观。
- 原程序已加壳并有网络鉴权，绕过其鉴权属于另一类法律风险，不在本方案范围。

---

## 八、要启动，我需要你确认四件事

1. **样本**：3–5 个真实 `.cdr`，覆盖不同源版本（X8/2020+）、含文字、渐变、投影、符号、多页各一。
2. **目标版本**：只做 X4？还是 X4 + X8？
3. **运行位置**：纯前端 WASM（推荐）？还是允许服务端处理大文件？
4. **交付形态**：先给格式探测器 + 转 X4 的 MVP，还是一次性做到位？

拿到样本后，第一步我可以直接产出一份**该样本的块树/记录级结构报告**，把"降版要砍哪些东西"落到具体字节，再决定 MVP 范围。
