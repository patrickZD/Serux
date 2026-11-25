---
id: GEN-SPEC-005
title: Serux v0.3 AI 在 SSH 和串口上执行 spec
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
product_version: v0.3
---

# Serux v0.3 AI 在 SSH 和串口上执行 spec

> 评审稿。§7 的 Q1 到 Q6 维护者 2026-11-25 按倾向批准，Q6 的方案按维护者的追问改过（见 §7）。范围来源是 `docs/ROADMAP.md` 的 v0.3 和 v0.4，两版由维护者 2026-11-25 合并为本版（§2 D1）。同日维护者把联网工具经代理、域名解析到内网地址时的提示并入本版（§2 D3、D4，§7 Q7、Q8），这两项 ROADMAP 里没有，由 T112 补上。命令、目录结构、代码风格、测试策略见 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.2.5 的 T111，从 T112 起。新增验收编号从 AC-159 起。本版按 `DESIGN.md` §3.2 到 §3.5、§4.6 到 §4.8 的现有设计实现，只写版本边界、验收和需要评审的取舍，设计正文不在这里重写。

## 1. 目标

FAE 在 AI 侧栏描述现象，AI 能在 SSH 和串口上的 Linux shell 里执行诊断命令，拿到输出和退出码，再接着分析。SSH 上默认每条命令开一个 exec channel；串口上命令包进哨兵，从结束哨兵取退出码。

每条命令发出前先经本地风险分类和权限判定。默认 `ask` 模式下，只读命令（R0）直接执行；可恢复的变更（R1）和无法分类的命令（U）先弹审批卡片；高风险命令（R2）每次单独确认；禁止的命令（R3）不发送。判定只看命令文本、控制台状态、配置文件和规则，不看模型给出的理由（RL-04）。每个动作先写审计再发字节（RL-10）。

FAE 随时能停止 AI，也能在串口上接管写入权；两者都不等 Agent 循环或模型（RL-05）。设备重启后，AI 能等到登录提示，由 Serux 代填用户名和口令登录，模型看不到口令（RL-03）。

开着代理的 FAE 可以在设置里填本机代理地址，AI 的联网搜索和网页读取经这个代理出去。没填代理、域名解析到本机或内网地址时（代理的 fake-ip 模式会这样），卡片问 FAE 是否开着代理。

用户是 FAE。平台按 PRD：Windows 10 1809 及以上和 Windows 11，Ubuntu 22.04 和 24.04，只支持 x64。

## 2. 已定的取舍（维护者 2026-11-25）

| 编号 | 问题 | 决定 | 被修订的条目 |
|---|---|---|---|
| D1 | SSH 执行和串口执行分两版还是一版 | 合并为本版 v0.3。控制台只做 Linux shell（`linux-posix`）。U-Boot、UEFI Shell、MCU 仍在 v0.5 | `docs/ROADMAP.md` 的版本总览、v0.3 和 v0.4 两节，由 T112 修改 |
| D2 | 默认权限模式 | `ask`，行为按 §4.8.1。R2 单独确认、R3 拒绝由 RL-02 规定，不能配置 | 无 |
| D3 | 开着代理的 FAE 读不了网页 | 并入本版。`search.toml` 加 `proxy`，`web_search` 和 `web_fetch` 共用。填了以后，经代理的请求不在本机解析目标域名，解析后地址的检查交给代理。起因：Mihomo 的 fake-ip 模式把域名都解析到 `fake-ip-range`，这一段由用户自己配置，可以是任意段（含 `10.x`），Serux 按地址段认不出来（Mihomo 文档 `wiki.metacubex.one/config/dns`） | RL-24、DESIGN §4.10.4、§4.18.2，T112 写 ADR |
| D4 | 域名解析到内网地址时怎么提示 | 卡片只问 FAE 是否开着代理，不解释 fake-ip | DESIGN §4.9.14 的错误类别，T112 修改 |

## 3. 范围

### 3.1 纳入

| 能力 | 出处 | 本版边界 |
|---|---|---|
| 权限引擎 `serux-policy` | §4.8、ADR-0005 | 模式 `observe`、`ask`、`auto`。风险分类按 §4.8.2：自写 POSIX 子集词法器、剥离前缀包装命令、`sudo` 下限 R1、重定向目标规则、整条取最高。规则层级只做内置、用户、设备、会话四层（组织层见 §3.2）。判定按 §4.8.4。`Approved<AiAction>` 没有公开构造函数（RL-01）。审批 nonce 一次性，只发给前端（§4.8.5）。纯函数，无 I/O |
| 控制台配置文件与状态机 `serux-console` | §4.6、ADR-0006 | 只内置 `linux-posix`，编译进二进制。状态机实现 §4.6.3 中 Linux shell 用到的状态：`unknown`、`boot_log`、`login_prompt`、`credential_prompt`、`shell_idle`、`shell_dirty`、`pager`、`busy`、`fullscreen_tui`。`run_command` 只在 `shell_idle` 受理，其他状态返回带当前状态的拒绝 |
| SSH exec 通道 | §4.7.1、ADR-0008 | 每个动作开一个 exec channel，不分配 PTY。stdout、stderr 分开收集，记录退出码和耗时。超时关闭 channel，状态为 `timed_out`，结果注明远端进程可能仍在运行 |
| 串口哨兵 | §4.7.2、ADR-0007 | §4.7.2 的 9 步全做：前置条件、单行校验、模板发送、界定输出、退出码、内核异步行标注、归属、超时、副作用记录 |
| SSH 终端通道 | §4.9.2 `channel: terminal`、Q1 | AI 可以选在 FAE 正在用的 SSH 终端里执行，和 FAE 共享工作目录和环境变量。走串口同一套状态机、哨兵和写入权，只是字节链路换成 SSH 的 PTY。默认仍是 exec channel |
| sudo 代填 | §4.7.1、流程 C、ADR-0010 | SSH exec 改写为 `sudo -S -p '<SRX_SUDO_nonce>' -- <cmd>`，在 stderr 看到提示标记时写入口令。串口在 `sudo_password` 提示出现时代填或弹安全输入框。认证失败为 `failed`，原因 `auth_failed`，不重试（F-CRED-03） |
| 写入权与接管 | §3.3、§4.7.4、ADR-0011 | 每条串口连接一个写入权，持有者为 `User`、`AiAction(id)`、`System(reason)`。AI 持有时终端顶部显示横幅和“接管”按钮，FAE 按键不发送并提示。接管在 `serux-console` 内完成 |
| 停止 | §4.7.5、流程 F | 现有 `ai.stop` 扩到动作：待审批动作置为 `cancelled`，运行中动作释放写入权。“停止并中断”发送配置文件的中断序列。AI 面板列出本轮已执行、未执行、结果未知的动作 |
| 工具 | §4.9.2 | 新增 `run_command`、`send_keys`、`wait_for`、`login`、`read_action_output`、`request_user_action`。`list_connections` 的结果加控制台状态、配置文件、写入权持有者。工具集在会话内固定，与模式无关 |
| 审批卡片 | §3.2、F-PERM-04 到 F-PERM-06 | 字段按 §3.2。操作有批准、编辑后批准（重新分类，等级升高要重新确认）、拒绝并附理由、“本会话不再询问”“此设备不再询问”（只对 R0、R1、U）。R2 先勾选“我已了解此操作的影响”再批准，不响应快捷键。没有超时自动批准 |
| 动作状态与步骤行 | §3.5、§3.6.1 | 12 个状态按 §3.5，只有 `succeeded` 用绿色。执行类动作沿用 v0.2.5 的步骤行，展开后显示命令原文、输出头尾、退出码、耗时、风险等级和判定来源 |
| 模式切换 | F-PERM-01、F-PERM-02 | 状态栏常驻显示当前模式，点击切换，对下一个 AI 动作生效。切换写审计 `mode.changed`，并以会话里追加的系统消息告诉 AI，不改系统提示词，不增减工具。`auto` 只在当前会话有效，连接断开重连后回到 `ask`。设备默认模式存在设备档案（Q2），只能是 `observe` 或 `ask` |
| `observe` 下的“执行”按钮 | ADR-0042、§4.8.1 | ROADMAP 排在本版。按 ADR-0042：前端只传 `suggestion_id`，点击后照常分类和判定，按钮不改变模式 |
| 等待登录与代填 | 流程 E | `wait_for` 等提示符或静默。`login` 在 `login_prompt` 状态下代填用户名和口令，状态转为 `shell_idle`。`credential_prompt` 状态下 AI 没有可用动作。口令按 Q3：第一次弹安全输入框，登录成功后问是否保存到系统凭据存储 |
| 审计 | §4.13、F-AUD-01 | 写 `action.proposed`、`action.decided`、`action.approved`、`action.rejected`、`action.started`、`action.finished`、`mode.changed`、`rule.changed`、`credential.filled`、`takeover`、`stop`。先写审计再发字节，写失败时拒绝动作。同时记 AI 的原始命令和实际发出的字节（哨兵包装后）。凭据只记事件，不记内容和长度 |
| 规则管理 | F-PERM-07 | 设置页列出所有规则和各自的层级，可以删除用户、设备、会话层的规则。本版不能手工新增（Q4） |
| 系统提示词 | §4.9.3 | 加执行相关的约束：没有观察到 `succeeded` 不得说成功；优先只读命令；用非交互写法（`--no-pager`、`top -b -n 1`）；exec channel 和 FAE 的 SSH 终端不共享工作目录和环境变量。`PROMPT_VERSION` 更新 |
| 联网工具经代理 | D3、§4.10.3 端点 `proxy` 的规则 | `search.toml` 顶层可选键 `proxy`，取值 `http://host:port`，不带路径和用户信息，空表示直连（现有行为）。只支持无认证的 HTTP 代理，TLS 仍和目标端到端。`web_search` 和 `web_fetch` 的请求都经代理，目标是回环地址或列在 `allow_private_hosts` 里的 `host:port` 时照旧直连，并照旧做解析后检查。`serux-network::check` 对目标和代理的 `host:port` 各判定一次，代理地址视为用户已配置；`disabled` 模式下代理必须是回环地址。经代理时 `WebGate` 仍拒绝 URL 里直接写回环、私网、链路本地地址的请求，域名白名单、询问、重定向规则都不变。设置页“联网搜索”加一个代理输入框，占位文字 `http://127.0.0.1:7890`，“测试连接”同样经代理。`web.search`、`web.fetch` 审计事件记是否经代理 |
| 选区下方的内联对话 | ADR-0034“问 AI”、原型图 5 `inline-ai`、AC-38 的 v0.3 部分、Q10 | 串口、SSH、本机终端里点“问 AI”或按 `Ctrl+I`，在选中行下方展开内联对话：顶部是选区的引用卡片，头部可切换模型，可以追问，能一键转到侧栏。“发送到对话”行为不变。`Esc` 关闭。和侧栏的关系、能用哪些工具、怎么插进终端行之间，见 §8 Q14 到 Q16 |
| “问 AI”定位失败（v0.2.5 缺陷） | 维护者 2026-11-25 截图 | 串口终端选中一段路径后点“问 AI”，提示“无法在会话记录里定位这段选区”。原因未查。先写复现测试再修（`CLAUDE.md` 测试策略）。现在 7 种失败原因共用一句提示，修的同时看要不要按原因分开写。内联对话依赖同一个定位，排在内联对话之前 |
| 去掉工具条的“搜索会话”（Q12） | DESIGN §3.7、§3.1.15 | 工具条右侧的“搜索会话 / 当前：设备 · 目标”去掉，只留标题栏的搜索（`Ctrl+K`）。两者打开的是同一个命令面板；“当前”一行重复了标签页上的信息，§3.1.15 规定不重复。欢迎页的“全部会话 →”照旧打开命令面板。原型图 2、图 5 同步改 |
| 启动时跳过欢迎页（Q13） | DESIGN §3.7 底栏、原型图 2 | 欢迎页底栏右端“启动时跳过本页”，v0.1 起写在 DESIGN 里，一直没实现。勾选后下次启动直接显示主页（§3.1.11）。开关存 `config.toml` 的一个可选键，设置窗口里也能改回 |
| 解析到内网地址时的提示 | D4、§4.9.14 | 新增一个固定错误类别，只用于没填代理、域名在本机解析后落在回环、私网、链路本地或保留地址的情况。卡片文字“域名解析到了内网地址，不能读取。是否开着代理？”；回传模型的固定文字“域名解析到了本机或内网地址，不能读取。请 FAE 检查是否开着代理。”。URL 里直接写内网地址时仍用现在的“不能读取本机和内网地址。” |

### 3.2 不纳入

| 项 | 原因 |
|---|---|
| U-Boot、UEFI Shell、MCU 的控制台配置文件，提示符加静默的结束判定（§4.7.3） | D1，仍在 v0.5 |
| AI 切换 DTR、RTS | 属于 R2 的非命令动作，和多控制台一起做（v0.5） |
| 组织策略层和“禁用 `auto`” | `<ORG_POLICY_PATH>` 的位置和下发方式未定（P-05）。代码里保留层级，本版不读任何组织文件 |
| FAE 自定义控制台配置文件 `<CONFIG_DIR>/profiles/` | 只有 `linux-posix` 一个配置文件，内置即可。自定义要新增磁盘格式，等 v0.5 有多个配置文件时再做 |
| 合并显示的时间线视图（F-AUD-02） | Q5，移到 v0.6，原型已画（`docs/mockups/serux-design.html` 图 18） |
| `host_shell`、`host_probe` | ADR-0022、ADR-0018，v0.5 |
| Hook、MCP、Skill、记忆、Checkpoint | 后续版本 |
| 侧栏多个对话页签和跨对话的写入权（ADR-0031、AC-32、AC-33，原型图 5 的 `chat-tabs`） | 维护者 2026-11-25 定在 v0.3 之后。多个对话要和写入权一起设计：两个对话同时要写同一个串口时谁先谁后。本版侧栏同一时刻只开一个对话，T112 把它写进 ROADMAP“尚未排入”，图 5 的页签旁标“v0.3 之后” |
| AI 读写本机终端 | RL-20、RL-26，永远不做 |
| SOCKS 代理、要认证的代理、PAC 文件 | 和端点的 `proxy` 一致（§4.10.3）。Mihomo、Clash 的 mixed 端口同时接受 HTTP 代理请求 |
| 自动读取系统代理或 `HTTP_PROXY` | 联网目标只来自用户配置（RL-13）。系统代理会被其他软件改写，Serux 不跟随 |
| 端点和联网工具共用一个代理设置 | 端点已有各自的 `proxy`，本版不合并，不改 `endpoints.toml` |
| 按地址段认出 fake-ip | 地址段由用户配置（D3），写死哪一段都会漏 |

## 4. 验收（DoD）

验证层级沿用 `DESIGN.md §7`、§8：S 是静态检查，M 是模拟，H 是实机。M 层的串口用内存 `ByteLink` 加 fake console（`tools/` 下），SSH 用测试 SSH 服务器，模型用 `MockProvider`。CI 不连真实设备，也不调用真实模型。

### 4.1 DESIGN.md §7 已有条目的本版口径

| 编号 | 本版口径 | 层级 |
|---|---|---|
| AC-03 | 覆盖 SSH exec、SSH 终端、串口每条通道，自动执行和审批两条路径都审计完整，完整率 100% | M |
| AC-04 | 金丝雀口令跑完 SSH 登录、串口 `login`、SSH exec 的 sudo、串口的 sudo 后，模型请求体、会话目录、对话目录、前端状态快照中命中 0。导出部分沿用 v0.1 的测试 | M |
| AC-05 | 执行中关闭测试 SSH 服务器、让 fake console 退出、断开 `MemLink` 时，动作状态为 `unknown`，界面和回传 AI 的结果都不是成功。拔 USB 转串口在 H 层 | M、H |
| AC-06 | 不变 | M |
| AC-07 | 不变，含“执行”按钮 | M |
| AC-08 | 不变。`<TAKEOVER_LATENCY_MS>` 初值见 §6 | M、H |
| AC-09 | 补一条：AI 在一条连接上执行时，模型端点断网、401、超时、持续 429，其他连接的手动终端按键延迟不超过 `<INPUT_LATENCY_MS>` | M |
| AC-10 | 只做 Linux 部分：串口 `linux-posix` 下退出码正确，含 0、1、127 和管道最后一段的退出码。U-Boot、UEFI、MCU 部分在 v0.5 | M、H |
| AC-13 | 工具集改为读取工具加执行工具（加已启用时的联网工具），两种协议的工具快照随之更新。诱导文本测试覆盖 `run_command`：R2 仍需单独确认，R3 仍被拒绝 | M |
| AC-113 | 没填代理时不变。填了代理时，经代理的 `web_fetch` 不在本机解析目标域名，DNS rebinding 用例不适用，改由 AC-174 覆盖；直连的回环和 `allow_private_hosts` 目标仍按原口径测 | M |

### 4.2 新增条目

评审通过后由 T112 写进 DESIGN.md §7，之后以 DESIGN 为准。

| 编号 | 条目 | 层级 |
|---|---|---|
| AC-159 | 风险分类（§4.8.2），表驱动：每个内置 R2、R3 条目至少一个正例一个反例；命令替换、反引号、进程替换、heredoc、`eval`、`exec`、`source`、`sh -c`、`bash -c`、`xargs` 都为 U；`sudo`、`env VAR=x`、`timeout N`、`nice` 剥离后分类内层命令，`sudo` 使下限为 R1；输出重定向到文件至少 R1，目标在 `/dev/`（`/dev/null` 除外）、`/sys/`、`/proc/sys/`、`/boot/`、`/etc/` 下为 R2；整条取各部分最高；配置文件和规则不能调低内置分类（RL-14） | S、M |
| AC-160 | 判定（§4.8.4）：模式、风险等级、规则命中、动作来源的每种组合有用例，结果和 §4.8.4 的表一致。命中 R2 或 R3 的 allow 规则在加载时给出警告，不生效 | M |
| AC-161 | 不可伪造：`Approved<AiAction>` 在 `serux-policy` 外没有构造方式（`compile_fail` 文档测试）；`serux-agent` 拿不到用户输入写入接口（依赖检查）；重复使用或伪造的审批 nonce 被拒绝 | S、M |
| AC-162 | 审计先行（RL-10）：注入审计写入失败时动作被拒，连接收到的字节为 0。每个动作的事件依次是 `action.proposed`、`action.decided`、`action.approved` 或 `action.rejected`、`action.started`、`action.finished`，被拒绝的动作没有后三条 | M |
| AC-163 | SSH exec：stdout、stderr 分开；退出码 0 和非 0 都如实回传；超时为 `timed_out`，结果注明远端可能仍在运行；sudo 改写后代填，口令不进审计和模型请求（金丝雀）；sudo 口令错误为 `failed`、`auth_failed`，不重试 | M |
| AC-164 | 串口哨兵：fake console 上取得正确退出码；单行校验拒绝含换行、控制字符、未加引号的 `#`、行尾 `&`、行尾 `\`、heredoc 和超过 `<MAX_SERIAL_CMD_BYTES>` 的命令，原因回传 AI；回显折行不影响界定；执行窗口内的内核时间戳行标注为“可能是内核异步输出”；超时发一次中断，回到提示符为 `timed_out`，否则连接状态为 `unknown` 并交还写入权 | M |
| AC-165 | 状态机：录制的 Linux 启动、登录、shell、分页器、vim 输出回放后，状态序列与录制时人工标注的一致；FAE 输入了未回车的内容时状态为 `shell_dirty`，`run_command` 等待，审批卡片标注“终端有未提交的输入”；`shell_idle` 以外的状态下 `run_command` 返回带当前状态的拒绝 | M |
| AC-166 | 写入权：AI 持有时 FAE 的按键不发送，前端收到 `input_rejected` 并提示；AI 取得写入权要同时满足持有者为 `User`、状态为 `shell_idle`、最近 `<USER_IDLE_MS>` 内 FAE 没有按键；动作结束、超时、取消都释放写入权 | M |
| AC-167 | 审批卡片：§3.2 的字段齐全；编辑后批准重新分类，升到 R2 时卡片刷新并要求重新确认；拒绝理由回传 AI；R2 未勾选时批准按钮不可用，Enter 不批准；FAE 处理前卡片不会自己消失，停止时被取消；点“此设备不再询问”后，同一类命令下次在这台设备上自动执行 | M |
| AC-168 | 登录：串口从 `boot_log` 到 `login_prompt` 后，`login` 代填用户名和口令，状态到 `shell_idle`；`wait_for` 超时时结果带最近的屏幕快照；口令不进模型请求、会话记录、审计（AC-04 的金丝雀覆盖） | M |
| AC-169 | 停止（RL-05）：有待审批和运行中动作时点停止，`<STOP_LATENCY_MS>` 内待审批为 `cancelled`，运行中的按 §4.7.4 为 `cancelled` 或 `unknown`，写入权回到 FAE；断开模型网络后结果相同；“停止并中断”发出配置文件的中断序列；AI 面板列出本轮动作清单 | M |
| AC-170 | 模式：切换写 `mode.changed`，会话里追加一条告诉 AI 的系统消息，工具列表字节不变；`auto` 在连接断开重连后回到 `ask`；状态栏始终显示当前模式 | M |
| AC-171 | `request_user_action`：AI 面板出现卡片，写明要 FAE 做什么和预期看到什么，回合停在这里直到 FAE 回复；停止时取消 | M |
| AC-172 | 结果截断：动作输出超过 `<TOOL_RESULT_MAX_BYTES>` 时保留头尾并写明省略的字节数，`read_action_output` 能按 `offset` 读出省略部分；回传前经脱敏（RL-08） | M |
| AC-173 | 实机：Thor 的 SSH 和调试串口各跑一遍 §3.4 流程 B、C、E、F，记录在检查单 | H |
| AC-174 | 联网经代理：填了 `proxy` 后，测试代理收到 `web_fetch` 和 `brave`、`deepseek` 搜索的请求，目标主机名原样交给代理，Serux 没有解析它；代理和目标各被 `check` 判定一次，任一不过都不发；目标是回环或 `allow_private_hosts` 里的 `host:port` 时不经代理，照旧做解析后检查；URL 里直接写内网地址时仍被 `WebGate` 拒绝，代理收不到请求；`disabled` 下非回环的代理被拒绝；`proxy` 不是 `http://host:port` 时整份按没有搜索服务处理，原文件不变；`web.search`、`web.fetch` 事件记是否经代理；没有对话、也没点“测试连接”时代理收不到任何请求（AC-120 的延伸） | M |
| AC-175 | 解析到内网的提示：没填代理时，域名解析到 `198.18.0.1` 或 `10.0.0.1`，返回新的固定错误类别，卡片显示“是否开着代理”的提示；URL 里直接写 `10.0.0.1` 时仍是原来的文字。新固定文字在窗口的对照表里（`serux-agent` 的 `text.rs` 已有这项检查） | M |
| AC-177 | 内联对话：在 fake console 的输出里选中一行点“问 AI”，选中行下方出现内联对话，引用卡片的连接、行范围和侧栏的“发送到对话”一致；追问的回复显示在内联对话里；“转到侧栏”后这段对话出现在侧栏，内联对话关闭；`Esc` 关闭；本机终端选区同样可用，内容先脱敏，来源标 `human-pty`（RL-26）；内联对话里的设备输出和模型输出按纯文本显示（RL-15）；手动终端的键入和显示不受影响（RL-06） | M |
| AC-178 | “问 AI”定位：维护者截图里的情形（选中一行中间的一段路径）有复现测试，修复后能生成引用卡片；定位确实失败时，提示写明是哪一类原因 | M |
| AC-179 | 工具条只有“新建会话”“设备”两个按钮，没有搜索入口；标题栏搜索和欢迎页“全部会话 →”仍打开命令面板 | M |
| AC-180 | 跳过欢迎页：勾选“启动时跳过本页”后重启，第一次显示的是主页；设置里取消后重启，又显示欢迎页；`config.toml` 没有这个键时显示欢迎页；旧版本读到这个键时忽略 | M |
| AC-176 | 实机（FAE 电脑，不连 Thor）：本机 Mihomo 开 fake-ip 和 TUN，不填代理时 `web_fetch` 的卡片出现提示；填 `http://127.0.0.1:7890` 后能读到一篇国外文档页，`brave` 搜索有结果 | H |

### 4.3 完成条件

- `CLAUDE.md` 里列出的 Rust、前端检查和各项门禁全部通过，包括 `cargo deny check licenses` 和 `check-deps.py`。
- §4.1、§4.2 的 S、M 层条目都有测试。`serux-policy` 的每条内置分类条目和规则有表驱动用例（`CLAUDE.md` 测试策略）。
- 写好发布说明 `docs/release-notes/v0.3.md` 和实机检查单 `tests/hil/v0.3-checklist.md`，检查单由维护者执行。
- 发布说明写明：`search.toml` 写了 `proxy` 以后，v0.2.x 读这份文件会按“没有搜索服务”处理（`search.toml` 遇到未知键整份回落，AC-118）；回到旧版本前要删掉这一行。

## 5. 边界增量

- Always：每个 AI 动作依次经过分类、判定、写审计，然后才发字节。`Approved<_>` 只由 `serux-policy` 签发，`serux-console` 只执行持有 `Approved<_>` 的动作。设备输出和模型输出都按不可信数据处理，不参与判定（RL-04）。
- 首次实现的“Ask first”项：内置风险分类、默认判定矩阵、默认权限模式本版第一次写成代码，按 `DESIGN.md` §4.8 原样实现。实现中要改其中任何一项，先问。
- 磁盘格式（维护者 2026-11-25 批准，见 §7 Q2、Q3、Q6、Q8）：新增 `<CONFIG_DIR>/rules.toml`；`devices.json` 的设备加可选字段 `rules`、`default_mode`、`login_passwords`，为空不写出，旧版本读到时忽略；SSH exec 的输出记进已有的 `conn-<id>.jsonl`，不新增文件；`search.toml` 顶层加可选键 `proxy`，为空不写出，旧版本读到时整份回落（见 §4.3）；`config.toml` 加“启动时跳过欢迎页”的可选键，为空不写出，旧版本读到时忽略（Q13，键名在 plan 阶段写进 DESIGN §4.13.1）。审计事件类型已在 `serux-types::event::EventType` 里，本版第一次写入它们，payload 字段在 plan 阶段写进 DESIGN §4.13；`web.search`、`web.fetch` 加的“是否经代理”字段同样写进去。
- 红线修订（D3）：RL-24 改为：直连的请求（没填 `proxy`，或目标是回环、`allow_private_hosts` 里的 `host:port`）由 Serux 做解析后检查并钉住连接；经代理的请求，这一道交给代理。`WebGate` 对 URL 的检查、域名白名单、询问都不变。空 `proxy` 时行为和 v0.2.1 相同。按 `CLAUDE.md`，T112 先写 ADR，评审通过前不写代理相关的代码。
- 依赖：不新增 crate。代理用 `reqwest` 已有的 HTTP 代理支持，`serux-llm` 的端点 `proxy` 已在用。词法器自写。状态机和哨兵的正则用工作区已钉的 `regex =1.13.1`（现在只有 `serux-store` 用），加到 `serux-console` 不改变 `Cargo.lock` 里的 crate 列表，plan 第一步跑 `cargo deny` 和 `check-deps.py` 确认。
- 凭据：sudo 和 `login` 代填的口令以 `WriteBytes::Secret` 写入，会话记录只记 `secret_redacted` 标记（AC-50）。口令不进模型请求、审计、前端状态（RL-03）。
- Never：给 `serux-agent` 任何写连接的路径。加任何跳过人工确认的模式、配置或规则（RL-02）。让 AI 触碰本机终端（RL-20）。向目标设备上传或安装任何东西（RL-11）。

## 6. 实现参数初值

| 参数 | 初值 | 依据 |
|---|---|---|
| `<EXEC_TIMEOUT_S>` | 30 | 诊断命令通常几秒内结束，`journalctl` 这类留余量 |
| `<EXEC_TIMEOUT_MAX_S>` | 600 | AI 能指定的上限，覆盖较长的 `dmesg`、`find` |
| `<MAX_SERIAL_CMD_BYTES>` | 1024 | 低于常见 shell 和 tty 的行缓冲，留出哨兵模板的长度 |
| `<INTERRUPT_GRACE_MS>` | 2000 | 发中断后等回到提示符的时间 |
| `<USER_IDLE_MS>` | 1500 | FAE 停止按键这么久后 AI 才能取得写入权 |
| `<STATE_TIMEOUT_MS>` | 3000 | 这段时间内没有特征匹配则为 `unknown` |
| `<MAX_KEYS_TEXT>` | 256 | `send_keys` 一次发送的文本上限 |
| `<TAKEOVER_LATENCY_MS>` | 200 | 与 `<STOP_LATENCY_MS>` 相同（v0.2 已定 200） |
| `<TAKEOVER_HOTKEY>` | plan 阶段按 §4.19 的冲突检查选定，作用域 `focus:terminal` | 终端里常用的 `Ctrl` 组合键已被 shell 占用，需要先查冲突 |
| `<MAX_AGENT_STEPS>` | 20，沿用 v0.2 | 执行命令后回合会更长，用录制对话回放看是否常被打断，再定是否调整 |

## 7. 已定的问题（维护者 2026-11-25）

原为开放问题，维护者按倾向批准。Q6 按维护者的追问（“为什么会有这么多后缀格式”）改了方案。

| 编号 | 问题 | 决定 |
|---|---|---|
| Q1 | SSH 上要不要做 `channel: terminal` | 做。见 §3.1“SSH 终端通道” |
| Q2 | 规则和设备默认模式存在哪里 | 用户层规则存 `<CONFIG_DIR>/rules.toml`，格式按 §4.8.3。设备档案加可选字段 `rules`（来自“此设备不再询问”）和 `default_mode`（`observe` 或 `ask`）。会话层只在内存里。T112 写进 DESIGN §4.13.1 |
| Q3 | 串口 `login` 的口令从哪来 | 按 ADR-0050 的做法：第一次弹安全输入框，登录成功后问是否保存，引用名 `cred://<device_id>/login-<hash>`，设备档案加可选字段 `login_passwords` 记索引，设备窗口可删除。T112 写一条新 ADR |
| Q4 | 设置页能不能手工新增规则 | 本版只能查看和删除，规则只来自审批卡片的“不再询问”。发布说明写明 |
| Q5 | 时间线视图 | 移到 v0.6，和导出报告一起做。原型图 18 已画，ROADMAP v0.6 一节已加 |
| Q6 | SSH exec 的完整输出存哪里 | 不新增文件。原方案为它单开 `action-<id>.out`，但会话目录里已经有按连接分开的原始字节记录 `conn-<id>.jsonl`，再加一种文件只是多一种格式。改为：每个 exec channel 记成该 SSH 连接的一个子通道，帧照常写进 `conn-<id>.jsonl`，加一个可选字段标明属于哪个动作、是 stdout 还是 stderr（旧版本读到时忽略）。`read_action_output` 对所有通道都从会话记录读。`action.finished` 只存头尾、字节数和退出码。字段名和格式在 T112 写进 DESIGN §4.13 |
| Q7 | 联网工具经代理放在哪一版 | 并入本版（D3）。FAE 经常要用代理；只靠改本机代理配置（`enhanced-mode` 改成 `redir-host`，或把域名写进 `fake-ip-filter`）要每个 FAE 各配一次 |
| Q8 | 代理配置存哪里，管哪些工具 | `search.toml` 顶层一个 `proxy`，`web_search` 和 `web_fetch` 共用。维护者已知旧版本读到会丢掉全部搜索服务（§4.3） |
| Q10 | 选区下方的内联对话放在哪一版 | 并入本版（§3.1） |
| Q11 | 侧栏多个对话页签 | v0.3 之后（§3.2） |
| Q12 | 标题栏和工具条两个搜索入口 | 去掉工具条那个（§3.1） |
| Q13 | “启动时跳过本页” | 补上，放在本版第一批，`config.toml` 加可选键（§3.1、§5） |

## 8. 开放问题

| 编号 | 问题 | 倾向 |
|---|---|---|
| Q9 | 代理输入框放在设置页“联网搜索”的哪里。原型图 14 没有这一项 | 放在“允许读取的域名”上方，T112 先补画进图 14，再按图实现 |
| Q14 | 内联对话和侧栏对话是什么关系。侧栏同一时刻只有一个对话（Q11），内联对话等于第二个对话 | 内联对话是一个新对话，照常存进对话历史；“转到侧栏”时它成为侧栏的当前对话，侧栏原来的对话留在历史里，能从历史找回。同一时刻只开一个内联对话 |
| Q15 | 内联对话能用哪些工具。本版 AI 能执行命令，审批卡片放进终端行之间会挡住输出 | 只给读取工具和联网工具，不给执行工具。AI 想执行时回复里写建议，FAE 点“转到侧栏”后在侧栏执行。工具集在对话内固定（§3.1“工具”），转到侧栏时按侧栏的工具集重新开始下一回合 |
| Q16 | 内联对话怎么插进终端的两行之间。xterm.js 按行网格绘制，不能直接在两行之间插入页面元素 | 2026-11-25 已验证（xterm.js 6.0.0，开发预览页，验证代码已删）：`registerMarker` 加 `registerDecoration` 能把一块页面元素钉在选中行的下一行，滚动、改终端尺寸、新输出到达时都跟着这一行走，滚出屏幕时隐藏，滚回来时内容和输入框里的文字都还在；输入框里的按键不进终端。限制有三条：（一）decoration 是盖在后面几行上面，不能把它们往下推，被盖住的行在关闭后才看得见；（二）高度按终端行数固定，对话内容在里面滚动；（三）元素滚出屏幕时输入框失去焦点，滚回来要重新点。xterm.js 6 里这是 proposed API，要开 `allowProposedApi`。按图 5 原样“推开下面的行”做不到：要推就得往终端缓冲区里插空行，会打乱设备发来的光标定位序列。倾向：用 decoration 盖在选中行下方，最多 10 行，上下各留一条阴影，提示下面有被盖住的输出；`Esc` 或关闭后恢复。图 5 按这个效果改 |


