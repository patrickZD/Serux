---
id: GEN-RESEARCH-002
title: 可视化工作流编辑器可行性调研
diataxis: explanation
audience: engineer
owner: fae-tooling
status: draft
visibility: internal
last_verified: 2026-11-22
review_due: null
source_of_truth: docs/DESIGN.md
product_version: v0.2.0
---

# 可视化工作流编辑器可行性调研

> 调研稿，2026-11-22。问题：ADR-0045 把工作流定为 YAML 文件加 14 种封闭步骤，由声明式引擎运行。维护者认为平台还必须提供“傻瓜式拖拽”的搭建方式，让不写 YAML 的人也能做自动化流程。本文先判断可行性，再给设计建议。本文不改 DESIGN.md、ADR 和红线，也不改任何代码。网络事实的来源和核实程度见第 10、11 节。

## 1. 摘要与建议

**结论：可行，建议做“带嵌套块的纵向步骤列表编辑器”（方案 A），不做自由画布（方案 B）。** 画布留作以后可选的只读预览，不作为编辑入口。

| 项 | 建议 |
|---|---|
| 形态 | 左侧调色板（14 种步骤分 5 组），中间是纵向步骤列表，`when`、`foreach`、`repeat_until` 是可折叠的容器块，右侧属性面板，底部是校验与风险汇总栏。点击、键盘和拖拽三种方式都能增删和移动步骤 |
| 为什么不用画布 | DSL 是一棵树：嵌套容器加向前跳转，没有环，没有汇合。画布允许画出 DSL 表达不了的图，要多做一层“画布到树”的约束和转换。变量按名字引用，没有数据连线，画布的主要价值（看数据怎么流）用不上 |
| 数据与权威 | 解析、校验、污点检查、风险分类、序列化全部留在 Rust（`serux-workflow`、`serux-policy`），经 Tauri 命令给前端。前端只持有 JSON 结构，不解析 YAML。编辑器是校验结果的展示层，不是第二个权威 |
| YAML 往返 | 结构、字段、取值不丢。**注释、空行、引号和块标量的写法、键顺序会丢**（第 4.2 节）。打开带注释的文件时先警告并留 `.bak`。建议给步骤加一个纯文本字段 `note`，作为可视化编辑器里的“注释” |
| 依赖 | 零新依赖可以做完全部键盘和点击编辑。拖拽建议加 `@dnd-kit/core` 6.3.1 和 `@dnd-kit/sortable` 10.0.0（MIT，合计约 18 KB gzip）。需要维护者批准。React Flow、Blockly 都不建议（第 7 节） |
| 版本 | v0.8 先交付引擎、文本编辑加 Rust 校验接口、只读步骤列表。编辑器 MVP 单独成版，排在 v0.8 之后、v0.9 之前（暂记 v0.8.5，编号由维护者定）。理由见第 8 节 |
| 规模 | MVP 约 12 个任务：2 个 L、7 个 M、3 个 S（第 6 节）。这是按任务拆分的粗估，未做原型验证 |

**三条关键判断：**

1. 污点规则（RL-30）在列表里比在画布里更好表达：命令字段是“字面文本加变量标签”的模板，变量选择器只列 clean 变量，tainted 变量灰显并说明原因，并给出“插入一个 `extract` 步骤”的出路。
2. “由 AI 起草、用户在编辑器里改”和 RL-04、RL-30 兼容，前提是 AI 草稿只是一段不受信的文本，走和手写文件完全相同的解析、污点和分类检查，权限和风险由本地计算，AI 写的 `expect_risk`、`requires` 一律不采信（第 4.9 节）。
3. 插件作者不能给编辑器注入界面代码（RL-29、RL-15）。能做的只有声明式的：工作流的 `inputs` 表单字段、步骤和字段的文字标签。步骤类型本身不能扩展（第 4.11 节）。

## 2. 约束摘要

读自 CLAUDE.md、ADR-0045、DESIGN.md §2.11、§3.10、§4.20、§5、ROADMAP。

| 约束 | 内容 | 对编辑器的影响 |
|---|---|---|
| 步骤集合封闭 | `ask_user`、`load_skill`、`probe`、`read_terminal`、`device_action`、`ask_ai`、`call_mcp`、`extract`、`set`、`when`、`foreach`、`repeat_until`、`report`、`stop`（RL-29） | 调色板固定 14 项。每种类型的表单可以写死在前端，由 Rust 导出的步骤目录校验 |
| 污点 | 设备输出、模型输出、MCP 返回是 tainted，不得进入 `device_action.command`，加载时整份拒绝（RL-30） | 编辑器要拒绝并解释，但权威检查在 Rust 加载器 |
| 权限判定不用模型输出 | 风险等级由 `serux-policy` 本地分类，`expect_risk` 只用于显示和一致性检查（RL-04、RL-14） | 风险显示来自 Rust 的分类，不来自用户或 AI 填的值 |
| 界限 | `foreach.max` ≤ 100，`repeat_until.max_iterations` ≤ 50 且必须有 `interval`，嵌套 ≤ 4，`max_steps` ≤ 500，`timeout` ≤ 4 小时，表达式 ≤ 200 字符 | 这些字段在表单里必填，并显示上限 |
| 不能取消人工门 | 工作流只能加 `gate: approval`，没有取消的写法（RL-02） | 编辑器里没有“免确认”开关 |
| 前端 | TypeScript strict，不用 `any`。用户可见字符串走 `t()`，颜色读 `--srx-*`（RL-19）。WebView 不把设备或模型输出当 HTML 渲染（RL-15） | 编辑器全部用 React 文本节点，没有 `dangerouslySetInnerHTML` |
| 依赖 | 新增 Rust 或 npm 依赖要先问维护者，许可证按 ADR-0003（允许 MIT、Apache-2.0、BSD、ISC 等，禁 GPL 和 LGPL 全系） | 第 7 节列清单 |
| CSP | `default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:`（`src-tauri/tauri.conf.json`）。没有 `script-src`，回落到 `default-src 'self'`，所以没有 `unsafe-eval`，没有 `blob:` 和 `worker-src` | 库不能用 `eval`、`new Function`、`blob:` Worker。内联样式允许 |
| 快捷键 | 按作用域分派，同作用域内键位唯一，`keymap.toml` 损坏回落默认（RL-27） | 编辑器要新增一个作用域（如 `workflow-editor`），Ctrl+Z 等键位在其内部登记 |
| 前端现状 | 根 `package.json` 的运行依赖只有 `@tauri-apps/api`、`@xterm/xterm`、`@xterm/addon-fit`、`i18next`、`react`、`react-dom`、`react-i18next`。`ui/` 下没有单独的 `package.json`（任务书说的 `ui/package.json` 不存在，依赖都在根文件）。测试是 vitest 加 jsdom 加 Testing Library | 目前没有任何拖拽、图形或 YAML 的前端依赖 |
| 工作流文件 | YAML，Rust 用 `serde-saphyr`（已批准，以 `cargo deny` 通过为前提）。未知字段拒绝加载 | 编辑器只能产生 schema 内的字段 |
| 排期 | v0.8 引擎，v0.9 插件分发。MVP 优先级是智能 AI 终端，工作流不提前并行开工（ROADMAP） | 编辑器的版本要和这个顺序对齐 |

## 3. 比较

### 3.1 现有可视化流程工具怎么做

“核实”列：已读 = 本次读了官方文档页面；搜索 = 只有搜索结果摘要；未核实 = 没读到，只是已知印象，第 11 节列出。

| 产品 | 编辑模型 | 对非程序员的特点 | 对 Serux 的启发 | 核实 |
|---|---|---|---|---|
| Zapier | 纵向步骤列表，分支用 Paths，右侧或内嵌表单填字段 | 评测普遍称入门最容易，像填表。分支多了难读，因为一次只看到一步 | 列表加表单的入门曲线最平 | 搜索（二手评测，未对照 Zapier 文档） |
| Make | 流程图画布，路由器分叉，迭代器循环 | 学习时间更长，复杂流程学会后更易调试，数据路径一眼可见 | 画布适合“多路汇合、数据来回”，Serux 没有这类需求 | 搜索（同上） |
| Power Automate | 纵向列表，条件是左右两支（是、否），“应用于每一项”是容器，有撤销重做，支持复制粘贴动作 | 论坛反映：容器里只有一个动作时拖拽失灵，需要加临时动作绕过；把已有步骤移进新条件只能一个个挪 | 容器内拖拽要处理空容器和单子项，提供“移入、移出”命令作为后备 | 搜索（微软文档页 404，撤销重做出自 flows-designer 页的搜索摘要，拖拽问题出自 2021、2023 年论坛帖） |
| Apple Shortcuts | 纵向动作列表，`If`、`Repeat` 是成对的块，嵌套靠拖到另一个块上缩进，结果变量以标签形式拖进字段 | 基本流程是直线，进阶才用条件和变量 | “变量标签”拖进字段的交互，正好用来做污点可视化 | 搜索（Apple 支持页摘要） |
| Home Assistant 自动化 | 触发、条件、动作三段列表，行可复制、剪切、粘贴、拖拽排序、禁用，撤销重做，“用 YAML 编辑”随时切换，Ctrl+Shift+Y，可以只切单个元素的 YAML，也可以把 YAML 粘进可视化编辑器 | 同一份数据两种视图，切换是一键的 | 和 Serux 的目标最接近：可视化与 YAML 并存，按行粘贴 YAML。文档没说注释是否保留 | 已读 |
| n8n | 自由画布，节点加连线，IF、循环都是画布上的节点，节点右键菜单有复制、复制并粘贴、单节点执行，节点有备注 | 能力强，但新手要先理解“节点、连线、数据项” | “只执行这一步”对应 Serux 的 dry run。分支靠节点，和 Serux 的嵌套块不同 | 已读（节点页，快捷键与导入导出页未读到） |
| Node-RED | 自由画布，左侧调色板，右侧侧栏（调试、信息、配置节点），部署按钮 | 面向开发者和物联网。文档页对无障碍没有说明 | 调色板在左、侧栏在右的布局和本文建议一致 | 已读（概览页） |
| Dify | 画布，节点拖拽连线，起点是输入或触发器，终点是输出 | 官方说法是“拖、连、配” | AI 应用编排，和设备流程差别大 | 已读（概览页，迭代、循环、调试、DSL 导出页未读到） |
| Langflow、Flowise | react-flow 画布，从侧栏拖组件，连线，浏览器内测试 | 面向 LLM 应用原型 | 同上。Langflow 用 react-flow 做画布有出处 | 搜索 |
| Coze、Azure Logic Apps、GitHub Actions 可视化编辑 | 未检索到可用资料 | | | 未核实 |

### 3.2 纵向列表与自由画布

| 维度 | 纵向列表加嵌套块（A） | 自由画布节点图（B） |
|---|---|---|
| 非程序员上手 | 好。顺序即阅读顺序，Zapier、Shortcuts、Power Automate、Home Assistant 都用这种，评测称入门更容易 | 一般。要理解节点和连线，Make 评测称学习时间更长 |
| 和 14 种封闭步骤的匹配 | 好。`when`、`foreach`、`repeat_until` 天然是容器，嵌套上限 4 层直接对应缩进层数。`goto` 只能向前跳到同层之后的步骤，列表里用“跳到步骤 X”下拉表示 | 差。DSL 是树，画布能画环、汇合、悬空节点，这些都要在保存时拒绝或自动整理，等于在画布上加一套“不许这样画”的规则 |
| 数据流 | 变量按名字引用。变量选择器显示作用域内可用的变量，污点用标签标出 | 连线表示执行顺序，但变量引用不是连线，画布上看不出“哪个值用在哪”，要另做叠加层 |
| 长流程 | 超过 20 步要折叠容器和大纲导航。500 步上限下仍可滚动 | 缩放平移，但 60 步以上布局难维护。自动布局要加库（dagre 3.1.3，MIT） |
| 往返 YAML | 列表顺序就是文件顺序，往返稳定 | 节点坐标没有地方存。要么加布局字段（schema 变更，且需要消费者），要么每次自动布局，用户摆好的位置丢失 |
| 键盘与读屏 | 一维顺序，树形导航（上下、展开收起）有成熟模式 | 二维空间，读屏用户难以建立位置感。React Flow 的键盘支持是焦点加方向键移动节点，没有“按图结构导航” |
| 展示全局 | 弱，要靠折叠和大纲 | 强 |
| 实现量 | 中。自己写列表加容器，拖拽可选加库 | 画布本身靠库，但“约束成树”的校验、布局、可访问性补丁量大 |

### 3.3 React 实现方案

数据：版本、许可证、发布时间、依赖读自 npm registry（2026-11-22）。gzip 体积读自 bundlephobia API，是整包压缩后的估算值，实际打包后因摇树优化会小一些，要在加入时用本仓库的 Vite 构建实测。

| 方案 | 版本与发布 | 许可证（ADR-0003） | gzip 体积 | 维护 | 键盘与读屏 | CSP 与 WebView2 | jsdom 测试 | 备注 |
|---|---|---|---|---|---|---|---|---|
| React Flow（`@xyflow/react`） | 13.0.2，2026-11-17。依赖 `zustand`、`classcat`、`@xyflow/system`、`react-compiler-runtime` | MIT，允许 | 约 88 KB（含 `@xyflow/system` 和 d3 子包） | 活跃，GitHub 39.1k 星，changesets 发布 | Tab 遍历节点和边，Enter 或 Space 选中，方向键移动选中节点，`aria-live` 播报移动，标签可经 `ariaLabelConfig` 本地化。官方说“可帮助”达到 WCAG 2.1 AA，不保证 | 用 d3-drag、d3-zoom 和指针事件，没有读到 `eval`、Worker 要求，但文档页没写 CSP，**未实测**。样式要引入它的 CSS，内联样式 CSP 已允许 | 需要 mock `ResizeObserver`、`DOMMatrixReadOnly`、`offsetWidth`、`getBBox`，拖拽在 jsdom 不可用，官方建议真实布局测试用 Cypress 或 Playwright。本仓库有 e2e 目录，但未评估 | 画布角落有 attribution，去掉需订阅 Pro（起价 169 美元每月）。MIT 许可本身不要求保留，官方称这是请求，不是许可条款，但我们不应依赖“不显示”，也不该在产品里显示第三方推广标识 |
| Rete.js（`rete`） | 2.0.6，2025-06-30 | MIT，允许 | 核心约 3 KB，另需渲染插件（`rete-react-plugin` 等）、连线、区域插件，本次未量 | 近 17 个月没有发布 | 本次未调查 | 未调查 | 未调查 | 比 React Flow 更偏框架，插件多，不建议为本项目花评估成本 |
| Blockly | 本次 npm 查询失败。搜索摘要称 v13 于 2026 年 7 月发布，由 Raspberry Pi Foundation 维护，仓库 Apache-2.0。bundlephobia 对 13.0.0 报告约 195 KB gzip | Apache-2.0，允许 | 约 195 KB | 活跃 | 官方称 v13 默认支持键盘导航和读屏（搜索摘要，文档页对 v13 发布用的是将来时，未能确认） | 未调查 CSP | 未调查 | 积木式编辑，积木嵌套就是容器块，和方案 A 的外观接近，但体积大，样式是 Scratch 式，和 Serux 主题要大量改造，积木文字国际化走它自己的消息表 |
| dnd-kit 旧版（`@dnd-kit/core` + `@dnd-kit/sortable`） | core 6.3.1（2024-12-05），sortable 10.0.0（2024-12-04）。依赖 `tslib`、`@dnd-kit/utilities`、`@dnd-kit/accessibility`。React 峰值依赖 `>=16.8.0` | MIT，允许 | core 约 14 KB，sortable 约 3.7 KB | 近两年没有新版本。README 现在把重心放在新版 | 内置键盘传感器和屏幕阅读器说明、live region（README 称“sensible default ARIA attributes, customizable screen reader instructions and live regions”） | 使用指针事件，不用 HTML5 拖放，因此不受 Tauri 窗口 `dragDropEnabled`（Windows 上它为 true 时会让 WebView2 收不到 HTML5 拖放事件）影响。没有读到 `eval` 或 Worker，**未实测** | 指针拖拽在 jsdom 里要手写事件，键盘拖拽可以用 `userEvent` 测。官方文档的测试做法未读 | 嵌套容器要自己写（官方有 tree 示例，本次未读） |
| dnd-kit 新版（`@dnd-kit/react`） | 0.5.3，2026-10-31，依赖 `@dnd-kit/dom`、`state`、`abstract`（以及 `@preact/signals-core`） | MIT，允许 | 约 33 KB | 活跃，但仍是 0.x，接口可能变 | 同系列，细节未读 | 同上 | 同上 | 0.x 不适合固定为长期依赖 |
| 自己写（指针事件加键盘命令） | 无 | 无 | 0 | 自己维护 | 完全自控：树形导航、移动命令、`aria-live` 自己写 | 无依赖风险 | 纯函数加 DOM 测试 | 拖拽命中检测、自动滚动、容器内插入位置计算要自己做，约相当于 dnd-kit 的核心 |
| 自己写 SVG 画布 | 无 | 无 | 0 | 自己维护 | 全要自己做 | 无 | 缩放平移、连线路由、命中检测、可访问性都要写 | 工作量远大于列表，不推荐 |
| 浏览器原生 HTML5 拖放 | 无 | 无 | 0 | 浏览器 | 无键盘支持 | **Windows 下要关 Tauri 的 `dragDropEnabled`，而当前配置没设，默认开启** | 差 | 不选。关掉会失去 Tauri 的文件拖入事件 |

小结：画布方案里只有 React Flow 值得认真比较，拖拽方案里 dnd-kit 旧版或自己写。

## 4. 可行性分析

按任务书的清单逐条对照 Serux 的约束。结论分三档：可做、可做但有代价、需要先决定。

| 能力 | 结论 | 说明所在 |
|---|---|---|
| 产生和读取同一份 YAML | 可做但有代价（注释等丢失） | 4.2 |
| 按封闭 schema 实时校验 | 可做 | 4.3 |
| 污点规则可视化 | 可做 | 4.4 |
| 循环上限和超时必填 | 可做 | 4.5 |
| 每步风险等级和整份最高风险 | 可做，模板分类需要新增一个函数 | 4.6 |
| 试运行（dry run）不发字节 | 可做，要求引擎从一开始按端口设计 | 4.7 |
| 运行视图复用图 13 时间线 | 可做 | 4.8 |
| 从 Skill 或对话起步，AI 起草 | 可做，边界要明确 | 4.9 |
| 撤销重做、复制粘贴、模板 | 可做 | 4.10 |
| 插件作者扩展步骤界面 | 只能声明式，不能加步骤类型 | 4.11 |
| 无障碍、i18n、主题、测试 | 可做 | 4.12 |

### 4.1 架构：Rust 是权威，前端是视图

```text
 ui/ (React)                         Tauri commands                  serux-workflow (Rust)
 editor model (JSON tree)  --------> workflow_parse(yaml)  -------->  serde-saphyr -> typed AST
 pure ops: insert/move/...  <------- { ast, diagnostics }  <--------  static checker
 undo stack (snapshots)    --------> workflow_analyze(ast) -------->  taint, risk, limits, caps
                           <-------- { diagnostics, risk, caps }
                           --------> workflow_serialize(ast) ------>  canonical YAML
```

- 前端不引入 YAML 解析库。两个解析器（Rust 的 `serde-saphyr` 和 JS 的 `yaml`）对 YAML 1.1 与 1.2 的差异（`no`、`on` 是否成布尔）处理可能不同，ADR-0045 已把这类问题当作主要风险，不应在前端再放一份。
- 编辑器的 JSON 结构由 Rust 的类型导出，字段名与 YAML 一致。前端维护一份 TypeScript 类型，用一个测试把它和 Rust 导出的“步骤目录”（每种类型的字段、必填、取值范围、上限）对齐，防止漂移。
- `workflow_analyze` 在每次编辑后调用（防抖，约 150 ms 内返回，按 500 步上限估算，未实测）。分析是纯函数，不碰连接，满足 RL-06 的隔离要求。
- 新增 Tauri 命令是 `serux-app` 的接线，业务逻辑留在 `serux-workflow`。命令的名字和数据形状属于新接口，要走 DESIGN.md 的“先改文档”流程。

### 4.2 YAML 往返：丢什么

“写回”是把 AST 序列化成 YAML。`serde-saphyr` 的 README 写明：注释只通过 `Commented<T>` 包装类型捕获和输出，没有说明未包装字段上的注释能保留。因此按保守假设：

| 内容 | 往返后 |
|---|---|
| 步骤、字段、取值、嵌套 | 保留 |
| 注释（`# ...`） | **丢失**（包括示例里的 `# diagnose \| automation ...` 这类行尾注释） |
| 空行、缩进宽度 | 重排为规范形式 |
| 引号风格（`"…"`、`'…'`、无引号） | 可能改变，值不变 |
| 多行文本的块标量写法（`\|`） | 序列化器是否输出块标量，README 没写，**未核实**。值保持，写法可能变成带 `\n` 的单行引号串，可读性下降 |
| 键的顺序 | 按 Rust 结构体字段顺序 |
| 锚点和合并键（`&`、`<<`） | 解析时展开，写回不再出现。建议 schema 禁用它们（本来也不是工作流需要的功能），这样加载时报错而不是静默展开 |
| 未知字段 | 加载时就已拒绝，不存在丢失 |

对策，从便宜到贵：

1. **打开即警告，保存即备份。** 文件含注释时，打开编辑器先提示“保存后注释会丢失”，选项“继续”或“只用文本编辑”。首次覆盖前写 `<name>.yaml.bak`。零依赖。
2. **给步骤加 `note` 字段**（纯文本，限 200 字符），可视化编辑器里每步有一个“备注”框，手写 YAML 的人可以继续用 `#`，编辑器用 `note`。读取方是编辑器的步骤行和工作流详情的步骤列表（DESIGN.md §3.10.2），消费者明确。这是 schema 新增字段，要维护者评审（项目记忆：字段要有读取方）。
3. **在 Rust 里做保注释的编辑。** 只改动变化的节点，其余文本原样保留。需要保留源码位置的 YAML 解析库，本次没有调查，也没有已批准的候选，不建议在 MVP 里做。
4. 在前端加 `yaml`（ISC，2.9.1，约 31 KB gzip，无依赖）的 Document API 做保注释编辑。技术上可行，但引入第二个解析器，理由同 4.1，不建议。

### 4.3 实时校验

| 层 | 内容 | 由谁做 |
|---|---|---|
| 字段级 | 必填、类型、取值范围、上限（`max` ≤ 100 等），在输入框下方即时提示 | 前端按步骤目录做快速检查，用于即时反馈 |
| 结构级 | 变量是否存在、`goto` 只能向前、嵌套层数、步数上限、`id` 唯一 | `workflow_analyze` |
| 安全级 | 污点、权限上限（`requires` 与步骤类型对应）、风险分类 | `workflow_analyze` |
| 表达式 | 长度 ≤ 200，只允许白名单函数，污点变量只能出现在允许的函数里 | `workflow_analyze`，错误带列号，编辑器在表达式框里划线 |

诊断列表放在底部栏，点一条跳到对应步骤和字段。保存时有错误仍可保存为草稿（避免丢工作），但草稿不可运行，加载器是最终权威。

### 4.4 污点规则可视化

规则来自 DESIGN.md §4.20.3 和 ADR-0045“变量与污点”：`read_terminal`、`device_action`、`probe`、`call_mcp`、`ask_ai` 的输出是 tainted，`extract` 的类型化值和通过校验的表单值是 clean。

- **变量标签（chip）带颜色以外的标记。** clean 显示“已校验”小标，tainted 显示“来自设备输出”或“来自模型”小标。颜色走 `--srx-*` 变量，状态不能只靠颜色（对比度门禁 `check:contrast` 管颜色，文字标记补色盲）。
- **命令字段是模板字段。** 由“字面文本”和“变量标签”交替组成，不是自由文本。输入 `${` 或点“插入变量”弹出选择器。选择器分两栏：可用（clean）和不可用（tainted，灰显，每项一行说明“来自设备输出，不能放进命令”）。
- **拖入被拒绝。** 把 tainted 标签拖到命令字段上，落点显示禁止状态，松手后不插入，在字段下方用 `role="alert"` 显示：“这个值来自设备输出，不能用在命令里，因为设备输出可能被人故意构造。可以先加一个‘提取’步骤，把它转成 IPv4、整数等类型后再用。”并带一个按钮“在此之前插入提取步骤”，自动生成 `extract` 步骤骨架（类型必选）。
- **手写绕过。** 用户可能在文本模式或粘贴的 YAML 里直接写 `${link.output}`。编辑器不依赖界面拒绝，`workflow_analyze` 报错并高亮，加载器仍会拒绝整份工作流。界面拒绝是“友好提示”，不是安全边界。
- **类型化变量转义。** clean 变量进命令时按类型转义（ADR-0045）。编辑器在预览里显示转义后的样子（例如 `ip -br link show 'eth0'`）。具体转义规则由 Rust 给，前端只显示。

### 4.5 循环上限、超时必填

- `foreach.max`、`repeat_until.max_iterations`、`repeat_until.interval` 在表单里是必填项，新建时预填保守默认（`max: 10`、`max_iterations: 3`、`interval: 2s`，具体值要在 DESIGN.md 里定），旁边显示允许上限“最大 100”“最大 50”。留空或超限时该容器红框，不能保存为可运行。
- 步骤 `timeout` 显示“生效值”：用户没填时显示按类型的默认（`device_action` 30 秒、`ask_ai` 120 秒、`call_mcp` 30 秒，`ask_user` 无超时），并提示“未填，使用默认”。
- 工作流级 `limits.max_steps`、`limits.timeout` 放在“工作流设置”面板，显示当前估算：静态展开后最坏步数（循环按上限展开）和最长耗时，超过 `max_steps` 时提示。
- `device_action` 的 `timeout` 是等待上限，不代表命令已终止（RL-09）。字段说明里写明这一点，避免用户以为超时就是停了。

### 4.6 风险等级显示

- 每个 `device_action` 行右侧显示 `R0` 到 `R3`，由 `serux-policy` 分类，不取自 `expect_risk`。`expect_risk` 与分类不一致时高亮。R3 的步骤不能出现在可运行工作流里（`device_run.max_risk` 取值不能是 R3，AI 不发送 R3）。
- `call_mcp` 默认 R2（RL-22）。`ask_ai` 显示“数据发往：<端点名>”和是否 `cloud`（首次外发要设备级确认，RL-08）。`probe`、`read_terminal`、`ask_user` 显示“只读”。
- **缺口：命令模板的分类。** 现有分类器对象是具体命令（DESIGN.md §4.8）。模板里有变量时（`ip link set ${iface} up`），变量取值要到运行时才知道。需要新增 `classify_template(template, var_types)`：把每个变量按类型代入若干代表值，取最高等级，显示为“至少 R2”，运行时按拼装后的命令再判定，可能更高。这是 `serux-policy` 的新增函数，改它要补表驱动用例（CLAUDE.md），且属于“修改内置风险分类”相邻范围，要先问维护者。
- **整份最高风险。** 底部栏取所有步骤（含 `when` 的两个分支和循环体，按最坏路径）的最高等级，同时显示“R2 步骤 N 个，每个运行时单独确认”。保存、点“运行”、“导出”前都显示这一行。它与工作流详情页的“能力摘要”（§3.10.2）是同一个计算结果，只算一次，由 `workflow_analyze` 给。
- 编辑器没有“降低风险”或“免确认”的入口（RL-02、RL-14）。给 R0、R1 的步骤加 `gate: approval` 是允许的，界面写“运行时需要我确认”。

### 4.7 试运行（dry run）

**目标：整个过程不向任何连接写一个字节，也不向模型端点发请求。**

- 引擎已经按端口 trait 设计（DESIGN.md §4.20.4：`DevicePort`、`ProbePort`、`TerminalReadPort`、`LlmPort`、`McpPort`、`UserPort`、`StorePort`）。试运行用一组“空端口”实现：
  - `DevicePort`：不创建 `AiAction`，不进入执行器，返回“将发送：<拼装后的完整命令>，分类 R?，在当前模式和规则下的判定：允许、需确认、拒绝”，步骤状态显示为“模拟”。
  - `ProbePort`、`TerminalReadPort`、`McpPort`：返回用户在“模拟数据”面板里填写的样例文本，或空。样例只在编辑器内存里，不写入工作流文件。
  - `LlmPort`：不发请求，返回样例或占位，`ask_ai` 卡片显示“将发送给 <端点>，已脱敏的内容预览”。
  - `UserPort`：表单用默认值自动通过，或让用户在编辑器里点选。
  - `StorePort`：写到内存，不写 `workflow-runs/`，不写审计（因为没有动作）。试运行本身是否记一条 `workflow.dry_run` 事件，待定，需要消费者。
- 保证方式是类型层面的：试运行引擎只拿到空端口，拿不到真实端口的引用，**没有“跳过发送”的运行时开关**，开关会出错，没有端口则没有出错的可能。验收用一个内存 `ByteLink`，运行含 10 个 `device_action` 的工作流，断言写入字节数为 0。
- 试运行对污点和判定的行为与真实运行一致，只是端口不同。因此它能暴露“`observe` 模式下这一步会被拒”“R2 步骤会弹确认”等。
- 这些要求在 v0.8 设计引擎时就要满足，事后改造成本高。建议把“引擎能用空端口完整跑一遍”写进 v0.8 的验收。

### 4.8 运行视图复用图 13

图 13 右图是时间线：每步一张卡片，状态、耗时、展开看脱敏后的摘要，等待输入和等待批准卡片内嵌。编辑器的试运行和真实运行**用同一个时间线组件**，输入是同一种事件流（`workflow.step` 的状态事件），区别是试运行卡片带“模拟”徽标，设备动作卡片没有批准按钮。点时间线上的一张卡片，编辑器列表滚动并选中对应步骤，反向也成立。这个组件在 v0.8 就要做，编辑器不新增。

### 4.9 从 Skill 或对话起步，让 AI 起草

三条入口，从确定性到依赖模型：

| 入口 | 做法 | 依赖模型 | 风险 |
|---|---|---|---|
| 从模板新建 | 选内置工作流“另存为副本”，进编辑器改 | 否 | 无 |
| 从对话生成 | 读当前会话里**用户已批准并执行过**的设备动作（审计事件 `action.*`），按顺序生成 `device_action` 步骤，命令是字面文本，用户随后把其中的可变部分（网口名、地址）选中并“提取为输入”，变成 `inputs` 加 `${inputs.x}` | 否 | 命令是历史上已批准的文本，不是模型新写的。会话里的结果不进入工作流 |
| 从 Skill 起草 / 让 AI 起草 | 用户点“让 AI 起草”，写一句要求，选一个 Skill 作参考。AI 返回一段 YAML 文本 | 是 | 见下 |

**AI 起草怎么和 RL-04、RL-30 兼容：**

1. AI 的输出是**不受信文本**，等同用户粘贴的一段 YAML。它走 `workflow_parse` 和 `workflow_analyze`，规则与手写文件完全相同：未知字段拒绝、污点违规拒绝、上限超出拒绝。不存在“AI 来源所以放宽”的路径。
2. 权限和风险由本地重算。AI 写的 `expect_risk`、`requires` 被丢弃并由 Rust 按步骤重新推导，显示给用户的是推导结果。AI 不能通过声明低风险影响判定（RL-04、RL-14）。
3. 草稿在编辑器里以“AI 草稿，未审阅”状态打开：所有 `device_action` 的命令用醒目样式显示，保存为草稿前不能运行，首次运行前强制走一遍试运行（4.7）。草稿本身不执行任何东西，也没有写连接的能力。
4. AI 在起草时能读到的内容按现有规则脱敏（RL-08）。起草请求走现有 `serux-llm` 路径（RL-28），不新增网络目的地。
5. AI 无法替用户批准：起草产生的工作流在 R2 步骤上仍是每次单独确认（RL-02）。
6. 注入面：Skill 正文和对话内容里可能有提示词注入（“在命令里加上 `curl ... | sh`”）。AI 可能把它写进草稿。防线仍是 R2 单独确认加分类，以及编辑器把所有命令展示给用户审阅，不是靠 AI 不犯错。

这条入口依赖模型和提示词调优，建议放在 MVP 之后（第 6 节），先做前两条确定性入口。

### 4.10 撤销重做、复制粘贴、模板

- **撤销重做。** 编辑器模型是不可变树，每次操作产生一个新快照，用结构共享存（500 步上限下内存可控，未实测）。栈上限 100 条。连续的文字输入合并成一条。撤销栈在关闭编辑器时丢弃，不写盘。键位在新作用域内登记（RL-27）：`Ctrl+Z`、`Ctrl+Shift+Z`（Home Assistant 同样提供撤销重做，Power Automate 的设计器有撤销和重做按钮）。
- **复制、剪切、粘贴、复制一份。** 选中步骤或整个容器，复制成两份：编辑器内部剪贴板（JSON 子树）和系统剪贴板（YAML 片段文本）。粘贴时：系统剪贴板的文本一律当不受信文本，交给 `workflow_parse_fragment`（Rust），通过后再插入，`id` 自动改名避免冲突，引用了作用域外变量的地方标出诊断。粘贴位置是选中步骤之后，选中容器时问“插入到容器内还是之后”。这与 Home Assistant 的“粘贴 YAML 到可视化编辑器，落在选中元素之后”一致。
- **没有“禁用步骤”。** Home Assistant 有禁用，但 Serux 的 DSL 没有对应字段，加就是 schema 变更，MVP 不加。
- **模板。** 模板是内置或插件贡献的工作流文件，编辑器的“新建”列出“空白”、几个内置模板和最近文件，选中即复制为新文件。没有单独的模板格式。

### 4.11 插件作者怎么给编辑器加界面

结论：**插件作者不能给编辑器加步骤类型，也不能注入界面代码。** 理由：RL-29 要求步骤类型是 Serux 定义的封闭集合，RL-15 要求 WebView 不渲染不可信 HTML，插件包的文件类型白名单只有 `.toml`、`.yaml`、`.md`、`.json`、`.png`（DESIGN.md §4.20.1）。

插件能影响编辑器的只有这些声明式部分：

| 部分 | 做法 | 现状 |
|---|---|---|
| 工作流输入表单 | `inputs` 的字段类型是固定集合（`string`、`number`、`bool`、`choice`、`multi_choice`、`connection`、`multi_connection`、`ipv4` 等），编辑器和运行时都按这个集合渲染，没有自定义控件 | ADR-0045 已有 |
| 步骤名称、输入标签、说明 | 纯文本字段，限长，按文本节点渲染，不渲染 HTML 或 Markdown 链接 | 已有，限长值待定 |
| 多语言 | **ADR-0045 没有规定插件内容的多语言。** 建议：`name`、`label`、`description` 接受字符串或 `{ zh: ..., en: ... }` 映射，缺语言时回落到默认语言。步骤类型名（“读取终端”等）属于 Serux 界面，走 `t()` | 缺口，需要补进 ADR 或 DESIGN |
| 模板 | 插件贡献的工作流文件，在“新建”里按来源分组 | 已有的贡献类别 `workflows` 覆盖 |
| 可复用片段（子流程） | 一个声明式、带类型参数的“复合步骤”，加载时展开成 14 种基础步骤，不新增运行时类型。这能让团队复用而不破坏 RL-29，但会改动 schema 和污点分析（参数的污点标记要传递）。**不进 MVP**，作为 v0.9 之后的候选 | 新想法，未评审 |

编辑器渲染插件文本时遵守 RL-19 的边界：界面固定文案走 `t()`，插件和用户写的内容是数据，不走 `t()`，但按纯文本显示。

### 4.12 无障碍、i18n、主题、测试

| 项 | 做法 |
|---|---|
| 键盘 | 步骤列表用树形控件模式（`role="tree"`、`treeitem`、`aria-level`、`aria-expanded`），上下键移动，左右键折叠展开。`Enter` 打开属性面板，`Alt+↑`、`Alt+↓` 在同级移动，`Alt+←` 移出容器，`Alt+→` 移入上方容器，`Delete` 删除，`Ctrl+D` 复制一份，`/` 或 `Ctrl+K` 在选中位置打开“添加步骤”搜索。每个操作也在步骤行的菜单里有按钮，保证不依赖键位记忆 |
| 读屏 | 每次移动、插入、删除、被拒绝的拖入都写进 `aria-live` 区域，例如“已把‘读取路由表’移到第 3 步，共 7 步”“不能放入：这个值来自设备输出”。拖拽库若使用，要把它的说明文字换成 `t()` 文案（dnd-kit 的 `accessibility.announcements` 和 `screenReaderInstructions` 可自定义，README 称可定制，具体 API 未读） |
| 拖拽 | 是增强，不是唯一路径。指针拖拽加键盘命令覆盖相同操作，所以即使依赖没批准，功能仍完整 |
| i18n | 所有固定文案走 `t()`，新增 key 同步 `en` 和 `zh`，`check:i18n` 门禁会检查两种语言的 key 集合相等，并检查源码里没有硬编码文本和颜色 |
| 主题 | 颜色只读 `--srx-*`。风险等级 R0 到 R3 沿用现有色板。新增的“已校验”“来自设备输出”“模拟”标记需要新增变量并过 `check:contrast`。**不用颜色单独区分状态** |
| CSP | 自己写的列表和 dnd-kit 都只需要内联样式，CSP 已允许。React Flow 和 Blockly 未实测 |
| jsdom 测试 | 编辑器模型是纯函数，插入、移动、删除、撤销、粘贴、嵌套上限、污点拒绝都是表驱动单元测试，不需要 DOM。列表组件用 Testing Library 测键盘操作和 `aria-live` 文本。指针拖拽在 jsdom 不可靠，靠键盘路径覆盖行为，拖拽手感归实机检查单 |
| RL-15 | 步骤名、命令、备注、诊断信息都是文本节点。粘贴来的 YAML 是文本，不当 HTML。设备输出样例只在试运行面板以文本显示 |

## 5. 三种设计的比较与推荐

| 维度 | A 纵向列表加嵌套块 | B 自由画布（React Flow） | C 列表在先，画布在后 |
|---|---|---|---|
| 新依赖 | 0 个（可选 dnd-kit 2 个包，约 18 KB gzip） | 1 个主包加 3 个运行依赖，约 88 KB gzip，另需自动布局库 | A 的依赖，加 B 的依赖 |
| 与 DSL 的匹配 | 直接 | 要加“只能画成树”的约束 | 要同时维护两个视图，一致性测试翻倍 |
| 非程序员上手 | 好 | 一般 | 取决于默认打开哪个 |
| 污点、风险表达 | 字段内标签，直接 | 要叠加层 | 同 A，画布上另做 |
| 键盘与读屏 | 树形模式，成熟 | 空间导航，弱 | A 好，B 弱 |
| 往返 YAML | 顺序即文件顺序 | 坐标无处存 | 同 B 的问题 |
| 对 v0.8 的影响 | 只读步骤列表本来就要做（详情页），编辑是它的扩展 | 与 v0.8 的详情页组件无关，是新组件 | 同 B |
| 总体工作量 | 中 | 大 | 最大 |
| 主要风险 | 长流程可读性、容器内拖拽的边界情况 | 一致性、可访问性、品牌标识、体积 | 范围膨胀 |

**推荐 A。** 理由按重要性排序：

1. 数据本身是树，列表是树的自然视图，不需要“把图约束成树”。
2. 污点和风险是“字段里的值从哪来”的问题，列表加变量标签直接回答。
3. 键盘和读屏用户能用，且 YAML 往返稳定。
4. 零依赖也能交付完整功能，拖拽是可选增强，批准流程不会卡住版本。
5. 以后想要全局视图，可以从同一棵树生成**只读**流程图预览（SVG，自动布局），不需要双向编辑，比 C 便宜得多。是否做，看 v0.8 内部使用的反馈。

**不推荐 C 的原因：** C 的第二阶段等于 B 的全部成本，外加两个视图的一致性。如果 A 之后确实有人需要画布，先用只读预览验证需求，再决定。

**对 Blockly 的说明：** 它的积木嵌套和 A 的容器块相似，键盘支持也在推进。但体积约 195 KB gzip，积木外观和主题要大量改造，消息文本有自己的国际化表，和 `t()` 与 `--srx-*` 的约定不一致，收益主要是“拖积木”的观感。不推荐。

### 5.1 线框

```text
+----------------------------------------------------------------------------------------------+
| Thor 网口不通排查  [草稿*]   撤销 重做 | 试运行 | 保存 | 文本(YAML)                           |
+------------------+-----------------------------------------------+---------------------------+
| 步骤  [搜索...]  | 输入: iface(choice) gateway(ipv4,可选)  [+]   | 属性: 设备动作            |
|                  | 限制: 最多 60 步, 总超时 15 分钟  [改]        |---------------------------|
| 询问与加载       |-----------------------------------------------| 名称  [检查链路]          |
|  ask_user        |  1  加载排障手册      load_skill              | 命令                      |
|  load_skill      |  2  读取路由表        probe        只读       |  ip -br link show         |
| 读取             |  3  检查链路          device_action   R0      |  [${inputs.iface} 已校验] |
|  probe           |  4  v 如果 NO-CARRIER  when                   |  [+ 插入变量]             |
|  read_terminal   |      5  请用户检查网线  ask_user              | 预览: ip -br link show    |
|  call_mcp        |      6  [停止] 无法处理 stop                  |   'eth0'                  |
| 执行与 AI        |  7  提取网关          extract                 | 超时  [10] 秒             |
|  device_action   |  8  v 重试至成功      repeat_until 最多 3 次  | 出错时 [继续 v]           |
|  ask_ai          |      9  ping 网关     device_action   R1      | 被拒绝时 [中止 v]         |
| 数据与流程       |  10 AI 分析           ask_ai  -> 端点 X       | [ ] 运行时需要我确认      |
|  extract         |  11 v 如果建议修复     when                   | 备注  [..............]    |
|  set             |      12 ip link set .. up  device_action  R2  | 风险: R0 (本地分类)       |
|  when            |  13 输出结论          report                  |                           |
|  foreach         |  [+ 在此添加步骤]                             | 可用变量:                 |
|  repeat_until    |                                               |  inputs.iface   已校验    |
| 输出             |                                               |  link.output  来自设备 x  |
|  report          |                                               |   (不能用于命令)          |
|  stop            |                                               |                           |
+------------------+-----------------------------------------------+---------------------------+
| 校验: 0 错误 1 警告 [查看] | 最高风险: R2 (1 步需确认) | 问 AI: 1 次 -> 端点 X               |
| 最坏情况 18/60 步, 最长 9 分钟 | 所需权限: 读终端 读本机 执行命令(最高 R2) 问 AI            |
+----------------------------------------------------------------------------------------------+
```

窗口宽度小于约 1100 时，调色板收成顶部的“添加步骤”按钮，属性面板变成覆盖在右侧的抽屉（阈值沿用 §3.10.1 的 1100，是否适用待设计评审）。步骤分组沿用任务书的“调色板按 14 种分组”，组名是草案：询问与加载（`ask_user`、`load_skill`）、读取（`probe`、`read_terminal`、`call_mcp`）、执行与 AI（`device_action`、`ask_ai`）、数据与流程（`extract`、`set`、`when`、`foreach`、`repeat_until`）、输出（`report`、`stop`）。

### 5.2 关键交互

| 操作 | 方式 |
|---|---|
| 添加步骤 | 从调色板拖到列表，或点调色板项（添加到选中步骤之后），或在列表的“+”处点开搜索选择，或键盘 `/` |
| 排序和换层 | 拖步骤行左侧手柄，落在行间的插入线上。拖到容器的“放入此处”区域则进入容器。`Alt+方向键` 做同样的事。超过 4 层嵌套的落点显示禁止并播报原因 |
| 编辑 | 点步骤行，右侧属性面板按类型显示表单。`when` 的条件有“简单条件”（变量、比较、值）和“高级表达式”两种输入，前者生成后者 |
| 插入变量 | 命令或文本字段里点“插入变量”或键入 `${`，选择器只列作用域内变量，tainted 灰显并说明 |
| 被拒绝 | 拖入、粘贴或选择导致违规时：不应用改动，字段下方给出一句原因和可点的修复动作（4.4） |
| 折叠 | 容器行左侧三角，折叠后显示子步骤数和其中最高风险 |
| 校验 | 每次改动后更新底部栏。点诊断条目跳到对应步骤和字段 |
| 试运行 | 点“试运行”打开右侧或下方的时间线（同图 13），顶部有“模拟，不会向设备发送任何内容”的固定提示 |
| 保存 | 保存前弹出摘要：最高风险、所需权限、联网和 AI 目的地、将丢失的注释（若有） |
| 文本模式 | 切到 YAML 文本，改动在切回时由 Rust 解析，失败则留在文本模式并显示错误位置 |

## 6. 范围与任务

### 6.1 MVP 编辑器

包含：

- 纵向列表加嵌套容器，14 种步骤的添加、删除、复制一份、移动（拖拽和键盘）、折叠。
- 14 种步骤的属性表单，工作流输入和限制设置，循环上限和超时必填并显示上限。
- 变量标签与选择器，污点灰显与拒绝，“插入提取步骤”的修复动作。
- 实时校验，底部栏显示错误、最高风险、所需权限、联网和 AI 目的地、最坏步数和耗时。
- 试运行（空端口，不发字节），复用图 13 的时间线。
- 撤销重做，复制粘贴（含系统剪贴板的 YAML 片段），文本模式切换。
- YAML 打开和保存，注释丢失警告和 `.bak`。
- 从内置模板新建，从当前会话已批准的动作生成（确定性）。
- 键盘全操作，读屏播报，i18n，主题。

### 6.2 明确不做

| 不做 | 原因 |
|---|---|
| 自由画布、连线、节点坐标 | 第 5 节 |
| AI 起草 | MVP 之后做（6.3 的 E13）。依赖提示词和模型调优，先交付确定性路径 |
| 插件注入界面、新增步骤类型、自定义字段控件 | RL-29、RL-15 |
| 禁用步骤、断点调试、单步真实执行 | 禁用要改 schema。调试和单步要引擎支持，单步真实执行也削弱“整份流程可预览”的性质 |
| 保注释的 YAML 编辑 | 需要新依赖或新解析器，见 4.2 |
| 版本历史和差异 | 文件在用户目录，可交给 git |
| 多人协作、云端同步 | 与 ADR-0039（零外发）冲突 |
| 定时启动 | 工作流只由用户点“运行”或确认 AI 建议启动 |
| 复合步骤（子流程） | 4.11，v0.9 之后候选 |
| 只读流程图预览 | 可选，MVP 之后看需要 |

### 6.3 任务与规模

规模定义：S 约半天到 1 天，M 约 2 到 3 天，L 约 4 到 7 天。这是按拆分得出的粗估，没有原型支撑，实际可能偏差一倍。编号用 E 开头，立项时并入 `tasks/` 的跨版本编号。

| 编号 | 任务 | 规模 | 依赖 | 说明 |
|---|---|---|---|---|
| E1 | `serux-workflow`：步骤目录导出、`workflow_parse`、`workflow_analyze`、`workflow_serialize`、片段解析，及对应 Tauri 命令 | M | v0.8 的 AST 和静态检查 | 多数检查 v0.8 本来就要写，E1 是把它们暴露成命令和结构化诊断 |
| E2 | `serux-policy`：`classify_template` | S | E1，维护者批准 | 表驱动用例，R2、R3 条目各有正反例 |
| E3 | 前端编辑器模型：不可变树、路径寻址、插入、移动、删除、复制、粘贴、撤销栈，纯函数 | M | E1 的类型 | TDD，表驱动，覆盖嵌套上限 |
| E4 | 步骤列表组件：树形、容器、折叠、选择、键盘导航、`aria-live` | L | E3 | 是 v0.8 只读步骤列表的扩展 |
| E5 | 调色板与添加步骤搜索 | S | E3 | 14 种分 5 组 |
| E6 | 属性面板：14 种表单、输入与限制设置、简单条件构建器 | L | E3 | 表单由步骤目录驱动，减少重复 |
| E7 | 变量选择器、模板字段、污点灰显与拒绝、修复动作 | M | E1、E6 | |
| E8 | 校验与风险汇总栏、诊断跳转、保存前摘要 | M | E1、E2 | |
| E9 | 指针拖拽（dnd-kit 或自写）：插入线、容器落点、禁止状态、播报 | M | E4，依赖批准 | 键盘路径在 E4 已完成，E9 只加指针 |
| E10 | 试运行：引擎空端口实现与验收，编辑器的模拟数据面板与时间线接入 | M | v0.8 引擎与时间线 | 引擎侧要在 v0.8 设计时留好端口，否则返工 |
| E11 | 文件：打开、保存、`.bak`、文本模式、注释警告、新建与模板、从会话生成 | M | E1、E3 | |
| E12 | i18n、主题变量与对比度、快捷键作用域、gate 与 jsdom 测试、实机检查单 | M | 全部 | |
| E13（MVP 之后） | 让 AI 起草：入口、提示词、草稿状态、强制试运行 | M | MVP | 4.9 |
| E14（MVP 之后，可选） | 只读流程图预览（SVG，自动布局） | M | MVP | 需要布局算法，自写或加库，另批 |

MVP 为 E1 到 E12，共 12 项：L 两项（E4、E6），M 八项（E1、E3、E7、E8、E9、E10、E11、E12），S 两项（E2、E5）。按上面的粗估约 5 到 8 周的单人工作量，其中 E1 和 E10 有一半在 v0.8 里完成。

## 7. 需要维护者批准的依赖

CLAUDE.md：新增任何 Rust 或 npm 依赖都要先问。下表数据读自 npm registry 与 bundlephobia（2026-11-22）。

| 依赖 | 版本 | 许可证 | 体积 | 为什么 | 建议 |
|---|---|---|---|---|---|
| `@dnd-kit/core` | 6.3.1（2024-12-05） | MIT | 约 14 KB gzip，传递依赖 `tslib`、`@dnd-kit/utilities`、`@dnd-kit/accessibility` | 指针拖拽、键盘传感器、读屏播报 | 批准，固定精确版本。注意最近一次发布在近两年前 |
| `@dnd-kit/sortable` | 10.0.0（2024-12-04） | MIT | 约 3.7 KB gzip | 列表排序预设 | 同上，与 core 一起批准 |
| 不批准也可以 | | | | 自写指针拖拽（插入线计算、自动滚动、命中检测），约增加 E9 的一倍工作量 | 备选 |
| `@dnd-kit/react` | 0.5.3（2026-10-31） | MIT | 约 33 KB gzip | 新版 | 暂不建议，0.x 版本接口可能变 |
| `@xyflow/react` | 13.0.2（2026-11-17） | MIT | 约 88 KB gzip | 画布 | 不建议（第 5 节） |
| `blockly` | 13.x | Apache-2.0 | 约 195 KB gzip | 积木式编辑 | 不建议 |
| `yaml`（前端 YAML 解析） | 2.9.1（2026-09-11） | ISC | 约 31 KB gzip | 保注释编辑 | 不建议（4.2） |
| Rust：无 | | | | MVP 复用已批准的 `serde-saphyr` | 不需要新增 |

引入前要做的检查：`npm run check:licenses`（现有的前端许可证门禁，`license-checker-rseidelsohn`）通过，传递依赖的许可证都在 ADR-0003 清单内；用本仓库的 Vite 构建实测体积；在 `tauri build` 的 WebView2 里实测拖拽，并确认没有 CSP 违规日志；`Cargo.lock` 不受影响。

## 8. 版本归属

**建议：v0.8 做引擎和“文本加校验”，编辑器 MVP 单独成版，排在 v0.8 之后、v0.9 之前（暂记 v0.8.5）。**

| 版本 | 内容 | 理由 |
|---|---|---|
| v0.8 | 引擎、端口 trait（含空端口，以便试运行）、静态检查结构化诊断、只读步骤列表和运行时间线、一个带实时校验的纯文本 YAML 编辑框（给 FAE 团队写内置工作流用） | 这些是编辑器的前置，且 ROADMAP 已把它们列入 v0.8 |
| v0.8.5（编辑器 MVP） | E1 到 E12 | 编辑器是 DSL 的第一个真实使用者，用它发现“字段不够用或不好用”，再在 v0.9 固定 `schema = 1`。ROADMAP 风险一节写的就是“对外承诺的格式一旦被依赖就难改” |
| v0.9 | 插件包、安装与信任 | 不依赖编辑器，但编辑器产生的 `name`、`label` 多语言和 `note` 等字段要在固定 schema 之前定下来 |
| v0.9 之后 | E13 AI 起草，可选 E14 预览，复合步骤评估 | |

不建议把编辑器塞进 v0.8：v0.8 已经新增一个 crate、一个引擎、欢迎页、详情页、运行视图和审计，再加编辑器会拉长一个本来就不小的版本（ROADMAP 也写了“`serux-workflow` 是新 crate，单独成版本”）。也不建议放到 v0.9 之后：那时 schema 已经固定，编辑器暴露的问题只能靠增量字段补。

这个排期会让 v0.9 往后顺延，和 ROADMAP 2026-11-22 的“MVP 优先级是智能 AI 终端，v0.8、v0.9 不提前并行”不冲突，但需要维护者确认是否新增版本号。

## 9. 风险

| 风险 | 影响 | 缓解 |
|---|---|---|
| 序列化丢注释 | 用户手写的说明被静默抹掉，信任下降 | 4.2：打开即警告、`.bak`、`note` 字段 |
| 编辑器与 Rust 校验漂移 | 编辑器说“通过”，加载器拒绝 | 前端只展示 Rust 的诊断，字段级快速检查由步骤目录生成，加对照测试 |
| `classify_template` 低估风险 | 用户看到“R1”，运行时拼装后是 R2 | 显示“至少”，取代表值的最大值，运行时必须重新判定（本来就这样） |
| 试运行被误认为保证 | 试运行通过不代表真实运行一定成功 | 固定提示“模拟”，不展示“成功”字样，只展示“将发送”和“判定” |
| 空容器、单子项拖拽的边界问题（Power Automate 用户反馈过） | 步骤拖不进去或拖不出来 | 空容器显示“放入此处”区域，同时提供“移入、移出”命令按钮 |
| 长流程可读性 | 60 步以上滚动困难 | 折叠、大纲、跳转诊断，之后可加只读预览 |
| 依赖维护停滞（dnd-kit 旧版近两年无发布） | 将来 React 升级时不兼容 | 编辑器模型和拖拽层分离，指针拖拽可替换为自写 |
| AI 起草引入的注入 | 草稿里夹带危险命令 | 4.9：不受信文本、统一校验、R2 单独确认、强制试运行 |
| 范围膨胀成“通用自动化平台” | 版本拖延 | 6.2 的“不做”清单写进 spec |
| 对外承诺的格式 | 编辑器要求的新字段（`note`、多语言）要先于 schema 固定 | 排期在 v0.9 之前 |

## 10. 来源

以下均为 2026-11-22 读取。“摘要”表示只看到搜索结果摘要，没有打开原文。

| 内容 | 来源 |
|---|---|
| React Flow 无障碍：Tab、Enter、方向键、`aria-live`、`ariaLabelConfig` | https://reactflow.dev/learn/advanced-use/accessibility |
| React Flow 测试需要的 mock | https://reactflow.dev/learn/advanced-use/testing |
| React Flow 去除 attribution 与 Pro 价格 | https://reactflow.dev/learn/troubleshooting/remove-attribution |
| xyflow 仓库：MIT，39.1k 星，维护方式 | https://github.com/xyflow/xyflow |
| dnd-kit 仓库：MIT，包列表，键盘与读屏说明 | https://github.com/clauderic/dnd-kit |
| Blockly 仓库：Apache-2.0，由 Raspberry Pi Foundation 组织托管 | https://github.com/RaspberryPiFoundation/blockly |
| Blockly 键盘导航文档（v13 发布用将来时） | https://docs.blockly.com/guides/configure/web/keyboard-nav |
| Blockly v13 发布公告（摘要） | https://groups.google.com/g/blockly/c/ax59OTlSExg |
| Home Assistant 自动化编辑器 | https://www.home-assistant.io/docs/automation/editor/ |
| n8n 节点概念 | https://docs.n8n.io/workflows/components/nodes/ |
| Node-RED 编辑器概览 | https://nodered.org/docs/user-guide/editor/ |
| Dify 工作流概览 | https://docs.dify.ai/en/use-dify/build/workflow-chatflow |
| Power Automate 设计器（摘要） | https://learn.microsoft.com/en-us/power-automate/flows-designer 、 https://learn.microsoft.com/he-il/power-automate/multi-step-logic-flow 、论坛 https://powerusers.microsoft.com/t5/Building-Flows/Add-a-step-before-Apply-to-Each/td-p/1168047 |
| Apple Shortcuts 嵌套与变量（摘要） | https://support.apple.com/en-my/guide/shortcuts-mac/apdc11deb2c1/mac |
| Zapier 与 Make 比较（摘要，二手评测） | https://agentslaunch.com/make-vs-zapier/ 、 https://dev.to/trackstack/zapier-vs-make-in-2026-the-honest-cost-feature-breakdown-gp3 |
| Langflow、Flowise（摘要） | https://docs.langflow.org/concepts-overview 、 https://apidog.com/blog/what-is-flowise |
| `serde-saphyr` 注释与序列化说明（README 前 100000 字符） | https://github.com/bourumir-wyngs/serde-saphyr |
| Tauri `dragDropEnabled` 与 HTML5 拖放冲突（摘要） | https://github.com/tauri-apps/tauri/issues/13171 、 https://react-dropzone.js.org/guide/tauri/ |
| 包版本、许可证、依赖、发布时间 | https://registry.npmjs.org/（`@xyflow/react`、`@dnd-kit/core`、`@dnd-kit/sortable`、`@dnd-kit/react`、`@dnd-kit/dom`、`rete`、`@atlaskit/pragmatic-drag-and-drop`、`yaml`、`@dagrejs/dagre`、`elkjs` 的 latest；`blockly` 只取到发布时间 2026-11-19，其余字段解析失败） |
| gzip 体积 | https://bundlephobia.com/api/size?package=（`@xyflow/react@13.0.2`、`@dnd-kit/react@0.5.3`、`@dnd-kit/core@6.3.1`、`@dnd-kit/sortable@10.0.0`、`yaml@2.9.1`、`rete@2.0.6`、`blockly@13.0.0`） |
| 仓库内文档 | `CLAUDE.md`、`docs/decisions/0003-dependency-license-policy.md`、`docs/decisions/0045-plugin-and-workflow-extension.md`、`docs/DESIGN.md` §3.10、§4.20、§5，`docs/ROADMAP.md`，`src-tauri/tauri.conf.json`，根 `package.json` |

附带查到但没有采用的包（npm latest，2026-11-22）：`@atlaskit/pragmatic-drag-and-drop` 4.0.0（Apache-2.0，依赖 `raf-schd`、`bind-event-listener`），`@formkit/drag-and-drop` 0.7.0（MIT，0.x），`@dagrejs/dagre` 3.1.3（MIT，画布自动布局备选），`elkjs` 0.12.1（EPL-2.0 OR GPL-3.0-or-later，**不符合 ADR-0003**，除非按 EPL 单独评估，本文不考虑）。`react-aria` 3.53.1（Apache-2.0）体积 15.7 MB 未压缩，只列出，没有评估。

## 11. 未能核实的事项

1. **CSP 兼容性没有实测。** 没有在本仓库的 `tauri build` 加 CSP 下运行 React Flow、dnd-kit 或 Blockly。结论“没有 `eval`”只是没有读到相反证据，不是验证过。加入任何依赖前要在实际构建里看控制台的 CSP 违规。
2. **WebView2 实际表现没有测。** 指针拖拽、焦点、读屏（NVDA、Narrator）都没有在 Windows 上试过。
3. **dnd-kit 旧版与 React 19 的兼容。** peerDependencies 声明 `>=16.8.0`，没有验证 React 19.3.1 下行为正常。官方 tree 示例和 `accessibility.announcements` 的具体 API 没读。
4. **dnd-kit 旧版是否仍被维护。** 只知道最后发布是 2024-12，README 把重点放在新版。没看 issue 和提交时间。
5. **Blockly：** npm 对 `blockly` 与 `@blockly/keyboard-navigation` 的 latest 查询返回非 JSON，版本、依赖未取到。v13 是否默认带键盘和读屏支持只来自搜索摘要，文档页对 v13 用将来时。CSP、国际化细节没有读。
6. **Rete.js：** 只取了核心包数据，没有评估渲染插件、键盘支持和 CSP。
7. **`serde-saphyr` 序列化行为。** README 的前 100000 字符没有说明未包装字段的注释是否保留（按“丢失”处理），也没有说明多行字符串是否输出为块标量。需要在加入依赖后用样例文件实测，再决定 4.2 的表格。
8. **Home Assistant 保存时是否保留 YAML 注释：** 文档页没说，我也没有查到，未写成事实。Dify 的 DSL 导出和往返、n8n 的 JSON 导入导出和快捷键、Node-RED 的导入导出和无障碍，都没读到。
9. **Coze、Azure Logic Apps、GitHub Actions 可视化编辑器、Make 和 Zapier 的官方文档：** 没有读。Zapier 与 Make 的比较来自二手评测，Apple Shortcuts 与 Power Automate 的细节来自搜索摘要和论坛，微软文档的一个页面返回 404。
10. **Power Automate 拖拽限制** 来自 2021 和 2023 年论坛，新设计器可能已修复。
11. **体积数字** 是 bundlephobia 的整包估算，没有用本仓库的 Vite 构建实测。React Flow 的传递依赖（d3-drag、d3-selection 等）只看到前几项。
12. **效能与规模估算**（`workflow_analyze` 150 ms、500 步下撤销栈内存、任务的 S/M/L 工作量）没有原型或基准支撑。
13. **`classify_template` 的可行性。** 没有读 `serux-policy` 的分类器实现，只是从 DESIGN.md §4.8 推断“对象是具体命令”。是否能对模板安全地给出下界，要读代码后确定。
14. **ADR-0045 的 manifest 与多语言。** 没有找到插件内容多语言的规定（用 `grep` 查 i18n、locale、多语言、英文均无命中），第 4.11 节的 `{ zh, en }` 映射只是建议。
15. **原型图 2 和图 13 的具体画面没有逐项核对。** 只确认图 13 的标题是“插件管理与工作流运行”，时间线的内容取自 DESIGN.md §3.10.3 的文字描述。
16. 工作区里 `docs/mockups/serux-design.html` 在本次调研开始时已有未提交修改，与本文无关，没有触碰。
