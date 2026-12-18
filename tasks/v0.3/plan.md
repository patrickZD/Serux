---
id: GEN-PLAN-005
title: Serux v0.3 AI 在 SSH 和串口上执行 plan
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.3/spec.md
product_version: v0.3
---

# Serux v0.3 AI 在 SSH 和串口上执行 plan

> 评审稿。范围以 `spec.md` 为准，任务清单、验收和 verify 见 `todo.md`。命令、目录结构、代码风格、测试策略沿用 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.2.5 的 T111，为 T112 到 T151。

## 1. 概述

v0.3 拆为 40 个任务（T112 到 T151），分 9 个阶段，每个阶段结束设一个检查点。尺寸：S 约半天，M 约一天，L 约两天。合计约 38 到 48 个工作日（单人，含评审返工）。这是 v0.2.5 的四倍左右，原因是原 v0.3、v0.4 合并，又并入了代理、内联对话、对话回退等 spec Q10 到 Q23 的项目（风险 P1）。

| 阶段 | 任务 | 阶段结束时能做什么 |
|---|---|---|
| 0 设计闸门 | T112 到 T114 | DESIGN、ADR、红线、原型都写好并评审通过 |
| 1 第一批界面 | T115 到 T120 | “问 AI”定位缺陷已修；工具条没有搜索入口；能跳过欢迎页；解析到内网时提示代理；设备管理是弹窗；标签有 24 色色盘 |
| 2 权限引擎 | T121 到 T125 | `serux-policy` 能对一条命令分类、按规则和模式判定、签发 `Approved<AiAction>`；规则能存能读 |
| 3 审计与 SSH exec | T126 到 T129 | 一个已批准的动作能先写审计、再经 SSH exec 执行，拿到 stdout、stderr、退出码，sudo 能代填 |
| 4 串口控制台 | T130 到 T136 | fake console 上状态机、哨兵、写入权、接管、登录都可用；SSH 终端通道复用同一套；终端里折叠哨兵 |
| 5 Agent 与审批界面 | T137 到 T144 | AI 在侧栏里能执行命令：审批卡片、步骤行、模式切换、停止、规则管理都可用 |
| 6 联网代理 | T145 | 填了代理后联网搜索和网页读取经代理出去 |
| 7 对话功能 | T146 到 T149 | 对话能回退；选区下方能展开内联对话 |
| 8 收尾 | T150、T151 | 端到端与安全测试，版本号、发布说明、实机检查单 |

排序原则：

- **设计先于代码。** 本版第一次把内置风险分类、默认判定矩阵、默认权限模式写成代码，又改了 RL-24 的适用方式，所以 T112 到 T114 不过评审，不写代码（`CLAUDE.md`：改行为前先改 DESIGN；改 RL 先新增 ADR）。
- **安全底座先于入口。** 权限引擎（阶段 2）和“先审计再发字节”（T126）在任何执行工具（T137）之前完成。工具接上时，判定、审计、`Approved<_>` 已经被测试证明。
- **SSH 先于串口。** SSH exec 有现成的测试服务器，结束信号清楚（退出码）；串口要先做 fake console（T130），风险更高，排在其后。两者共用阶段 2、3 的底座。
- **第一批界面先行。** 阶段 1 的六项和执行功能无关，依赖只有 T112、T113，可以在阶段 2 开工前做完，尽早交给你验收（spec §3.1 Q12、Q13 要求放在第一批）。
- **纵切。** 阶段 3 起每个任务都能端到端验证一条路径：例如 T128 结束时，一条批准的命令从审计到 exec 到会话记录到 `read_action_output` 全通。
- **可以推迟的放在后面。** 代理（阶段 6）和对话功能（阶段 7）不在执行的关键路径上。进度落后时，这两段可以整体移到 v0.3.x，不影响阶段 2 到 5 的交付（P1）。
## 2. 前提

| 项 | 状态 |
|---|---|
| 已有能力 | `ByteLink`、`MemLink`、`SwitchLink`（`serux-transport`）；SSH 连接、主机密钥、认证、PTY shell 通道（`serux-transport/src/ssh/link.rs`），测试 SSH 服务器（`serux-transport/tests/ssh_server.rs`，用 `russh::server`）；会话记录 `conn-<id>.jsonl` 和 `tx` 帧（T109）；审计写入队列（`src-tauri/src/audit_queue.rs`）；`EventType` 里已有 `ActionProposed` 到 `Stop` 等事件类型；Agent 循环、工具结果预算、脱敏、`MockProvider`；步骤行（v0.2.5）；SSH 密码保存（ADR-0050） |
| 空壳 crate | `serux-policy`、`serux-console` 现在只有冒烟测试，本版第一次写实现 |
| 缺的测试设施 | 没有 fake console。T130 在 `serux-console` 里加 `testkit` 模块（只在测试和 `testkit` feature 下编译，写法同 `serux-agent/src/testkit.rs`）：一个按脚本应答的 Linux shell，接在 `MemLink` 上，能回显、换行、打印提示符、按哨兵模板回退出码、模拟启动日志和登录提示 |
| 缺的传输能力 | SSH 只开 PTY shell 通道。exec channel（每个动作一个、不分配 PTY、stdout 和 stderr 分开）在 T127 新写，复用同一条 SSH 连接 |
| 新依赖 | 不新增 crate（spec §5）。`serux-console` 加工作区已钉的 `regex =1.13.1`（现在只有 `serux-store` 用），T130 第一步跑 `cargo deny check licenses` 和 `python -I tools/check-deps.py`，`Cargo.lock` 的 crate 列表不应变化。代理用 `reqwest` 已有的 HTTP 代理支持 |
| 依赖方向变化 | `serux-agent` 加回对 `serux-console` 的依赖（DESIGN §4.2 已写“v0.3 加执行引擎时加回”）。`serux-console` 依赖 `serux-policy`、`serux-transport`、`serux-term`。`check-deps.py` 的规则在 T112 一起改：`serux-agent` 可以依赖 `serux-console`，但仍不能依赖 `serux-transport`，也拿不到用户输入写入接口（RL-01、AC-161） |
| 磁盘格式 | spec §5 列出的都已批准：`rules.toml`；`devices.json` 的 `rules`、`default_mode`、`login_passwords`；`conn-<id>.jsonl` 的子通道字段；`search.toml` 的 `proxy`；`config.toml` 的跳过欢迎页；`tags.json` 的色相编号；对话目录的 Checkpoint 快照。每项的字段名和读取规则在 T112 写进 DESIGN §4.13 后才写代码 |
| CI | 不连真实设备、不调真实模型。串口用 `MemLink` 加 fake console，SSH 用测试服务器，模型用 `MockProvider`。代理用测试里起的本地 HTTP CONNECT 代理（`serux-llm/tests/transport.rs` 已有写法） |

## 3. 设计闸门（T112 到 T114）

| 项 | 位置 | 任务 |
|---|---|---|
| AC-159 到 AC-184 写进 §7；AC-03 到 AC-13、AC-113 改为 spec §4.1 的本版口径，编号不变 | DESIGN §7 | T112 |
| 风险分类的内置表（R0、R1、R2、R3 各条目）、包装命令清单、重定向目标规则；判定矩阵按 §4.8.4 原样 | DESIGN §4.8.2、§4.8.4 | T112 |
| 工具 `run_command`、`send_keys`、`wait_for`、`login`、`read_action_output`、`request_user_action` 的入参、结果、错误类别；`list_connections` 新字段 | DESIGN §4.9.2 | T112 |
| 审计事件的 payload 字段（`action.*`、`mode.changed`、`rule.changed`、`credential.filled`、`takeover`、`stop`、`checkpoint.rollback`），`web.search`、`web.fetch` 的“是否经代理”字段 | DESIGN §4.13 | T112 |
| 磁盘格式的字段名与读取规则（见 §2 磁盘格式一行） | DESIGN §4.13、§4.13.1、§4.10.4 | T112 |
| `serux-agent` 依赖 `serux-console` 的方向和 `check-deps.py` 规则 | DESIGN §4.2、`tools/check-deps.py` | T112 |
| 参数 `<TAKEOVER_HOTKEY>` 按 §4.19 的冲突检查选定 | DESIGN §4.19 | T112 |
| 串口 `login` 密码的保存（spec Q3），新 ADR | `docs/decisions/` 新 ADR | T113 |
| 联网工具经代理、RL-24 的修订（spec D3），新 ADR；RL-24 在 DESIGN §5 和 `CLAUDE.md` 同步 | 新 ADR、DESIGN §5、§4.18.2、`CLAUDE.md` | T113 |
| 标签色相编号（spec Q23），新 ADR 修订 ADR-0041 | 新 ADR | T113 |
| ADR-0030 改为 `accepted`，限定 `conv` 作用域；ADR-0042、ADR-0034 按本版口径更新状态 | ADR-0030、ADR-0034、ADR-0042 | T113 |
| 新错误类别“解析到内网，是否开着代理”（spec D4） | DESIGN §4.9.14 | T112 |
| 图 14 加代理输入框（spec Q9）；图 5 的内联对话改为“盖在选中行下方、最多 10 行、带阴影”（spec Q16）；图 8 补设备管理弹窗（Q22）；新画标签色盘；图 5 的审批卡片和步骤行对照 §3.2、§3.5 补齐 | `docs/mockups/serux-design.html` | T114 |

C0 通过之前，阶段 1 到 8 都不开工。
## 4. 依赖图

箭头表示“依赖”。同一行里用逗号隔开的任务彼此独立，可以按任意顺序做。

```text
T112 设计 ──┬── T113 ADR ──┬── T114 原型
            │              │
            │   C0 ────────┴───────────────────────────────────────────┐
            │                                                          │
            ├── 阶段1: T115 定位缺陷, T116 去搜索, T117 跳过欢迎页,     │
            │          T118 内网提示, T119 设备弹窗, T120 色盘(+T113)   │
            │                                                          │
            └── 阶段2: T121 词法器 -> T122 分类 -> T123 判定 -> T125 Approved
                                          T124 规则存储 ─┘ (T123 用)
                                                   │
                       阶段3: T126 先审计后发字节 (T125)
                              T127 SSH exec 通道 (传输层, 只依赖 T112)
                              T128 exec 接审计与会话记录 (T126, T127)
                              T129 sudo 代填 (T128)
                                                   │
                       阶段4: T130 fake console + linux-posix + 状态机 (T125)
                              T131 shell_dirty 与输入跟踪 (T130)
                              T132 串口哨兵执行 (T126, T131)
                              T133 写入权与接管 (T132)
                              T134 wait_for、login 代填 (T133, T113)
                              T135 SSH 终端通道 (T133, T128)
                              T136 终端里折叠哨兵 (T132)
                                                   │
                       阶段5: T137 run_command 等读执行工具 (T129, T133, T135)
                              T138 send_keys、wait_for、login、request_user_action 工具 (T134, T137)
                              T139 审批卡片 (T137)
                              T140 动作状态与步骤行 (T137)
                              T141 模式切换与“执行”按钮 (T139, T124)
                              T142 停止与动作清单 (T139, T140)
                              T143 规则管理设置页 (T124, T139)
                              T144 系统提示词 (T138)
                                                   │
                       阶段6: T145 联网经代理 (T113, T118)
                       阶段7: T146 Checkpoint 存储, T147 回退界面 (T146, T140)
                              T148 内联对话外壳 (T115), T149 内联对话回合 (T148)
                       阶段8: T150 端到端与安全 (阶段 2 到 7), T151 发布 (T150)
```

关键路径：T112 → T113 → C0 → T121 → T122 → T123 → T125 → T126 → T130 → T131 → T132 → T133 → T137 → T139 → T142 → T150 → T151。阶段 1、6、7 不在关键路径上。

## 5. 技术方案要点

### 5.1 权限引擎（阶段 2）

- **词法器（T121）。** 自写 POSIX 子集：单引号、双引号、反斜杠转义、`;`、`&&`、`||`、`|`、`&`、重定向（`>`、`>>`、`2>`、`&>`、`<`）。遇到命令替换（`$(…)`、反引号）、进程替换（`<(…)`、`>(…)`）、heredoc、`eval`、`exec`、`source`、`.`、`sh -c`、`bash -c`、`xargs` 时整条为 U，不尝试理解（AC-159）。词法器解析失败也是 U，不是 R0。
- **剥离包装（T121）。** `sudo`（含 `-u`、`-E` 等选项）、`env VAR=x …`、`timeout N …`、`nice -n N …` 剥掉后对内层命令分类；`sudo` 让下限为 R1（§4.8.2）。剥离有深度上限，超过为 U。
- **分类（T122）。** 内置表是数据（`const` 数组），表驱动测试逐条覆盖：每个内置 R2、R3 条目至少一个正例一个反例（`CLAUDE.md` 测试策略）。重定向写文件至少 R1，目标在 `/dev/`（`/dev/null` 除外）、`/sys/`、`/proc/sys/`、`/boot/`、`/etc/` 下为 R2。管道和列表取各段最高。配置文件的 `classify` 只能调高（RL-14），在合并时取最大值，不提供调低的代码路径。
- **判定（T123）。** `decide(action, ctx) -> Verdict` 按 §4.8.4 伪代码逐行实现，模式、等级、规则命中、动作来源的组合做成表驱动用例，期望值直接抄 §4.8.4 的表（AC-160）。命中 R2、R3 的 allow 规则在加载时给警告、不生效。
- **不可伪造（T125）。** `Approved<AiAction>` 的字段私有，没有公开构造函数，只由 `decide` 返回 `Allow` 时或 `redeem(nonce)` 时在 crate 内部构造；`compile_fail` 文档测试证明外部构造不了（AC-161）。审批 nonce 是一次性随机值：`serux-policy` 只定义类型和消费规则（用过即作废），随机数由调用方注入，保持纯函数。
### 5.2 审计与执行（阶段 3）

- **先审计再发字节（T126）。** 执行入口只有一个：`serux-console` 的 `execute(Approved<AiAction>, AuditSink)`。它先同步写 `action.approved` 和 `action.started`，两条都确认落盘后才调用传输层；写失败就返回拒绝，连接收到的字节为 0（RL-10、AC-162）。测试用注入失败的 `AuditSink`。
- **SSH exec（T127、T128）。** 在已认证的 SSH 连接上开 exec channel，不请求 PTY。stdout、stderr 分开读，读到 `exit-status` 才算有退出码；channel 关闭但没有 `exit-status` 时结果为 `unknown`（RL-09）。超时关 channel，状态 `timed_out`，结果写明远端进程可能仍在运行。输出帧写进该连接的 `conn-<id>.jsonl`，带可选的动作 id 和流（stdout 或 stderr）字段（spec Q6），旧版本读到时忽略。
- **sudo（T129）。** 改写为 `sudo -S -p '<SRX_SUDO_nonce>' -- <cmd>`，在 stderr 里看到这个带 nonce 的提示时，用 `WriteBytes::Secret` 写入密码。密码错误时 sudo 会再次提示，第二次出现提示就判为 `failed`、`auth_failed`，关闭 channel，不重试（F-CRED-03）。密码来源同 SSH 登录密码（ADR-0050）。

### 5.3 串口控制台（阶段 4）

- **状态机（T130、T131）。** 输入是 `serux-term` 的屏幕和行日志加上 FAE 最近一次按键的时间。判定只看输出特征和配置文件，不看模型输出。回放测试用录制好的 Linux 启动、登录、shell、分页器、vim 输出，期望的状态序列是录制时人工标注的（AC-165）；录制文本先脱敏（`CLAUDE.md` 测试夹具要求）。
- **哨兵（T132）。** 按 §4.7.2 的 9 步实现。单行校验在发送前做，拒绝原因回传 AI（AC-164）。结束哨兵里的退出码用正则取；超时发一次中断，`<INTERRUPT_GRACE_MS>` 内回到提示符为 `timed_out`，否则连接状态置 `unknown`，写入权交还 FAE。
- **写入权（T133）。** 每条连接一个写入权，持有者 `User`、`AiAction(id)`、`System(reason)`。AI 取得写入权要同时满足：持有者为 `User`、状态 `shell_idle`、最近 `<USER_IDLE_MS>` 内无按键。AI 持有时 FAE 的按键不发送，前端收到 `input_rejected`。接管和停止在 `serux-console` 内完成，不经 Agent 循环（RL-05）。
- **SSH 终端通道（T135）。** 同一套状态机、哨兵、写入权，字节链路换成 SSH 的 PTY shell 通道（spec Q1）。默认仍是 exec channel。
- **折叠哨兵（T136）。** 后端在执行窗口里知道这次的 nonce，把回显的模板行和起止哨兵行在发往前端的流里标记出来，前端按标记显示成带“AI”标记的原始命令；会话记录照存原始字节（RL-16）。nonce 对不上的文本不折叠（AC-181）。

### 5.4 Agent 与界面（阶段 5）

- **工具集固定（T137、T138）。** 工具集在对话内固定，和模式无关（spec §3.1）。模式切换只追加一条系统消息，工具列表的字节不变（AC-170）。两种协议的工具快照随之更新（AC-13）。
- **审批卡片（T139）。** 字段按 §3.2。R2 先勾“我已了解此操作的影响”再批准，不响应快捷键；编辑后批准重新分类，升到 R2 时卡片刷新。卡片只携带 nonce，nonce 不进模型上下文（§4.8.5）。
- **停止（T142）。** `ai.stop` 扩到动作：待审批为 `cancelled`，运行中按 §4.7.4 处理，写入权回到 FAE；断开模型网络时同样在 `<STOP_LATENCY_MS>` 内生效（AC-169）。

### 5.5 内联对话（阶段 7）

- 2026-11-25 已验证 xterm.js 6.0.0 的 `registerMarker` 加 `registerDecoration` 可行（spec Q16）：盖在选中行下方，不推开下面的行；滚出屏幕时隐藏、滚回来内容还在；输入框里的按键不进终端。要开 `allowProposedApi`，T148 开工时确认这个选项不影响现有的终端行为（回放测试、选区、搜索）。
- 内联对话只给读取和联网工具（spec Q15）；“转到 AI 对话”后它成为侧栏的当前对话（Q14）。
## 6. 风险

| 编号 | 风险 | 影响 | 应对 |
|---|---|---|---|
| P1 | 范围：40 个任务，约 38 到 48 个工作日 | 发布拖后，评审压力大 | 阶段 6、7 不在关键路径上，进度落后时整体移到 v0.3.x，阶段 2 到 5 照常交付。C5 时按实际进度决定，写进 todo |
| P2 | 风险分类漏判：把会改设备的命令判成 R0 | AI 不经审批改了客户设备 | 未识别的语法一律 U；表驱动用例逐条覆盖内置 R2、R3；诱导文本测试（AC-13）；T122 完成后单独请你评审分类表 |
| P3 | `russh` 的 exec channel 行为和 PTY 通道不同（`exit-status` 和 `eof` 的先后、大输出时的窗口） | 退出码丢失，被当成成功 | 没有 `exit-status` 就是 `unknown`（RL-09）；测试服务器上覆盖退出码 0、1、127、被信号杀掉、10 MB 输出 |
| P4 | 串口回显和哨兵：tty 折行、内核消息插进命令输出、终端回显被设备改写 | 输出界定错、退出码取错 | 起止哨兵只在展开后的输出里出现（§4.7.2 第 4 步）；fake console 覆盖折行和内核行插入；实机检查单 AC-173 在 Thor 上验证 |
| P5 | 状态机误判：把分页器或 vim 当成 `shell_idle` | AI 的命令被打进编辑器 | 只在 `shell_idle` 受理 `run_command`；`unknown` 和 `fullscreen_tui` 下拒绝；回放测试用真实录制 |
| P6 | xterm.js 的 decoration 是 proposed API，以后的版本可能改 | 内联对话失效 | 只在一个组件里用，升级 xterm.js 时有专门的测试；验证结论见 §5.5 |
| P7 | 代理改变了解析后检查的位置（RL-24） | 经代理时 Serux 不再拦截 DNS rebinding | T113 先写 ADR 并评审；空 `proxy` 时行为不变；URL 里直接写内网地址仍被 `WebGate` 拒绝（AC-174） |
| P8 | 磁盘格式改动多（7 项） | 旧版本读新文件出错 | 每项写明旧版本读到时的行为；`search.toml` 会整份回落，发布说明写明（spec §4.3） |
| P9 | `serux-agent` 加回对 `serux-console` 的依赖 | 有可能顺带拿到用户输入写入接口 | `serux-console` 的用户输入接口只对 `serux-app` 可见（单独的类型，`serux-agent` 拿不到构造方式）；`check-deps.py` 加规则；AC-161 的依赖检查 |

## 7. 检查点

| 检查点 | 时机 | 内容 |
|---|---|---|
| C0 | T114 之后 | DESIGN、ADR、原型的改动已提交，你评审通过 |
| C1 | T120 之后 | 第一批界面按原型交给你验收（截图对照图 2、图 8、图 14 和色盘） |
| C2 | T125 之后 | 分类表和判定矩阵单独评审；`GATE` 通过 |
| C3 | T129 之后 | 测试 SSH 服务器上，一条批准的命令端到端：审计、执行、会话记录、`read_action_output`、sudo |
| C4 | T136 之后 | fake console 上串口执行、接管、登录端到端 |
| C5 | T144 之后 | 窗口里用 `MockProvider` 跑通 spec §1 的目标；按进度决定阶段 6、7 留在本版还是移到 v0.3.x |
| C6 | T149 之后 | 代理、回退、内联对话验收 |
| C7 | T151 之后 | 发布前：全部 `GATE`、实机检查单交给你执行 |

## 8. 需要评审的取舍

| 编号 | 问题 | 倾向 |
|---|---|---|
| PD1 | fake console 放哪里 | `serux-console` 的 `testkit` 模块，`serux-app` 的端到端测试也能用；不放 `tools/`，因为它要接 Rust 的 `MemLink` |
| PD2 | nonce 的随机数从哪来 | `serux-app` 用操作系统随机源生成后传入 `serux-policy`，`serux-policy` 保持纯函数、无 I/O（§4.2） |
| PD3 | 风险分类表放在代码还是配置文件 | 内置表编译进二进制（spec §3.2：自定义配置文件在 v0.5）；配置文件的 `classify` 只能调高 |
| PD4 | 进度落后时先砍什么 | 先移阶段 7（内联对话、回退），再移阶段 6（代理）；阶段 1 已在早期完成 |


