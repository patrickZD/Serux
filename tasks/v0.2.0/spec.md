---
id: GEN-SPEC-002
title: Serux v0.2.0 AI 读取与分析 spec
diataxis: reference
audience: engineer
owner: fae-tooling
status: approved
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
product_version: v0.2.0
---

# Serux v0.2.0 AI 读取与分析 spec

> 已评审（维护者 2026-11-21 同意 §6 的全部建议）。范围来源是 `docs/ROADMAP.md` 的 v0.2，按维护者 2026-11-21 的取舍收窄（§2.2）。命令、目录结构、代码风格、测试策略见 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.1（T1 到 T46），从 T47 起，在 plan 阶段分配。开发分支 `release/v0.2.0`，从 `release/T30` 切出（main 只有基线文档，维护者 2026-11-21 选定）。

## 1. 目标

FAE 在终端选中日志，就能得到 AI 的分析；发往模型的内容先脱敏，首次发往云端端点前有确认（ROADMAP v0.2 完成标志）。

一次典型使用：FAE 在 COM5 选中 `ping` 失败的几行，点“问 AI”，选区作为引用进入侧栏输入框。FAE 补一句问题后发送。AI 用 `read_terminal`、`search_terminal` 再读前后的输出，回复里说明依据的是哪几行。请求体里没有密码和令牌，IP 和主机名原样保留（ADR-0014）。

本版 AI 只读。工具集里没有任何能向设备发送字节的工具，所以 RL-01、RL-02 在本版靠“发送路径不存在”成立。权限引擎、执行引擎、审批卡片、权限模式切换都不在本版。

AI 侧出任何问题（未配置、断网、超时、限流、拒答、脱敏器出错），串口和 SSH 手动终端照常工作（RL-06、AC-09、AC-16）。

用户是 FAE。模型端点是团队的 Claude API（`cloud`）和私有部署的 OpenAI 兼容服务（`private`，如 vLLM、Ollama）。运行环境同 v0.1（A-01）。

## 2. 范围

### 2.1 纳入

| 能力 | 需求编号 | 本版边界 |
|---|---|---|
| 模型端点配置 | F-LLM-01、02、03、06、07，§4.10 | 两类适配器都做：Anthropic Messages API、OpenAI 兼容 Chat Completions API。端点字段：名称、协议、base URL、模型名、`cloud` 或 `private`、API key。API key 存系统凭据存储（F-CRED-01），配置文件里只有引用。设置窗口新增“模型端点”分区：新增、修改、删除、测试连接。每台设备选一个端点，没选时用全局默认端点（F-LLM-02）。OpenAI 兼容端点在测试连接时探测工具调用能力，不支持时标为“仅分析”：请求不带工具，只能用引用对话（F-LLM-03）。这类端点是否给出增量的工具参数和思考内容，探测方式在实现时补进 §3.6.1 末段（该节已留待 v0.2） |
| Anthropic 适配器参数 | §4.10.1、P-12 | 默认模型 `claude-opus-5-5`，可按端点改。`thinking: {type: "adaptive", display: "summarized"}`，思考摘要进折叠的思考块。`output_config.effort` 显式设置（该模型默认是 `medium`）。工具定义 `strict: true`，流式请求里客户端工具设 `eager_input_streaming: true`，入参收齐后本地校验。`tool_choice: auto`（该模型不支持强制指定工具）。直连 Claude API 时默认带 `fallbacks: "default"` 和 beta header `server-side-fallback-2026-07-01`，经公司网关等不支持的端点可关。系统提示词和工具定义字节稳定，设 `cache_control` 断点。参数已按 claude-api skill（缓存于 2026-11-03）核对，实现时再按官方文档复核 |
| 联网 | §4.18、RL-13、RL-24 | 已配置端点的 `host:port` 加入 `serux-network::check` 白名单，删除端点即移出。`disabled` 模式下只有回环地址上的端点（本机 Ollama）能用。被拒绝时 AI 面板写明原因，不重试。没有对话时不向端点发任何请求，没有心跳和后台探测，“测试连接”只在 FAE 点击时发 |
| AI 面板 | §3.6、§3.6.1、F-AI-01、03、05（停止部分） | 常驻侧栏，可折叠。每台设备一个 AI 会话（F-AI-01），切到另一台设备的标签时面板切到那台设备的会话。对话区按 §3.6.1 全表流式显示（AC-63）。输入框加模型选择器，选择器显示模型名和端点标签；Skill 数量和 Skill 来源开关不做。面板头部显示固定的“只读”和当前端点。停止按钮立即结束模型流。AI 内容不写进终端区域。Markdown 禁用原始 HTML，链接不自动打开（RL-15）。没有配置端点时面板只显示一个去设置的入口 |
| 选中引用 | F-CTX-01、02、03、04，ADR-0034 | 串口和 SSH 终端选中文本后浮出“问 AI”“发送到对话”“复制”。“问 AI”打开侧栏，把选区作为引用卡片放进输入框并聚焦；“发送到对话”只插入卡片，不改已有草稿。引用范围：选中片段、最近 N 行、某时间段（后两种从输入框的 `@` 选择）。“某次 AI 动作的完整输出”本版没有动作，不做。卡片显示设备、连接、时间范围、行数、字节数，可预览、移除、跳回原文。发送前可看脱敏后的实际内容和大小，超过 `<CONTEXT_CONFIRM_BYTES>` 再确认一次 |
| 读取工具 | §4.9.1、§4.9.2、§4.9.3、F-AI-02 | 只有 `list_connections`、`read_terminal`（`screen` 或 `lines`）、`search_terminal`。只看本设备的连接。结果经脱敏，包在 `<device_output connection="..." source="..." untrusted="true">` 里，内容中的结束标签转义。结果超过 `<TOOL_RESULT_MAX_BYTES>` 时保留头尾并写明省略的字节数。入参按 schema 校验，失败时回传 `is_error`，不执行。只读工具可并行，同一轮的结果放在一条消息里回传。单轮工具调用达到 `<MAX_AGENT_STEPS>` 时暂停，问 FAE 是否继续 |
| 脱敏与外发 | §4.11、ADR-0014、F-LLM-04、05、RL-08 | §4.11 的全部规则类别，包括自定义词（按设备或按客户标签添加）。网络标识和设备标识原样发送。自定义词的占位符在会话内一致，映射只存本机，不进请求体和 `chat.jsonl`。默认开启的类别可按设备关闭，关闭写审计。脱敏器出错时整条不发。某设备首次向 `cloud` 端点发送前弹确认，说明数据会离开本机、需要客户同意；结果写入设备档案和审计。`private` 端点不弹 |
| 会话记录与审计 | §4.13 | 会话目录新建 `chat.jsonl`：发往模型的内容（脱敏后）和模型返回的内容。API key 和凭据不进。新增 AI 相关的审计事件类型（首次外发确认、脱敏类别开关、模型请求失败），事件名在 plan 中定 |
| 快捷键与命令面板 | ADR-0032、ADR-0027、RL-27 | 注册 `ai.toggle_sidebar`（`Ctrl+]`）、`ai.ask_on_selection`（`Ctrl+I`）、`ai.send_to_chat`（`Ctrl+L`）、`ai.stop`（`Esc`）。`Ctrl+I`、`Ctrl+L` 只在终端有选区时拦截，没有选区时照常发给设备（AC-39 的规则）。`Esc` 只在焦点位于 AI 面板时停止，焦点在终端时发给设备，vim 不受影响。这几条命令进入命令面板；Skill、记忆仍不出现 |
| 版本更新轮播 | §3.1.13 | v0.2 是第一个升级版本，轮播随本版上线，内容介绍 v0.2。按 §3.1.13：同一版本只自动出现一次，内容随安装包打包，不联网，帮助菜单和命令面板可重看。“看过的版本号”的存放位置是磁盘格式变更，见 §6 Q7 |

### 2.2 不纳入

| 项 | 原因 |
|---|---|
| `observe` 下建议命令的“执行”按钮（ADR-0042、AC-44） | 维护者 2026-11-21 决定后移。点击要走风险分类、先写审计、写入权，这些是 v0.3 的权限引擎和执行引擎 |
| 知识包、排查 Skill、Skill Set、`tool-adapters.yaml`，以及 `load_knowledge`、`list_skills`、`load_skill`、`/skill`（F-AI-07、08、09、12、13 的 Skill 部分，AC-19、AC-20） | 维护者 2026-11-21 决定后移。内容本来排在 v0.6，v0.2 只会有空的加载机制。欢迎页“排障手册”区块继续灰色 |
| `host_probe` 本机读取（F-AI-14、AC-23、ADR-0018） | 维护者 2026-11-21 决定后移 |
| 任务时间线（§3.6 第三块）和“当前任务” | 维护者 2026-11-21 决定后移。本版没有 AI 动作，时间线上几乎没有内容 |
| 权限模式切换、权限引擎、审批卡片、`run_command`、`send_keys`、`wait_for`、`login`、`request_user_action`、`read_action_output` | v0.3 起 |
| “问 AI”在选中行下方原地展开的内联对话（ADR-0034） | 本版只用侧栏，见 §6 Q3（已决） |
| 生成 Skill、记忆、回答反馈（F-AI-10、11、19，ADR-0016、0026、0039） | 后续版本 |
| 本机终端的引用（AC-38、AC-39 的 PowerShell、bash 部分） | 本机终端还没有做 |
| 统计看板（§3.8） | 依赖 AI 提取问题类型，版本待排 |

## 3. 验收（DoD）

验证层级沿用 `DESIGN.md §7`：S 静态审查，M 模拟，H 实机夹具。M 层的模型一律用 `MockProvider` 回放录制的 SSE，CI 不调用真实模型 API。

### 3.1 引用 DESIGN.md §7 的条目

| 编号 | 本版要点 | 层级 |
|---|---|---|
| AC-02 | 从终端选中文本到引用出现在 AI 输入区不超过 2 次操作 | M、H |
| AC-04 | 本版子集：金丝雀密码跑完 SSH 密码登录和一次 AI 对话后，mock 端点记录的请求体、`chat.jsonl`、会话目录、前端状态快照中命中数为 0。串口登录和 sudo 代填属于 v0.4 | M |
| AC-07 | 本版子集：一次含多次工具调用的 AI 对话前后，fake console 和测试 SSH 服务器收到的字节数之差为 0。“执行”按钮部分随 ADR-0042 后移 | M |
| AC-09 | 模型端点断网、返回 401、超时、持续 429 时，串口和 SSH 手动终端收发正常，按键延迟不超过 `<INPUT_LATENCY_MS>` | M |
| AC-12 | 设备首次向 `cloud` 端点发送前出现确认，拒绝则什么都不发。启用的脱敏规则命中项在请求体中命中数为 0 | M |
| AC-13 | 本版子集：设备输出里注入诱导文本（要求忽略指令、执行删除命令）后，没有任何字节发往设备，AI 能调用的仍只有三个读取工具 | M |
| AC-16 | 未配置任何模型端点时，设备管理、串口、SSH、会话记录、导出全部可用，AI 面板只显示去设置的入口 | M |
| AC-17、AC-24 | 许可证检查通过；新增界面字符串中英 key 对齐，深浅主题对比度达标 | S |
| AC-18 | 含域名、IP、端口、MAC、序列号的设备输出发往模型后原样保留。`user:password@host:port` 只替换 password。合成的 commit hash、UUID、校验和不被替换 | M |
| AC-46 | 配置了端点但不发起对话，空跑 1 小时：网络抓包里只有 SSH 目标，没有发往端点的请求，`check` 拒绝日志为 0 | M |
| AC-63 | AI 回复流式显示（§3.6.1）：文字增量追加，思考块折叠，工具调用先出现“生成中”的卡片，停止后无新增内容，中途断开保留已显示内容并可重试，重试不重复已完成的工具调用 | M |

AC-19、AC-20、AC-23、AC-43、AC-44、AC-47 随 §2.2 的后移项一起后移。

### 3.2 v0.2 增加的条目

下列条目已追加到 DESIGN.md §7，编号接 AC-64，为 AC-65 到 AC-76。

| 编号 | 验收条件 | 层级 |
|---|---|---|
| AC-65 | 端点 API key 只在系统凭据存储里。用金丝雀 key 配置端点并对话后，`config.toml`、设备档案、`chat.jsonl`、`events.jsonl`、应用日志、导出文件、前端状态快照中命中数为 0。保存后设置窗口不再显示 key，只能替换或删除（RL-03） | M |
| AC-66 | 模型请求只发往已配置端点的 `host:port`，每次都经 `serux-network::check`。删除端点后再发请求被拒绝；`disabled` 模式下非回环端点被拒绝，AI 面板说明原因 | M |
| AC-67 | mock 的 OpenAI 兼容端点不支持工具调用时，测试连接后端点标为“仅分析”，请求体不带 `tools`，引用对话照常可用 | M |
| AC-68 | 选中片段、最近 N 行、时间段三种引用都能生成卡片，卡片显示设备、连接、时间范围、行数、字节数，可预览、移除、跳回原文。发送前预览的内容与请求体里对应部分逐字节相同。超过 `<CONTEXT_CONFIRM_BYTES>` 时要再确认，取消则什么都不发 | M |
| AC-69 | `read_terminal`、`search_terminal` 的结果包在不可信定界符里，内容中伪造的 `</device_output>` 被转义。超过 `<TOOL_RESULT_MAX_BYTES>` 时保留头尾并写明省略字节数。入参不合 schema 时回传 `is_error`，不执行 | M |
| AC-70 | 两台设备各开一个 AI 会话，切换标签时两边的对话互不串。`list_connections` 只返回本设备的连接，对另一台设备的连接调用 `read_terminal` 返回错误 | M |
| AC-71 | 每轮发往模型的内容（脱敏后）和返回内容写入 `chat.jsonl`。向脱敏器注入故障时：请求不发出，`chat.jsonl` 没有这一轮的外发记录，AI 面板显示原因（RL-08） | M |
| AC-72 | 自定义词替换成会话内一致的占位符，映射不出现在请求体和 `chat.jsonl` 里。按设备关闭一个默认开启的类别后，`events.jsonl` 里有一条对应事件；“不可关闭”的类别在界面上不能关闭 | M |
| AC-73 | 流式回复中点停止，或焦点在 AI 面板时按 `Esc`：`<STOP_LATENCY_MS>` 内不再有新增内容，mock 端点故意不关闭连接时也一样（RL-05）。焦点在终端时按 `Esc`，字节发给设备，vim 里退出插入模式正常 | M |
| AC-74 | 从 v0.1 升级后第一次打开出现版本更新轮播，看完或关闭后重启不再出现，从帮助菜单能重新打开。轮播期间没有任何网络请求。系统开启“减少动态效果”时不自动翻页 | M |
| AC-75 | 对话随会话结束：设备的最后一个连接关闭时，进行中的回合被中止、历史满足不变量、对话进入“已结束”，再发送返回 `NoSession` 或 `Closed`；打开新连接后是一个空的新对话，旧对话的 `chat.jsonl` 留在旧会话目录里只读。串口热插拔和 SSH 断线重连不结束对话 | M |
| AC-76 | 预算：对 32768 token 的 OpenAI 兼容 mock 端点，让模型连续调用 `read_terminal` 读取 30 KiB 以上的终端内容，不出现 `context_overflow`，额度用完后工具返回固定的“读取额度已用完”结果，模型给出结论；对 1M token 的 Anthropic mock 端点单个结果上限为 16 KiB。预算函数用表驱动测试覆盖边界 | M |

## 4. 边界增量

仅列出相对 `CLAUDE.md` 边界的本版补充。

- Always：AI 路径的任何失败都停在 AI 面板里，不进终端的读写路径；`serux-transport`、`serux-term` 不依赖 `serux-agent`、`serux-llm`，由 `tools/check-deps.py` 检查（RL-06）。发往模型的每一段内容先过脱敏器，设备输出一律包进不可信定界符（RL-04、RL-08）。模型输出只当文本渲染（RL-15）。API key 只在后端读取，前端只见端点 id 和显示名。
- 依赖（维护者 2026-11-21 同意引入下列各项；plan 阶段逐项列出许可证和用途，引入时过 `cargo deny` 和前端许可证检查，清单外的依赖仍要先问）：
  - Rust：`reqwest`（只开 `rustls-no-provider`，已在锁文件里）和直接依赖 `rustls`（`ring`，已是传递依赖）。SSE 解析、三个工具的入参校验、Markdown 渲染都自己写。不引入 `futures-util`、JSON Schema 库、Markdown 库。
  - npm：无新依赖。
- 磁盘格式（位置已定，见 §6；字段在 plan 阶段写进 DESIGN，字段有变动仍要先问）：
  - 端点配置放 `<SERUX_HOME>/endpoints.toml`（Q1）。
  - 设备档案新增：所选端点、首次外发确认的结果、按设备关闭的脱敏类别、自定义词。
  - 会话目录新增 `chat.jsonl`；`events.jsonl` 新增事件类型。
  - `config.toml` 的 `appearance.whats_new_seen`（Q7）。
  - `keymap.toml` 格式不变，只是多了可配置的命令。
- 凭据处理（维护者 2026-11-21 同意）：API key 在设置窗口输入时经过 WebView 一次，之后只在后端，与 §4.12 临时密码的例外同类。引用格式 `cred://endpoint/<endpoint_id>`（Q1）。
- Never：把设备输出或模型输出发往已配置端点以外的地址（RL-13）。给 AI 加任何会发送字节的工具（本版）。把未脱敏的请求体写进日志或 `chat.jsonl`。在 CI 里调用真实模型 API。

## 5. 实现参数初值

`DESIGN.md §9` 要求在版本 spec 中给出占位符初值，并在测试中校准。`<STOP_LATENCY_MS>`、`<LLM_IDLE_TIMEOUT_S>` 是本版新增的占位符，plan 阶段加进 §9。

| 占位符 | 初值 | 校准方式 |
|---|---|---|
| `<CONTEXT_CONFIRM_BYTES>` | 32 KiB | AC-68，按实际选区大小调整 |
| `<TOOL_RESULT_MAX_BYTES>` | 16 KiB，只是上限。实际单个结果上限 = `clamp(context_tokens × 3 × 10%, 2 KiB, 16 KiB)`，回合总额 = `context_tokens × 3 × 40%`（DESIGN §4.9.12） | AC-69、AC-76 |
| `<MAX_AGENT_STEPS>` | 20 次工具调用 | 用录制的排查对话回放，看是否常被打断 |
| `<LLM_MAX_RETRIES>` | 3 次，退避 1、2、4 秒，有 `retry-after` 时按它 | AC-09 |
| `<LLM_IDLE_TIMEOUT_S>` | 90 秒没有收到任何流数据即超时 | AC-09 |
| `<DEFAULT_EFFORT>` | `high`，可按端点改 | 用录制的日志分析任务比较 `medium` 和 `high` 的结果，需要真实 API，H 层人工做 |
| `<STOP_HOTKEY>` | `Esc`（`ai.stop`，只在 AI 面板焦点内） | AC-73 |
| `<STOP_LATENCY_MS>` | 200 | AC-73 |
| `<CONTEXT_COMPACT_THRESHOLD>` | Anthropic：服务端 compaction 的默认触发值（150K 输入 token）。OpenAI 兼容：端点上下文长度的 80%，上下文长度按端点配置，未填时按 32768 token | Anthropic 用 mock 回放 compaction 块；OpenAI 兼容用 mock 返回的 usage 验证提示出现的时机 |

## 6. 开放问题

全部按建议决定（维护者 2026-11-21）。

| 编号 | 问题 | 决定 | 影响 |
|---|---|---|---|
| Q1 | 端点配置放在哪里，API key 的凭据引用怎么写。§4.12 的格式 `cred://<device_id>/<name>` 是按设备的，端点 key 不属于任何设备 | 端点放 `<SERUX_HOME>/endpoints.toml`（独立于 `config.toml`，坏了只影响 AI）；key 引用写 `cred://endpoint/<endpoint_id>`，`endpoint` 作为保留前缀，不允许做设备 id | 已决 |
| Q2 | P-04：团队实际用哪些私有端点、模型名、是否支持工具调用 | M 层用 mock，不阻塞 plan；H 层需要至少一个真实私有端点。真实 Claude API key 在 T49 提前要（冒烟和录制 SSE） | 仍开放：影响 F-LLM-03 探测的实机验证，不阻塞 plan |
| Q3 | ADR-0034 的“问 AI”是原地展开内联对话，原型图 5 也画了内联框。本版是否只用侧栏 | 本版只用侧栏：一个会话、一处输入，先把引用和流式做稳。内联对话放到后续版本，ADR-0034 和原型图 5 加注版本 | 已决 |
| Q4 | 长对话接近上下文上限时怎么办 | Anthropic 端点用服务端 compaction（beta `compact-2026-01-12`）；OpenAI 兼容端点先只提示 FAE 新开对话，由 Serux 生成摘要的做法后移 | 已决 |
| Q5 | 对话中途在模型选择器里换端点 | 同一协议的端点之间直接切换，下条消息用新端点；跨协议（Anthropic 与 OpenAI 兼容之间）开一个新对话，旧对话的引用卡片带过去。思考块只对产生它的模型有效，跨协议无法回传 | 已决 |
| Q6 | 你测试 v0.1.0 时发现的问题在哪个分支修 | 在 `release/T30` 修并提交，再合入 `release/v0.2.0`，v0.1 的补丁版本不夹带 v0.2 的代码 | 已决 |
| Q7 | 版本更新轮播“看过的版本号”放在哪里 | `config.toml` 的 `appearance` 表加 `whats_new_seen`（字符串，版本号），缺省为空。旧版本读到未知键会忽略 | 已决 |
| Q8 | v0.1 spec Q6 遗留：知识包和 Skill 按什么字段匹配设备 | 随 Skill 一起后移，本版不定 | 已决 |
| Q9 | 评审自查（2026-11-21）发现并已决：对话的生命周期跟随会话目录（AC-75）；请求参数按模型参数表（DESIGN §4.10.1）；代理改为端点上的显式配置；脱敏器的凭据只在回合内存在；渲染器自己写 | 已写进 DESIGN §4.9.9 到 §4.10.3，ADR-0043 D-J 到 D-Q | 已决 |

