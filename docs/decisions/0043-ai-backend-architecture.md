---
id: ARC-ADR-043
title: ADR-0043 AI 后端架构：操作与事件协议、只读工具的类型保证、受类型约束的出口
diataxis: explanation
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
adr_status: proposed
supersedes: null
superseded_by: null
---

# ADR-0043 AI 后端架构：操作与事件协议、只读工具的类型保证、受类型约束的出口

## 状态

`proposed`，2026-11-21。v0.2 的 AI 后端（`serux-llm`、`serux-agent` 和应用层的接线）按本 ADR 实现。DESIGN.md 的对应正文是 §4.9.9 到 §4.9.12 和 §4.10.3。

## 上下文

v0.2 要把一个会联网、会流式输出、以后要执行命令的 AI 层加进一个已经有终端、会话记录和凭据存储的应用。后端要一次做对，因为 v0.3 的权限引擎和执行引擎会建在它上面：对话循环的形状、历史的写法、工具的接口，如果 v0.2 定得不对，v0.3 要改的是地基。

设计前读了三个同类项目，取它们已经被用户验证过的做法，不取和 Serux 的约束冲突的部分（2026-11-21 读的是各自仓库的当前源码和 Claude Code 自身的行为）。

| 项目 | 取 | 不取 |
|---|---|---|
| Codex（Rust，`codex-rs`） | 提交队列和事件队列：界面提交 `Op`，核心发 `EventMsg`，两边不互相调用。条目有 `ItemStarted`、增量、`ItemCompleted` 的生命周期。中断是独立的 `Op`。会话落盘为只追加的 JSONL。输出截断单独成一个小 crate | 一百多个 crate 的规模、沙盒执行、MCP、实时语音、子代理 |
| OpenCode（TypeScript） | 一条消息由有类型的“部分”组成，工具部分有 `pending`、`running`、`completed`、`error` 状态，界面状态是事件的投影。工具带输入输出 schema，注册表按权限规则生成“给模型看的工具快照”，被禁的工具模型看不到。权限拒绝分三种，其中“纠正”会把用户的话回传模型。上下文用量分“供应商报告的”和“之后估算的”两段 | 数据库存会话、插件、Code Mode、云账号 |
| Claude Code | 每个工具有静态元数据（只读、可并行）。工具结果过长时保留头尾。系统提示词稳定、变化的信息追加为消息，保护提示词缓存。设备或工具输出是数据，不是指令 | 本机文件和 shell 工具、子代理、Hooks、记忆文件 |

## 决策

**D-A 操作与事件协议。** 界面和 `serux-agent` 之间只有 `AiOp`（提交）和 `AiEvent`（事件）。每台设备一个由 tokio 任务持有的 `Conversation`，Tauri 命令只投递操作。停止是旁路，直接触发回合的中止句柄。窗口重载用快照重新接上，不保存事件回放环。细节在 §4.9.9。

理由：循环完全不知道 Tauri，可以用脚本化的 `MockProvider` 做完整测试；停止不排在运行中的回合后面（RL-05）；界面状态只是事件的投影，不会和后端状态各存一份。

**D-B 条目的统一形状。** 界面显示、事件传输、`chat.jsonl` 记录用同一组条目（用户、助手、思考、工具调用、通知），工具调用有 `generating`、`running`、`done`、`failed` 四个状态。这直接对应 §3.6.1 的“生成中”卡片。v0.3 的审批卡片是工具调用条目多几个状态，不是新的东西。

**D-C 线上历史只追加。** 发给模型的历史与条目分开存放，只追加、不改写、不重排；助手消息只在完整收到后才追加；工具调用和结果必须成对。六条不变量写在 §4.9.10，用属性测试验证。理由：提示词缓存依赖前缀字节稳定；Anthropic 的思考块带签名，不能改；中断后的历史不合法（缺 `ToolResult`）会让下一次请求直接被拒。

**D-D 只读由类型和依赖保证。** v0.2 的 `serux-agent` 不依赖 `serux-console` 和 `serux-transport`；工具 trait 只有 `ReadTool`，通过 `TerminalReader`（只有读方法）接触终端，没有写的 trait。理由：RL-01 要求“`serux-agent` 不能调用用户输入写入接口”，靠 `check-deps.py` 和类型在编译期成立，比靠评审可靠。v0.3 再引入另一个 trait 和 `Approved<_>`，两者类型不同，不会误注册。

**D-E 脱敏由类型强制。** `serux-llm` 的消息里，发给端点的文字都是 `Redacted` 类型。它只有两种构造方式：经过一个 `&dyn Redactor`（由 `serux-agent` 实现，可能失败），或来自 `&'static str`（编译进程序的固定文字）。适配器因此收不到未脱敏的文字，脱敏器出错时请求无法构造（RL-08）。这个 trait 放在 `serux-llm` 而不是 `serux-agent`，因为依赖方向是 agent 依赖 llm。

**D-F 单一出口。** 所有模型请求只走 `serux-llm` 的 `HttpTransport`：每次请求前过 `Egress::verdict`；不跟随重定向；不使用系统代理；`disabled` 模式下把主机名固定解析到回环地址；TLS 用 `rustls` 加 `ring` 和系统信任库；单个 SSE 事件上限 1 MiB。细节在 §4.10.3。`Egress` 是 `serux-llm` 自己定义的小 trait，因为 `serux-transport::EgressGuard` 在另一个 crate。

**D-G 端点配置独立成文件。** `<SERUX_HOME>/endpoints.toml`，key 引用 `cred://endpoint/<id>`，`endpoint` 作为保留词不能做设备 id。理由：配置坏了只影响 AI，不影响 `config.toml` 里的其他设置，也不影响终端（RL-06）。

**D-H 审计先于发送。** 每轮请求前先写 `llm.request` 审计事件，写不进去就不发送这一轮。`chat.jsonl` 是日志，写入失败只告警，不阻止发送。理由：RL-10 的要求是“先写审计再发字节”，本版虽然没有设备动作，把外发也纳入同一条规则，成本很低，v0.3 不用改。

**D-I 不做的事（v0.2）。** 排队输入；客户端摘要压缩；清理旧工具结果；对话持久化后恢复；占位符还原（自定义词的占位符只在显示时原样保留，v0.3 要把 AI 生成的命令里的占位符还原后执行，到时再做）；HTTP 代理。

## 考虑过的选项

| 选项 | 优点 | 缺点 | 结论 |
|---|---|---|---|
| 用 `genai`、`rig` 等现成的多供应商 crate | 少写适配器 | 新依赖和它们的传递依赖；流式工具入参、思考块回传、`fallbacks`、compaction 这些 Anthropic 专有行为跟不上；出口、重定向、代理、脱敏的控制权在别人手里，RL-08、RL-13、RL-24 无法证明 | 未采用。自己写，ADR-0004 已定 |
| Tauri 命令直接 `await` 一个“跑一轮”的函数，用回调推界面 | 代码少 | 停止要穿过 await；重载后无法重接；测试要带 Tauri | 未采用 |
| 条目即线上历史，一份数据 | 简单 | “已中断”这类界面状态要进线上历史，破坏只追加和缓存；思考块要对界面可见 | 未采用 |
| 把对话存数据库、重启后可继续 | 历史可恢复 | 新增数据库依赖；恢复后的历史要重新校验思考块有效性；v0.2 没有需求 | 未采用，`chat.jsonl` 只读 |
| 工具带“是否只读”标志，由运行时检查 | 一个 trait | 写工具一旦被误标，就能发字节 | 未采用，用类型 |
| 脱敏放在适配器内部 | 调用方不会忘 | 适配器要认识各类规则和每设备设置；工具结果和用户引用的脱敏时机混乱 | 未采用，适配器只接受 `Redacted` |

## 后果

- `tools/check-deps.py` 的 `serux-agent` 允许集合在 v0.2 去掉 `serux-console`；`serux-llm` 加入 `NETWORK_ALLOWED`。
- `serux-llm` 引入 `reqwest`（`rustls-no-provider`、`stream`、`json`，关默认特性）和 `rustls`（`ring`），`futures-util`；`serux-agent` 引入 `futures-util`。都经维护者 2026-11-21 同意，许可证检查按 plan §9 在 T48 做。
- 测试可以分四层，都不碰网络：SSE 解析的属性测试；适配器对录制的 SSE 回放和本地 TCP 假服务；`Conversation` 对脚本化的 `MockProvider`；应用层的端到端对 fake console，并断言设备收到的字节数为 0。
- v0.3 的变化是增量：`ReadTool` 之外加一个会发字节的工具 trait；条目里加审批状态；`serux-agent` 加回 `serux-console`。协议、历史和出口不变。
- 已知限制：规则匹配可能漏掉未登记格式的密钥（§4.11）；`vt100` 与 xterm.js 的渲染有差异，AI 看到的屏幕可能与 FAE 看到的略有不同（ADR-0009）。

## 版本

v0.2.0 起生效。
