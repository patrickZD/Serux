---
id: GEN-RESEARCH-004
title: read_pdf 抽取方案 spike（2026-12-09）
diataxis: explanation
audience: architect
owner: fae-tooling
status: draft
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
---

# read_pdf 抽取方案 spike（2026-12-09）

状态：实测完成，供 ADR-0070 评审。读者：维护者、实现 `read_pdf` 的开发者。

## 1. 范围与方法

- 目的：用实测数据回答 ADR-0070 的三个问题。哪个库抽文字最可靠；怎样处理版面（表格、多栏）；怎样处理图片和框图。
- 全部实验在仓库外的临时目录 `C:\Users\55460\AppData\Local\Temp\pdf-spike` 完成，三个独立的 cargo 工程，各有自己的 `target`。未改仓库的 `Cargo.toml`、`Cargo.lock`、`deny.toml`，仓库内只新增本文件。
- 环境：Windows 11，rustc/cargo 1.96.0，Chrome headless 生成样本，pdfium 预编译包 `bblanchon/pdfium-binaries` 的 `chromium/8193`（`pdfium-win-x64.tgz`，PDFium 160.0.8193）。
- 时间为单次运行的墙钟时间，内存为进程峰值工作集 (peak working set)，由程序自己调用 `K32GetProcessMemoryInfo` 读取。每个数字只测了一次（部分重复运行有 10% 到 30% 波动，见第 8 节）。
- 候选版本：`pdf-extract` 0.12.1、`lopdf` 0.48.0、`pdfium-render` 0.9.7。`mupdf` 为 AGPL-3.0，按 ADR-0003 排除，未测。

## 2. 样本

受控样本（Chrome headless 由小 HTML 生成，不含任何客户数据）：

| 编号 | 内容 | 文件 |
|---|---|---|
| a | 中英混排 Datasheet 页，含 4 行寄存器表 | `pdf/a.pdf` |
| b | 两栏页，中英混排 | `pdf/b.pdf` |
| c | SVG 框图：CPU、AHB Bus、UART、I2C、GPIO，加图注 | `pdf/c.pdf` |
| d | 仅含一张栅格图的“扫描页”，无文字层 | `pdf/d.pdf` |
| e | 嵌入栅格照片加图注 | `pdf/e.pdf` |
| f1 | a 的前 20000 字节（截断） | `pdf/f_trunc.pdf` |
| f2 | 100 字节随机数据；空文件 | `pdf/f_garbage.pdf`、`pdf/f_empty.pdf` |
| f3 | a 加密码 `pw123`（lopdf 生成，RC4 128 位） | `pdf/f_enc.pdf` |

真实 PDF：从本机 Downloads 选了 4 份公开资料（没有读取任何 `客户` 目录，也跳过了含内部或保密迹象的文件，如 Jetson Thor 的 TRM 和 Thermal 指南）：

| 文件 | 页数 | 大小 | 性质 |
|---|---|---|---|
| `i226.pdf`（Intel I225/I226 Datasheet） | 59 | 2.1 MB | 英文，寄存器表多，含矢量图 |
| Intel RealSense D400 Datasheet 2025-08 | 159 | 5.4 MB | 英文，多图 |
| ETG.2200 EtherCAT Implementation Guide | 107 | 5.2 MB | 英文，流程图为栅格图 |
| NS4120 音频功放数据手册 | 12 | 1.3 MB | 中文，整份是扫描页，无文字层 |

## 3. 实测：候选库

### 3.1 受控样本

| 样本 | pdf-extract 0.12.1 | lopdf 0.48 `extract_text` | pdfium-render 0.9.7 `text()` |
|---|---|---|---|
| a 表格 | 成功。CJK 正确。每行一条，列之间只有空格，行完整保留 | 成功。CJK 正确。每个单元格独占一行，行结构丢失 | 成功。CJK 正确。每行一条，与 pdf-extract 相同 |
| b 两栏 | 成功。栏一和栏二连续输出，顺序正确，但栏间没有分隔标记 | 成功。顺序同左 | 成功。顺序同左，没有分隔标记 |
| c 框图 | 成功。文字残缺：`UAR T`，箭头和连接关系完全没有 | 成功。标签逐个独占一行，无位置 | 成功。`CPU AHB Bus` 被并成一行，其余标签各一行，无连接关系 |
| d 扫描页 | 成功，0 字符 | 成功，0 字符 | 成功，0 字符 |
| e 照片加图注 | 成功。只有文字，图被忽略 | 同左 | 同左，`objs` 能看到 1 个 Image 对象 |
| f1 截断 | 返回错误：`failed parsing cross reference table` | 返回成功但只有 22 字符，静默丢内容 | 返回错误 `FormatError` |
| f2 随机数据 / 空文件 | 返回错误 `invalid file header` | 返回错误 | 返回错误 `FormatError` |
| f3 加密 | 返回错误：`supplied password is incorrect` | `is_encrypted=true`，页数读成 0 | 无密码返回 `PasswordError`；给密码 `pw123` 后正常抽取；错密码返回 `PasswordError` |

三个库在全部样本上都没有 panic、没有挂起（我在外层加了 `catch_unwind`，未触发）。

### 3.2 真实 PDF：整份抽取

| 文件（页数） | pdf-extract 时间 / 峰值内存 / 字符 | lopdf 时间 / 峰值内存 / 字符 | pdfium 时间 / 峰值内存 / 字符 |
|---|---|---|---|
| i226（59） | 514 ms / 31.2 MB / 94,823 | 219 ms / 35.3 MB / 114,681 | 299 ms / 18.3 MB / 89,032 |
| RealSense（159） | 1,457 ms / 61.8 MB / 220,300 | 612 ms / 68.3 MB / 264,952 | 698 ms / 22.8 MB / 207,704 |
| ETG.2200（107） | 877 ms / 40.9 MB / 194,989 | 351 ms / 39.3 MB / 220,381 | 516 ms / 21.5 MB / 192,681 |
| NS4120（12，扫描件） | 10 ms / 7.7 MB / 0（12 页空） | 6 ms / 8.6 MB / 0 | 15 ms / 10.4 MB / 0 |

- 字符数差异：lopdf 多 15% 到 20%，因为每个单元格独占一行，多出换行。pdf-extract 与 pdfium 接近。
- 三者在 NS4120 上都得到 12 页全空，没有报错。这与 ADR-0070 的 P5 `no_text_layer` 一致，但库本身不给“该页无文字”的显式状态，需要自己判断空串。
- 单页抽取：pdfium 能按页直接取（`pages().get(i).text()`），RealSense 第 1 页含进程启动共 42 ms。pdf-extract 有 `extract_text_by_pages`（一次抽完全部页）和 `output_doc_page`（单页，需先加载整份文档），没有“只解析指定页”的入口。lopdf 有 `extract_text(&[页号])`。
- 峰值内存（整份）：pdfium 18 到 23 MB，pdf-extract 31 到 62 MB，lopdf 35 到 68 MB。

### 3.3 位置信息（能否重建版面）

| 候选 | 是否暴露字符位置 | 实测 |
|---|---|---|
| pdf-extract | 通过 `OutputDev` trait 的 `output_character(trm, width, spacing, font_size, char)` 逐字符给出变换矩阵，另有 `fill`、`stroke` 回调给出矢量路径 | 已验证：a 页拿到 284 个字符的 x、y、字号，如 `x=33.7 y=739.5 fs=24`。c 页回调到 9 次 stroke，a 页 49 次 fill（表格边框） |
| lopdf | 不直接给。`extract_text` 只返回字符串。要位置需自己解析 content stream 的 `Tm`、`Td`、字体宽度 | 未实现（工作量等于重写 pdf-extract 的一半） |
| pdfium-render | `page.text().chars()` 每个字符有 `loose_bounds()`、`tight_bounds()`、`origin()`、`unscaled_font_size()`；`page.objects()` 给出 Text、Path、Image、Shading、Form 对象及其 `bounds()` | 已验证：用它们做了行聚类、单元格切分、栏检测（见 4.1） |

### 3.4 渲染

pdfium-render 的 `render_with_config` 把页渲染成位图。150 dpi、Letter 页，实测：

| 页 | 尺寸 | 渲染耗时 | PNG 大小 |
|---|---|---|---|
| c（SVG 框图） | 1275x1650 | 14 ms | 82 KB |
| d（扫描页） | 1275x1650 | 16 ms | 107 KB |
| e（照片） | 1275x1650 | 24 ms | 679 KB |
| RealSense p20 | 1275x1650 | 24 ms（进程总 47 ms，峰值 30.9 MB） | 370 KB |
| ETG p27（含栅格流程图） | 1240x1754 | 62 ms | 893 KB |

渲染结果经目视检查（c 页、ETG p27、i226 p21）：中文、箭头、方框、旋转文字都正确。pdf-extract 和 lopdf 都不能渲染。

### 3.5 体积、依赖、许可证

| 项 | pdf-extract + lopdf（`spike`） | pdfium-render（`spike2`） |
|---|---|---|
| release 可执行文件（基线空程序 125 KB） | 3.42 MB（含 lopdf 0.42 与 0.48 两份，因 pdf-extract 依赖 `lopdf ^0.42`；只用 pdf-extract 时应更小） | 1.56 MB（含 `image` 的 png 特性） |
| 传递依赖数（crate 去重） | 133 | 36 |
| 运行时额外文件 | 无 | `pdfium.dll` 7,867,392 字节（Windows x64，`pdfium-win-x64.tgz` 压缩包 4.05 MB） |
| Rust 依赖许可证 | 全部为 MIT、Apache-2.0、BSD、ISC、Zlib、Unicode-3.0、Unlicense 等；`r-efi` 为 `MIT OR Apache-2.0 OR LGPL-2.1-or-later`（可选 MIT，满足 ADR-0003） | 同左，无 GPL/LGPL 项 |
| 原生库许可证 | 无 | 包内 `LICENSE`（pdfium-binaries，MIT）；`licenses/` 含 pdfium（BSD 加 Apache-2.0）、freetype（FTL）、abseil、icu（Unicode-3.0）、lcms、libjpeg-turbo、openjpeg（BSD-2）、harfbuzz（Old MIT）、zlib、libpng、agg23 等 18 份，均为宽松许可证。对 `licenses/` 做 grep 命中的 “gpl” 只出现在 dragonbox、icu、llvm-libc 的许可证文本里，是对 GPL 兼容性的说明，不是 GPL 条款 |

## 4. 版面与图片：三条路线的实测

### 4.1 R1：只用文字，靠位置重建版面

用 pdfium 的字符位置写了约 40 行的试验代码（`spike2/src/main.rs` 的 `layout_cols`，在仓库外）：按基线 y 聚类成行，行内相邻字符间距大于 1.2 倍字号就切成单元格并插入 ` | `，再找页面中部最宽的空白竖带做分栏判断，两侧基线对齐率高于 0.6 时判为表格而不是分栏。

| 样本 | 结果 |
|---|---|
| a 寄存器表 | 行完整，4 行 4 列，单元格边界清楚。简单合并行时，CJK 字符之间的空格会产生多余的 ` |  | `，需要按字宽而不是固定阈值切分 |
| b 两栏 | 简单行合并把两栏交错成乱序（实测：第二栏首行排在第一栏之前）。加上栏检测后正确输出 `[2 columns]`，先栏一后栏二。缺陷：跨栏标题被并入左栏 |
| c 框图 | 得到相对位置：`CPU | AHB Bus` 同一行，UART 在上，I2C、GPIO 在下。箭头和线条不在文字里，连接关系丢失 |
| i226 第 5 页（表格页） | 判为 `[table-like, aligned=0.94]` |
| i226 第 10、21、30 页 | 未被判为多栏或表格，按行输出。第 30 页的寄存器位域表按“编号 | 字段名 | 描述”切成单元格，但多行单元格的续行会与相邻行交错 |

结论：R1 对单行表格行、两栏正文可用，对多行单元格、跨栏标题、图中文字不可靠。栏检测的阈值只在 3 份样本加 4 份文档上试过，没有标注数据，不能给准确率。

### 4.2 R2：整页渲染成 PNG 交给视觉模型

- 技术上最稳：渲染 14 到 62 ms 一页，150 dpi 的 Letter 页 PNG 82 KB 到 893 KB。框图、流程图、旋转文字、栅格图里的文字都完整。
- 成本：Anthropic 文档写明每页图片最多 1,568 个视觉 token，每页抽出的文字约 1,500 到 3,000 token。一页图片的 token 与一页文字同量级。
- 约束：端点必须声明 `vision`；图片不能脱敏，按 RL-08 和 ADR-0063 I6 要逐张确认；每次最多 20 页时，最坏要确认 20 张。整份 PDF 每页都发图会让确认变成负担。

### 4.3 R3：文字加位置，只对“图页”另附页面图

“图页”检测，在 3 份真实文档上实测（pdfium 对象类型，一次遍历，i226 全文 363 ms，RealSense 860 ms，ETG 590 ms）：

| 判据 | i226（59 页） | RealSense（159 页） | ETG.2200（107 页） | 评价 |
|---|---|---|---|---|
| 路径对象数 ≥ 40 | 39 页（66%） | 96 页（60%） | 29 页（27%） | 不可用：表格边框会触发 |
| 栅格图面积 > 页面 10% | 13 页 | 29 页 | 37 页 | 可用，抓到 ETG 第 27 页的栅格流程图（目视确认） |
| 曲线或斜线段 ≥ 12 | 1 页（第 21 页，EEE 矢量时序图，目视确认） | 0 页 | 1 页 | 可抓非直角矢量图 |
| 无文字层 | 1 页 | 0 页 | 0 页 | 抓扫描页；NS4120 全部 12 页命中 |
| 三项合并后标记页占比 | 15/59（25%） | 29/159（18%） | 38/107（36%） | 每次最多 20 页时约 4 到 7 页 |

已知漏检：样本 c（SVG 框图，全是直角线和方框）三项判据都没命中。纯直角矢量框图与表格线在对象层面无法区分，试验里没有找到便宜的判据。

另外看了 i226 第 21 页的文字层：图中标签被拆成碎片（`f r e s h`、`Wa k e`、`S l eep`），模型只读文字会得到噪声。ETG 第 27 页的流程图是栅格，文字层只有正文，图中的步骤名完全没有。

### 4.4 路线对比

| 项 | R1 文字加位置重建 | R2 全部页发图 | R3 混合 |
|---|---|---|---|
| 表格行 | 单行可用，多行单元格易错 | 视觉模型读取 | 文字用 R1，标记页另附图 |
| 多栏 | 栏检测可用，需调参 | 视觉模型读取 | 同 R1 |
| 框图、流程图 | 不可用（c 页丢连线；ETG 流程图零文字） | 可用 | 标记页可用；纯直角矢量图漏检 |
| 扫描页 | 空，只报 `no_text_layer` | 可用，不需 OCR | 无文字层页自动附图 |
| 需要 vision 端点 | 否 | 是 | 仅图页需要，其余页文字照常 |
| 确认次数 | 0 | 每页 1 次 | 标记页 1 次，实测约占 18% 到 36% |
| token | 文字页数 x 1,500–3,000 | 每页约 1,568 加文字 | 文字加标记页图 |
| 实现代价 | 约 100 行启发式，需要更多真实页调参 | 渲染加确认，代码最少 | R1 加 R2 的合集 |
| RL-08 影响 | 文字按 ADR-0070 的凭据规则处理 | 图片内文字无法过凭据脱敏，只能靠逐张确认 | 同 R2 |

## 5. 业界做法（调研，来源见第 10 节）

只列经页面核实的事实，页面没写的标“未核实”。

| 项目 | 做法 | 许可证、依赖 | 能否搬到纯 Rust 或 pdfium 桌面应用 |
|---|---|---|---|
| Anthropic PDF 支持 | 每页同时给模型“页面图片加该页抽出的文字”，所以图表和框图可读。限制：请求 128 MB，每请求最多 600 页（上下文小于 1M 时 100 页），不支持加密 PDF | 服务端能力，不是库 | 思路可搬：文字加页面图并行。Serux 不能用其 document block（ADR-0070 已否决），但可由客户端自己渲染页面图，对应 R3 |
| pymupdf4llm | 在 PyMuPDF 之上输出 Markdown。表格默认 `table_strategy="lines_strict"`（只认矢量线），可选 `"lines"`；`write_images`、`dpi=150`；`graphics` 用 `cluster_drawings()` 把矢量图聚成包围盒，`graphics_limit` 限制数量；表头按字号统计分级 | AGPL-3.0，Python | 许可证不可用。思路可搬：矢量线推表格、矢量图聚类成区域、字号统计分级标题 |
| Docling（71.6k 星） | 解析器提取带坐标的文字 token 并渲染每页位图；版面模型（源自 RT-DETR，用 DocLayNet 重训，ONNX Runtime，72 dpi 输入）预测框和类别；与文字 token 相交成段落、标题、表格、图；TableFormer 处理表格（每表 2 到 6 秒）；最后推断阅读顺序、匹配图与图注。备选后端 pypdfium 更快更省内存但表格差。基准（225 页，无 OCR）：原生后端 0.60 到 1.34 页/秒、约 6.2 GB；pypdfium 后端 0.94 到 2.45 页/秒、约 2.4 到 2.6 GB | 代码 MIT，Python 3.10+，模型各自许可证 | 整套不可搬。可搬的是流程：文字 token 加位置，与版面框相交；图与图注就近匹配。版面模型本身要 ONNX 推理，体积和授权另议 |
| MinerU（84.9k 星） | 分层：`flash` 层用启发式，低置信页转版面模型；`basic` 及以上用 ONNX 或 PyTorch 模型，下载约 0.8 到 3 GB，内存 2 到 16 GB | “MinerU 开源许可证”，基于 Apache 2.0 加附加条件（条件页面未列），Python 3.11 到 3.14 | 不可搬。唯一可借：先用便宜的启发式，只对低置信页升级到重处理 |
| marker（41.2k 星） | 干净数字页用 ONNX 检测器加 OrderNet 排序；复杂页和扫描页走 VLM；数字表格用文字层加启发式重建，输出 HTML table；可选 `--use_llm` | 代码 Apache 2.0，模型权重为改版 AI Pubs Open RAIL-M（商用有限制），Python 加 PyTorch | 不可搬，权重许可证对商用有限制。可借：数字表格直接用文字层重建，只对复杂页升级 |
| unstructured | `fast`（pdfminer 抽文字）、`hi_res`（detectron2_onnx 版面）、`ocr_only`（Tesseract）；页面说 `hi_res` 在多栏文档里排序有困难 | 页面未写许可证和 poppler 依赖（未核实） | 不可搬。印证了“多栏阅读顺序靠纯版面模型也不稳” |
| pdfplumber | 每个字符、线、矩形、曲线、图片都有 `x0 x1 top bottom` 坐标；表格检测：找线（或由文字对齐推出的线）、合并、求交点、取最小矩形为单元格、合并相邻单元格成表；策略 `lines`、`lines_strict`、`text`、`explicit`，容差默认 3 pt | MIT，Python，基于 pdfminer.six | 算法最容易搬：线交点法几十行 Rust 即可，输入就是 pdfium 的 Path 对象 bounds 和 Text 字符 bounds |

### 可搬到 Rust 加 pdfium 的做法

1. 用字符 bounds 做行聚类、列切分、栏检测（本文已验证原型）。
2. pdfplumber 的“线交点求单元格”：对矢量表格比纯文字对齐可靠，输入来自 pdfium 的 Path 对象。第一版没做，属于下一步。
3. pymupdf4llm 的“矢量图聚类成区域”：只对图区域渲染并裁剪，而不是整页，可以减少 token 和确认的信息量。pdfium 能渲染并裁剪，聚类算法需自己写（未验证）。
4. 字号统计分级标题：实现简单（pdfium 给 `unscaled_font_size`），对数据手册的章节结构有用。
5. “便宜启发式先行，只对可疑页升级”：MinerU、marker、Anthropic 都是这个形态，对应 R3。
6. 不可搬：所有版面模型（Docling、MinerU、marker、unstructured）。它们要 PyTorch 或 ONNX 加数百 MB 到数 GB 的权重，且部分权重许可证限制商用。

## 6. poppler 与 pdftoppm 是什么

poppler 是一套开源的 PDF 处理程序和库，主要在 Linux 和 Unix 系统里使用，很多发行版自带。`pdftoppm` 是其中一个命令行程序，作用是把 PDF 的每一页转成图片文件（PPM、PNG、JPEG）。`pdfinfo` 是同一套里读页数和元数据的程序。Claude Code 参考实现把它们当“外部工具”，调用它们把 PDF 页转成图再发给模型。

对 Serux 的含义：Windows 上没有 poppler，用户必须另外下载安装并配好 PATH。Serux 是随安装包分发的桌面应用，不能要求 FAE 先装第三方程序，所以 ADR-0070 不借用这条路径。本文测的 pdfium 把同样的“页转图片”能力放进随应用分发的一个 DLL 里。poppler 的许可证本 spike 未核实；按通行信息为 GPL 系，若属实则不符合 ADR-0003。

## 7. 建议

1. 抽取后端选 `pdfium-render` 加随包分发的 `pdfium.dll`，不选 `pdf-extract`、`lopdf`。依据（均为本文实测）：
   - 整份抽取最快或次快，峰值内存 18 到 23 MB，低于另两者的 31 到 68 MB。
   - 同一个库提供文字、字符坐标、对象类型（Text、Path、Image）和页面渲染，R1、R3 所需的输入都有。另两者不能渲染。
   - 加密有明确错误 `PasswordError`，且支持传密码，ADR-0070 P5 的 `encrypted` 以后可以扩展到“输入密码”。
   - 损坏文件返回错误，不静默丢内容。lopdf 对截断文件返回成功但只有 22 字符，pdf-extract 的错误信息可用但不分类。
   - 依赖少：36 个 crate，对比 133 个，且不需要同时存在 lopdf 0.42 与 0.48 两个版本。
2. 设计按 R3 走，分两期：
   - 第一期（不依赖 vision）：文字加轻量版面。输出每页文字，表格行用 ` | ` 分隔单元格，两栏页先栏一后栏二。每页除 `ok`、`no_text_layer`、`extract_failed` 外，增加一个提示字段 `has_figure`（栅格图面积超过页面 10%，或曲线斜线段不少于 12，或无文字层）。模型据此告诉 FAE “第 N 页有图，文字不足以回答”。
   - 第二期（端点声明 `vision` 之后）：对 `has_figure` 页提供 `read_pdf_page_image`，渲染 150 dpi PNG，逐张确认（ADR-0063 I6）。不对没标记的页发图。
3. 第一期不要承诺“框图可读”。样本 c 的纯直角矢量框图未被标记，ETG 流程图的文字层为零。ADR-0070 P8、P10 应写明：图和复杂表格需要第二期的页面图。
4. 保持 ADR-0070 的限制：每次 20 页、64 KiB、20 s。实测 20 页文字抽取远低于此（RealSense 159 页整份 698 ms）。时间上限主要防坏文件和 pdfium 内部卡死。
5. 在独立子进程里跑 pdfium，不只是线程加 `catch_unwind`。pdfium 是 C++ 原生代码，解析不可信文件时发生段错误，`catch_unwind` 抓不到，会拖垮整个 Tauri 进程（与 RL-06 冲突）。本 spike 没有触发崩溃，也没有测子进程方案，属于设计建议，需要在实现阶段验证。

## 8. 依赖与分发影响

| 项 | 内容 |
|---|---|
| 新 Rust 依赖 | `pdfium-render = 0.9.7`（MIT OR Apache-2.0）。其默认特性带 `image` 0.25 和 `thread_safe`。试验里 `image` 只开了 `png` 特性用于保存 PNG。整棵依赖树 36 个 crate，许可证全部在 ADR-0003 清单内 |
| 要新增的 `deny.toml` 例外 | 本文未改 `deny.toml`。依赖树中 `r-efi` 为 `MIT OR Apache-2.0 OR LGPL-2.1-or-later`，`cargo deny` 通常按 OR 取可用项通过，但本文没有运行 `cargo deny`，需要实现时核对 |
| 原生库 | `pdfium.dll`（Windows x64）7,867,392 字节，随安装包作为 Tauri 资源。压缩包 4.05 MB。预编译来源 `bblanchon/pdfium-binaries`（仓库 MIT），本次用的发行标签 `chromium/8193`；另有 `pdfium-win-x86.tgz`、V8 变体（13.3 MB，不需要） |
| 许可证文件 | 包内 `licenses/` 18 份（pdfium、freetype、icu、lcms、libjpeg-turbo、openjpeg、harfbuzz、zlib、libpng、abseil、agg23 等），全部宽松许可证。安装包需要带上这些声明文件 |
| 加载方式 | 运行时动态加载（`Pdfium::bind_to_library`）。试验中用相对路径加载成功。应用需要用绝对路径指向资源目录，并校验文件存在，找不到时 `read_pdf` 返回明确的 `unavailable`，不影响其他功能 |
| 完整性 | 建议在构建时固定 DLL 的 SHA-256，运行时校验后再加载，避免被替换。本文未实现 |
| 可执行文件增量 | 约 +1.4 MB（1.56 MB 对 125 KB 空程序基线，包含 `image`），加上 7.87 MB 的 DLL，合计约 9.3 MB |
| 其他平台 | 本文只测了 Windows x64。同一发布页有 linux、macOS 等包（本次只核对了 win-x64 与 win-x86 的资产名，未下载其他平台） |
| 备选 | `pdfium-render` 有 `static` 特性可静态链接，需要自己提供静态 `libpdfium.a`，本文未测。若 ADR 要求单文件分发，需要另做一次 spike |

## 9. 未验证

- 只测了 Windows x64。Linux、macOS 的 pdfium 包、Tauri 资源打包路径、签名与杀毒误报都没测。
- 仅 4 份真实文档加 8 份受控样本。没有测：竖排中文、未嵌入字体的 CJK、超大页、128 MiB 文件、含数千页的文档、AES-256 加密、真实世界的损坏文件（只测了人工截断）。
- 版面启发式（行聚类、栏检测、表格判定）是原型，只在 3 份文档的 4 个页面上目视核对，没有标注数据，不能给准确率或召回率。已知问题：跨栏标题会并入左栏；多行单元格会与邻行交错；纯直角矢量框图不会被标记为图页。
- 图页判据（栅格图面积大于 10%、曲线斜线段不少于 12）的阈值是试验值。标记比例 18% 到 36%，其中多少是真正需要看图的页，没有逐页核对，只目视核对了 ETG 第 27 页与 i226 第 21 页。
- 没有实现线交点求单元格（pdfplumber 法），也没有测矢量图聚类裁剪，第 5 节第 2、3 条是可行性判断，不是实测。
- pdfium 在恶意或畸形 PDF 上的行为（崩溃、死循环、内存暴涨）没有做 fuzz。子进程隔离只是建议。
- 内存是 Windows 峰值工作集，单次测量。时间在重复运行中有波动：i226 的 pdf-extract 整份抽取两次分别为 883 ms 与 514 ms，所以第 3.2 节的绝对值只能看量级，三个库之间的相对顺序（pdfium 内存最低、lopdf 与 pdfium 比 pdf-extract 快）在每次运行中一致。
- 没有跑 `cargo deny`。没有验证 `pdfium-render` 的 `thread_safe` 特性在并发调用下的吞吐。
- 业界调研只读了项目主页和文档摘要。`pymupdf4llm` 主页是空壳 README，细节来自 `Document.to_markdown` 文档页；unstructured 页面未写许可证和 poppler 依赖；MinerU 的附加许可条件、各项目的实际准确率均未核实。没有使用 WebSearch（用户全局规则要求网页浏览走 `wmux browser`，本次调研只用了 WebFetch 读取具体文档页）。

## 10. 来源

- Anthropic PDF 支持文档：https://platform.claude.com/docs/en/build-with-claude/pdf-support（限制 128 MB、600 页或 100 页、每页最多 1,568 视觉 token、文字约 1,500 到 3,000 token、页面图加文字并行）
- Docling 仓库：https://github.com/docling-project/docling；技术报告：https://arxiv.org/abs/2408.09869 与 https://arxiv.org/html/2408.09869v5（流水线、基准数字）
- MinerU：https://github.com/opendatalab/MinerU
- marker：https://github.com/datalab-to/marker
- pymupdf4llm：https://github.com/pymupdf/pymupdf4llm；https://pymupdf.readthedocs.io/en/latest/pymupdf4llm/api.html；https://pymupdf.readthedocs.io/en/latest/classes/document/conversion.html
- pdfplumber：https://github.com/jsvine/pdfplumber
- unstructured：https://docs.unstructured.io/open-source/core-functionality/partitioning
- pdfium 预编译包：https://github.com/bblanchon/pdfium-binaries（发行标签 `chromium/8193`，包内 `LICENSE` 与 `licenses/` 已读）

## 附：复现

实验代码与样本在 `C:\Users\55460\AppData\Local\Temp\pdf-spike`（`spike`：pdf-extract 与 lopdf；`spike2`：pdfium；`mkenc`：生成加密样本；`html`、`pdf`、`real`、`png`）。`spike2` 的模式：`text`、`textall`、`layout`、`objs`、`scan2`、`render`。该目录不在仓库内，不入库。
