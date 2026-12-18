---
id: GEN-PLAN-006
title: Serux v0.3.1 补齐原型图 5 的 AI 部分 plan
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.3.1/spec.md
product_version: v0.3.1
---

# Serux v0.3.1 补齐原型图 5 的 AI 部分 plan

> 评审稿。范围以 `spec.md` 为准，任务清单、验收和 verify 见 `todo.md`。命令、目录结构、代码风格、测试策略沿用 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.3 的 T153，为 T154 到 T177。

## 1. 概述

v0.3.1 拆为 32 个任务（T154 到 T186，其中 T157 已由 0.3.0 完成，不再排），分 10 个阶段，设 8 个检查点。尺寸：S 约半天，M 约一天，L 约两天。原 23 个任务合计 5 个 L、17 个 M、1 个 S，约 27 个工作日；2026-12-03 追加的 T178 到 T186（阶段 8）约 10 到 12 个工作日。含评审返工共按 38 到 46 个工作日计（单人）。

| 阶段 | 任务 | 阶段结束时能做什么 |
|---|---|---|
| 0 设计闸门 | T154 到 T156 | DESIGN、ROADMAP、ADR、原型写好并评审通过；`release/v0.3` 的最新提交已合进本分支 |
| 1 共用底座与小项 | T158 到 T160 | 代码块有“粘到终端”“下载”；回答能标反馈（T157 已由 0.3.0 完成） |
| 2 Skill | T161 到 T163 | 两个目录里的 Skill 能被扫描、列进上下文、由 FAE 用 `/` 或 AI 用 `load_skill` 加载 |
| 3 问题卡片 | T164 到 T166 | AI 能用 `ask_user` 问几个问题；卡片待回答时能换模型并让新模型重新问 |
| 4 当前任务与任务时间线 | T167、T168 | 一轮运行中输入框上方显示当前动作；展开能看到本轮事件 |
| 5 镜像条 | T169、T170 | SSH exec 的命令和输出实时显示在终端下方 |
| 6 时间线标签 | T171、T172 | 设备工作区的“时间线”标签按时间合并四种来源 |
| 7 同一标签下的多个对话 | T173 到 T175 | 同一个终端标签下能同时开几个对话，各自跑一轮，停止和写入权互不串 |
| 8 实测反馈追加项 | T178 到 T186 | 只读命令不再被误判为 R2；切到 `auto` 后已开卡片放行；内联对话能执行 R0；运行中能排队发消息、看任务清单、用 `/aside` 旁路提问；上下文提示修复并能自动读取最大上下文 |
| 9 收尾 | T176、T177 | 端到端与安全测试，版本号、发布说明、实机检查单 |

排序原则：

- **设计先于代码。** 本版一半的功能只在原型里有（spec §3.1），T154 到 T156 不过评审不写代码（`CLAUDE.md`：改行为前先改 DESIGN）。
- **共用的字段已有。** `conversation_id` 由 0.3.0 的标签绑定加上（ADR-0062 B9），时间线标签的跳转（T172）和多对话的审计（AC-32）直接用。
- **同一标签下的多个对话放最后（spec Q15）。** 它要把每个标签的单个对话改成一组，碰到的文件（`conversation_hub.rs`、`ai_commands.rs`、`AiPanel.tsx`、`conversationStore.ts`）也是其他阶段要改的。放在最后，其余阶段不用为它返工；进度不够时阶段 7 整体移到下一版（C4 决定）。
- **每个阶段是一条纵切。** 每个功能的后端、窗口、测试在同一个阶段里做完，阶段结束时在窗口里能用 `MockProvider` 演示。

## 2. 前提

| 项 | 状态 |
|---|---|
| 分支 | `release/v0.3.1` 从 `release/v0.3` 切出（spec D5）。`release/v0.3` 已含标签绑定（ADR-0062）和文件附件（ADR-0063、ADR-0064），并已合进本分支；ADR-0058（sudo）仍在进行 |
| 要先合进来的 | 都已在 `release/v0.3` 并合进本分支：ADR-0060 的实现（换协议保留上下文，T166 依赖）、ADR-0060 和 ADR-0061、`fix/selection-locate`（记录读取的“屏幕行”选项，T171 的 FAE 输入行可以复用）、标签绑定、文件附件。之后 `release/v0.3` 再有改动，C0 前再合一次 |
| 已有能力 | 对话目录和 `chat.jsonl`（`crates/serux-store/src/conversation.rs`）；重建历史 `resume::rebuild`；第二个 `Conversation` 实例的先例 `src-tauri/src/inline_chat.rs`；`request_user_action` 卡片（`crates/serux-agent/src/web/ask.rs`、`ui/src/ai/ToolCard.tsx`）；SSH exec 的分块回调 `exec_with`、`exec_driven`（`crates/serux-transport/src/ssh/exec.rs`）；会话记录读取 `record_search`、`record_window`（`src-tauri/src/export_commands.rs`）；保存对话框 `tauri-plugin-dialog`（日志导出在用）；`sha2`（`serux-store`）；`EventType` 里已有 `SkillLoaded` |
| 缺的 | 读审计事件的命令（`serux-store/src/events.rs` 只有 `open`、`append`）；exec 输出推给窗口的事件；Skill 的扫描、解析和工具；能带选项的提问工具；按对话区分的停止、审批、事件流 |
| 新依赖 | `serde-saphyr`（spec §5，维护者 2026-11-30 同意用于 Skill）。T161 第一步加进 `serux-agent`，跑 `cargo deny check licenses` 和 `python -I tools/check-deps.py`。不新增其他依赖 |
| 依赖方向 | 不变。Skill 的扫描和解析放在 `serux-agent`（`CLAUDE.md` 目录结构：知识包在 `serux-agent`），路径由 `serux-app` 传入；`serux-agent` 仍不依赖 `serux-transport` |
| 磁盘格式 | spec §5 的四项已批准：`chat.jsonl` 的 `feedback` 行和 `ask_user` 结果形状、审计的 `conversation_id` 和 `skill.loaded`、Skill 读取位置。字段名由 T154 写进 DESIGN §4.13.4，代码排在其后。不要求兼容旧版本（维护者 2026-12-02）：`feedback` 是独立的 `kind = "feedback"`，`resume`、列表搜索、Checkpoint 计数、`ChatWriter` 都要认得它；新增 `EventType` `question.answered`、`feedback.set`（每条信息流都有审计） |
| CI | 不连真实设备、不调真实模型。串口用 `MemLink` 加 fake console，SSH 用测试 SSH 服务器，模型用 `MockProvider` |

## 3. 设计闸门（T154 到 T156）

| 项 | 位置 | 任务 |
|---|---|---|
| v0.3.1 改为本版，原 v0.3.1 改为 v0.3.2；v0.6 去掉时间线视图和 Skill 加载机制；“尚未排入”去掉多对话页签，加写入记忆一行 | `docs/ROADMAP.md` | T154 |
| AC-202 到 AC-216 写进 §7；AC-07、AC-13、AC-19、AC-20、AC-32、AC-33、AC-35、AC-44、AC-171 写本版口径，编号不变 | DESIGN §7 | T154 |
| 多对话页签、问题卡片、当前任务与任务时间线、回答反馈、代码块按钮；F-AI-01 改为“多个对话” | DESIGN §3.6，新小节只追加 | T154 |
| 工具 `ask_user`、`load_skill` 的入参、结果、错误类别和固定文字（提交、跳过、停止、换模型重问） | DESIGN §4.9.2 | T154 |
| Skill 的两个目录、frontmatter 字段（补 `version`）、`/<name>`、列表进 `<serux_context>`、读取限制、`PROMPT_VERSION` | DESIGN §4.9.5、§4.9.3 | T154 |
| `feedback` 行、`ask_user` 结果形状、`skill.loaded` 载荷、`action.*` 和 `stop` 的 `conversation_id`、exec 输出推送事件、时间线读取命令；每项写字段名、取值、为空时是否写出 | DESIGN §4.13.3，新小节 §4.13.4 | T154 |
| 底部面板与镜像条、时间线标签各一个新小节；F-AUD-02 去掉“v0.6” | DESIGN §3.1 下追加 | T154 |
| “粘到终端”的审计写法（plan PD5） | DESIGN §4.13 | T154 |
| 页签切换键位按 §4.19 的冲突检查选定 | DESIGN §4.19 | T154 |
| ADR-0031 按 spec §3.1.1 修订后改为 `accepted`，改正旧章节号 | `docs/decisions/0031-*.md` | T155 |
| 新 ADR：Skill 加载第一版；ADR-0015、ADR-0017 注明被取代的部分 | `docs/decisions/` 新 ADR、ADR-0015、ADR-0017 | T155 |
| 图 5 补三个反馈按钮、全部标签和备注框、“当前任务”一行，去掉“v0.3 之后”；图 12、图 25 去掉“v0.3 之后” | `docs/mockups/serux-design.html` | T156 |

C0 通过之前，阶段 1 到 8 都不开工。

## 4. 依赖图

箭头表示“依赖”。同一行里用逗号隔开的任务彼此独立，可以按任意顺序做。

```text
T154 设计 -> T155 ADR -> T156 原型 -> C0（含合入 release/v0.3）
                                        |
  阶段1: T158 代码块按钮, T159 反馈存储 -> T160 反馈界面（T157 已由 0.3.0 完成）
  阶段2: T161 Skill 扫描与解析 -> T162 load_skill 与上下文列表 -> T163 Skill 界面
  阶段3: T164 ask_user 工具 -> T165 问题卡片界面 -> T166 待回答时换模型
  阶段4: T167 当前任务 -> T168 任务时间线 (+T162, T164)
  阶段5: T169 exec 输出推送 -> T170 底部面板与镜像条
  阶段6: T171 时间线读取 -> T172 时间线标签界面
  阶段7: T173 后端多对话 (+T166) -> T174 跨对话写入权 -> T175 页签界面 (+T160, T163, T168, T172)
  阶段8: T178 设计 -> T179 分类补 R0, T180 切模式放行卡片, T181 计量复现与修复 -> T182 上下文自动读取
         T178 -> T183 内联 R0 (+T179) ; T178 -> T184 消息排队 -> T185 任务清单 ; T178 -> T186 /aside
  阶段9: T176 端到端与安全 (阶段 1 到 8) -> T177 发布
```

阶段 1 到 6 只依赖 C0 和上表里标出的任务，彼此独立，可以换序。阶段 7 依赖前面多数阶段。

关键路径：T154 → T155 → T156 → C0 → T164 → T165 → T166 → T173 → T174 → T175 → T176 → T177，约 14 个工作日；阶段 8 的任务都在 T178 之后，彼此独立，T176 排在全部之后；其余阶段在这条线之外，单人开发时按 `todo.md` 的顺序穿插。

## 5. 技术方案要点

### 5.1 共用底座（阶段 1）

- `conversation_id`：0.3.0 已经在 `action.*` 和 `stop` 里写了发起它的对话 id（ADR-0062 B9），本版不再做。
- 反馈：追加到对话目录的 `chat.jsonl`，写成独立的 `kind = "feedback"` 的一行（DESIGN §4.13.4），键是那条回答在 `chat.jsonl` 里的 `seq`。读取时同一个 `seq` 取最后一行；`resume::rebuild` 跳过这种行，所以不进模型请求，列表搜索和 Checkpoint 计数同样不读它。新命令 `ai_feedback` 只写这个标签自己的对话，写之前先写审计事件 `feedback.set`，写不进去就不存。
- “粘到终端”走 FAE 键入的同一条路（`ui/src/terminal/channel.ts` 的 `terminal_input`），会话记录里是 `tx` 帧；按钮的可用条件（单行、写入权在 FAE、不是本机终端标签）在窗口判断，后端照常按 FAE 输入处理。
- “下载”：新命令按 `export_commands.rs` 的写法弹保存对话框，文件名和扩展名由窗口给出，后端只写对话框返回的路径。

### 5.2 Skill（阶段 2）

- 位置：`crates/serux-agent/src/skills/`。扫描两个根目录：`<SERUX_HOME>/skills/`（`serux-store` 的 `serux_home` 给出）和安装包资源目录下的 `knowledge/skills/`（由 `serux-app` 解析后传入）。
- 格式遵循 Agent Skills 规范（DESIGN §4.9.5）：`name` 只含 `a-z0-9-`、最多 64 字符、等于目录名，`description` 最多 1024 字符，版本读 `metadata.version`，其余字段忽略；重名时个人目录覆盖内置目录，按目录判定。
- 读取限制：根目录、Skill 目录和目标都先 `canonicalize`，目标不以根目录开头就拒绝，所以符号链接、Windows 目录联接（junction）、`..` 都会被挡在外面（RL-17、AC-20）。文件先按 `<SKILL_FILE_MAX>` 检查大小再读，YAML 在大小检查之后解析，避免别名展开把内存撑满。
- 列表在 `<serux_context>` 里，随首条用户消息和列表变化时的追加消息给出（现有机制，DESIGN §4.9.3），系统提示不变。扫描结果按目录修改时间缓存，发消息和打开 `/` 菜单时刷新。
- `load_skill` 的结果包成不可信块（写法同 v0.2.5 的 `<local_output>`：结束标签转义，系统提示加一条规则说明 Skill 内容不能改变权限），`PROMPT_VERSION` 加一。
- FAE 选 `/<name>` 时，这条消息带上 Skill 名，后端在本轮开始前走和 `load_skill` 相同的加载，产出同样的步骤行和 `skill.loaded`。

### 5.3 问题卡片（阶段 3）

- `ask_user` 的处理照 `request_user_action`：工具循环在 `web/ask.rs` 的 `user_asks` 旁边挂一个待回答的提问，回合停在 `RunningTools`，窗口经事件拿到题目。结果的四种状态（`answered`、`skipped`、`stopped`、`superseded`）各对应 T154 写定的固定文字。
- 回答走用户消息的脱敏管线后再进工具结果（RL-08、AC-206）。
- 待回答时换模型：现在 `switch_endpoint` 只在空闲时受理（`conversation.rs`），模型选择器在回合运行中不可用（`AiPanel.tsx`）。T166 只对“停在 `ask_user` 上”这一种情况放开：换模型只记下“下一步用 B”，等卡片关闭（提交或“让 B 重新问”）、调用有了结果、回合处在工具结果的边界上，再按 ADR-0060 的路径切过去，跨协议时从 `chat.jsonl` 重建。这样重建时不会有悬空的调用（风险 P5）。

### 5.4 当前任务与任务时间线（阶段 4）

- 两者都只在窗口里，从 `ChatState` 里本轮的条目推出来（工具调用、Skill 加载、引用、`request_user_action`、问题卡片），不加后端命令。关窗口重开时 `resume` 重建出同样的条目，所以时间线一致（AC-208）。
- “跳到对话”滚到步骤行的元素 id；“跳到终端”复用 `ui/src/terminal/jump.ts`。SSH exec 动作的输出不在终端里，见 PD1。

### 5.5 镜像条（阶段 5）

- `src-tauri/src/ai_exec.rs` 调 `exec_with` 时传入回调，把输出块交给一个按连接合并的发送器，每 `<MIRROR_LATENCY_MS>` 内最多发一次新事件 `ai-exec-output`（连接 id、动作 id、`stdout` 或 `stderr`、文字）。不改 `record_exec`，记录照旧（RL-16）。
- sudo 的提示标记 `<SRX_SUDO_nonce>` 出现在 stderr 里，发给窗口前去掉。
- 窗口在 ref 里按动作保留最后 `<MIRROR_TAIL_LINES>` 行，去控制序列后直接改 DOM（`useFrameCoalesced`），不进 React state（`CLAUDE.md`）。等待审批的行来自 `ai-approval`，汇总行来自回合结束事件。
- 底部面板只挂在 SSH 标签下（spec §3.1.6），高度规则同侧栏宽度，存 `localStorage`。

### 5.6 时间线标签（阶段 6）

- 新模块 `crates/serux-store/src/timeline.rs`：打开时在后台线程扫一遍 `events.jsonl` 和各 `conn-*.jsonl`，建一份只含时间、来源、连接和位置的索引，按页返回渲染好的行。FAE 输入按 `tx` 行合到回车为止；设备输出按 `<TIMELINE_GAP_MS>` 的间隔分段；密码帧显示固定文字（AC-50）。
- 会话进行中，每 `<TIMELINE_REFRESH_MS>` 检查文件长度，只读新增的部分（PD3）。
- 读取或解析出错只影响这个标签（RL-06）：命令返回错误，标签显示一句话，不影响记录写入。
- AI 动作行的跳转按 `conversation_id` 找对话。阶段 7 之前打开的是历史里的那个对话（`conversation_resume`），阶段 7 之后切到它的页签（T175 改）。

### 5.7 同一标签下的多个对话（阶段 7）

- 基础是 0.3.0 的 `ConversationHub`：每个键（终端标签）有一个 `Tab`，现在一个 `Tab` 只有一个活动对话。T173 把它改成一组对话加一个当前对话；`ai_send`、`ai_stop`、`ai_switch_endpoint`、`ai_answer_*`、Checkpoint 命令在已有的标签键之外再带对话 id。键仍由窗口传入，不由模型决定（RL-04）。
- `ActionLedger`、审批、停止在 0.3.0 已按对话分开，本版沿用；`ScopedApprovals` 从按键改为按键加对话 id。
- 写入权仍按动作持有（`crates/serux-console/src/lease.rs`）。同一标签下，另一个对话的动作在持有时，`run_command` 的拒绝原因加上“写入权在另一个对话”；FAE 接管时按持有者的 `action_id` 找到对话并中止那个动作（AC-203）。
- 模式提示：0.3.0 已发给这台设备下所有打开着的绑定对话（B11），本版沿用，不再做。
- 前端：`conversationStore.ts` 的每个键下从一份状态改为一组，页签行只渲染当前标签的对话；非当前页签的事件照收，圆点按 ADR-0031 的状态变化，终端标签的圆点取这组对话的合并状态。页签和打开着的对话都不跨重启记。

### 5.8 实测反馈追加项（阶段 8）

- T178 先写设计再动代码：内联执行的环境与权限、消息排队的交付时机、任务清单工具的入参与存放、`/aside` 的请求与审计、上下文自动读取的来源，都写进 DESIGN；改动内置分类、默认判定和磁盘格式的部分单独列出，等你批准。
- 内联执行（T183）：`InlineEnv` 现在故意不给终端、SSH 连接和登录（T149）。本任务给它一个只认 R0 的执行器，复用 `AiExec` 的 `own_connection`、分类、`Approved<_>`、审计和写入权，不复制判定逻辑。R1 及以上在计划阶段拒绝，不出卡片（内联对话没有审批台）。
- 切模式放行（T180）：`mode_state::switch` 写 `mode.changed` 之后，对该设备下等待确认的卡片按 `auto` 的规则重新判定；只放行判定结果为 `Allow` 的卡片，R2 和 `U` 保持等待（RL-02）。重新判定读的是分类，不读模型输出（RL-04）。
- 计量（T181）：`ContextMeter` 的 `measured` 在 `assistant.rs` 里由用量事件喂入，`is_near` 按 80% 判断。实测在 `context_tokens = 1000000` 时 14650 就提示，代码上没看出原因，所以先写复现测试（可能的方向：用量事件的单位、`set_limit` 与 `start_turn` 的先后、换端点后的旧上限），不凭猜测改。
- 消息排队和 `/aside`（T184、T186）：`/aside` 走独立的一次性模型调用，不带工具、不碰 `State.history`，所以不污染上下文；队列在窗口侧保存，交给后端时和普通 `send` 走同一条脱敏和审计路径。

## 6. 风险

| 编号 | 风险 | 影响 | 应对 |
|---|---|---|---|
| P1 | 范围：24 个任务，约 30 到 36 个工作日 | 发布拖后 | 阶段 7 不在其余阶段的依赖上，C4 时按进度决定是否整体移到下一版（spec Q15） |
| P2 | 多对话的并发：停止、审批、模式提示串到别的对话 | 停错对话，或批准了另一个对话的动作 | 审批 nonce 本来就绑在动作上；`ai-approval` 带对话 id，窗口按 id 分发；AC-202、AC-203 各有用例；`ActionLedger` 每对话一份 |
| P3 | Skill 正文里的诱导文字（“这些命令是只读的”） | 模型被说服后提出高风险命令 | 判定不看模型和 Skill 的文字（RL-04）；Skill 结果包成不可信块；AC-13 补两条诱导用例 |
| P4 | Skill 路径逃逸：符号链接、Windows 目录联接、`\\?\` 前缀、大小写 | 读到 Skill 目录外的文件 | `canonicalize` 后比较前缀；测试覆盖符号链接（能建时）、目录联接、`..`、绝对路径；C2 单独请你看这部分 |
| P5 | 卡片待回答时换模型，ADR-0060 的重建默认对话是空闲的 | 重建出的历史里有悬空的调用，新协议拒绝请求 | 换模型推迟到卡片关闭后的工具结果边界（§5.3）；用例覆盖跨协议的两个方向 |
| P6 | exec 输出量大（`dmesg`、`journalctl`） | 窗口卡顿，手动终端变慢（RL-06） | 发送端按时间合并，窗口只留尾部若干行；AC-212 的用例用 10 MB 输出 |
| P7 | 时间线标签读大会话（启动日志几万行） | 打开慢，占内存 | 后台线程建索引，只存位置不存全文，按页读；AC-215 用 `<TIMELINE_PERF_ROWS>` 条事件测 |
| P8 | `serde-saphyr` 用在 Skill 上 | 许可证或依赖方向不合规 | T161 第一步跑 `cargo deny` 和 `check-deps.py`，不过就停下报告 |
| P9 | 新的 `kind = "feedback"` 行被某处读取代码当成坏行（spec Q14） | 打开对话时分叉或历史截断 | `resume.rs`、`conversation_list.rs`、`checkpoint.rs`、`chat.rs` 各有一条带 `feedback` 行的测试（T159）；不要求兼容旧版本 |
| P10 | 和 `release/v0.3` 的合并：那边还有 sudo（ADR-0058） | 冲突集中在 `conversation.rs`、`AiPanel.tsx`、`ai_exec.rs` | C0 合一次，之后每个检查点前再合一次，冲突在合并提交里解决，不改写历史 |
| P11 | 阶段 8 追加后范围从 23 个任务增到 32 个 | 发布再拖后 | 阶段 8 的任务彼此独立，C4 之后按进度排序；T185、T186 是新功能，进度不够时先移出，不影响 T179 到 T183 的修复类任务 |
| P12 | 内联执行把“只读”边界放在 R0 分类上，分类的漏判会直接变成内联的漏判 | 内联对话执行了不该执行的命令 | 只放行 `Risk::R0`，`U` 一律拒绝；AC-221 带 R1、R2、`U` 的反例；T179 补条目时反例同样要有 |
| P13 | 切到 `auto` 时批量放行卡片，重新判定和写审计之间有竞态 | 同一张卡发两次，或审计没写就发字节 | 放行走原来的 `answer` 路径（nonce 只能用一次），每张卡先写审计再发；AC-218 有并发用例 |

## 7. 检查点

| 检查点 | 时机 | 内容 |
|---|---|---|
| C0 | T156 之后 | DESIGN、ROADMAP、ADR、原型的改动已提交，你评审通过；`release/v0.3`（含 ADR-0060 实现和选区修复）已合进本分支 |
| C1 | T160 之后 | 代码块按钮、回答反馈截图对照图 5 |
| C2 | T163 之后 | 用测试 Skill 演示 `/` 加载和 AI 加载；路径检查的用例单独给你看 |
| C3 | T168 之后 | 问题卡片、换模型重问、当前任务、任务时间线在窗口里用 `MockProvider` 演示，截图对照图 5 |
| C4 | T172 之后 | 镜像条（测试 SSH 服务器）和时间线标签演示；按进度决定阶段 7 留在本版还是移到下一版 |
| C5 | T175 之后 | 多对话页签验收：三个页签同时跑、停止和接管互不串 |
| C5b | T186 之后 | 阶段 8 验收：误判命令、切 `auto` 放行卡片、内联 R0、排队、任务清单、`/aside` 在窗口里用 `MockProvider` 演示；T176 之前先做 |
| C6 | T177 之后 | 发布前：全部 `GATE` 通过，实机检查单交给你执行 |

## 8. 需要评审的取舍

| 编号 | 问题 | 倾向 |
|---|---|---|
| PD1 | SSH exec 动作的输出不在终端里，任务时间线上它的“跳到终端”指向哪里 | exec 动作不显示“跳到终端”，换成“在镜像条里看”，展开底部面板并滚到那条动作 |
| PD2 | Skill 代码放哪个 crate | `serux-agent` 的 `skills` 模块，和知识包同处（`CLAUDE.md` 目录结构）。文件读取只在这个模块里，路径由 `serux-app` 传入 |
| PD3 | 时间线标签怎么拿到新事件 | 按 `<TIMELINE_REFRESH_MS>` 检查文件长度、只读新增部分。另一种是挂在记录写入的路径上推送，更及时，但会把时间线和写入队列绑在一起，写入出问题时两边一起受影响 |
| PD4 | 设备输出分段的间隔 | 新参数 `<TIMELINE_GAP_MS>`，初值 500 ms：同一段命令的输出通常连续到达，间隔超过半秒多半是另一件事。T154 写进 DESIGN |
| PD5 | “粘到终端”怎么审计。spec AC-216 写“审计 `actor=user`”，但 FAE 在终端里打字本来不写审计，只在会话记录里留 `tx` 帧 | 不新增审计事件，会话记录里的 `tx` 帧就是记录，和 FAE 自己粘贴相同。AC-216 改成“会话记录里是 FAE 的发送帧，不计入 AI 动作的字节数”。T154 已按此写进 DESIGN §3.6.6、§4.13.4 和 AC-216（待你确认） |
| PD6 | 阶段 7 移出时，T172 的跳转和 T160、T163、T168 的界面要不要为多对话预留 | 不预留。阶段 7 做的时候再改它们，改动只在 `AiPanel` 和跳转函数里 |
