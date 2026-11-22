---
id: ARC-ADR-020
title: ADR-0020 不内嵌 Agent SDK，但功能对标 Claude Agent SDK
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

# ADR-0020 不内嵌 Agent SDK，但功能对标 Claude Agent SDK

## 状态

`proposed`，2026-11-15。维护者评审意见：别一句"不接 SDK"收尾，需要给出功能对标和落地方案。本 ADR 替换之前的简化版 ADR-0020。

## 上下文

- 维护者的实际诉求是：Agent 本机环境访问能力、Hooks、MCP、记忆系统、子 agent，一个也不能少，否则生态点全差一截。
- Claude Agent SDK（`claude-agent-sdk` / `@anthropic-ai/claude-agent-sdk`）是把 Claude Code 封装成库，内置 Bash/Read/Write/Edit/Grep/WebSearch/WebFetch、hooks、子 agent、session。
- Anthropic SDK 的 Tool Runner 只做工具调用循环。
- 两者都没有官方 Rust 绑定。Managed Agents 需要把会话送到 Anthropic 托管沙箱，和客户现场数据不出网的需求冲突。

## 决策

**自建 Rust agent 循环，功能层一一对标 Claude Agent SDK**。SDK 做参考实现，不内嵌运行时。能力映射见下表，每一项都有独立 ADR 落地：

| Claude Agent SDK 能力 | Serux 对应实现 | 关联 ADR |
|---|---|---|
| `Bash` 工具 | `run_command`（SSH 目标）、`send_keys`（串口目标）、`host_shell`（本机 safelist） | ADR-0008、ADR-0007、ADR-0022 |
| `Read` / `Write` | `host_probe.env_file`（只读）、`host_write`（白名单路径） | ADR-0018、ADR-0022 |
| `WebSearch` / `WebFetch` | `web_search` 加 `web_fetch` 两个客户端工具，经 `serux-network::check` | ADR-0044（v0.2.1） |
| `Glob` / `Grep` | `host_probe.list_dir` + 过滤参数 | ADR-0018 |
| 权限策略 | Serux 权限引擎（模式 + R0-R3 + 分层规则） | ADR-0005、ADR-0027 |
| Hooks | 五事件点的 safelist 命令 hook | ADR-0023 |
| 子 agent | 预留接口，v0.7+ 落地 | 本 ADR |
| MCP | MCP 客户端，工具挂在 Skill Set 层 | ADR-0024 |
| Session 管理 | 本地会话记录 + 审计 | §4.13 |
| Memory | 自写记忆系统（参考 Claude Code memdir） | ADR-0026 |
| Session 复用 prompt cache | `serux-llm` compaction + Anthropic cache_control | ADR-0004、§4.9.3 |

### 为什么不嵌 SDK

1. **语言绑定**：Rust 没有官方 SDK。嵌 Python/Node 子进程会把审计、脱敏、红线切到两个进程，`RL-01` 和 `RL-10` 难保。
2. **工具默认语义冲突**：SDK 的 `Bash` 默认执行在本机当前目录，Serux 需要三条命令路径（SSH 目标 / 串口目标 / 本机 safelist），每条权限、审批、审计都不同。改到 SDK 工具就是 80% 重写，SDK 价值被稀释。
3. **权限模型不兼容**：SDK 的 `allow / deny` 粗粒度，Serux 的 R0-R3 和控制台状态机绑定，不是 hook 回调能完整复现的（RL-02、RL-14）。

### 为什么不嵌 Tool Runner

Tool Runner 只提供工具循环，Serux 的 `serux-llm` 已经用 `reqwest` 和 SSE 解析把这块做了（ADR-0004）。嵌一个 Python/Node 进程得不偿失。

### 为什么不接 Managed Agents

Managed Agents 要把会话送到 Anthropic 托管的沙箱容器，客户现场数据不能出网（RL-08、RL-13），而且沙箱里拿不到本地串口。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 功能对标自建（本决策） | 全 Rust，红线落地在自己代码，所有模型适配器通用 | 多写 2000-3000 行 | 采用 |
| 嵌 Tool Runner | 省工具循环代码 | 跨语言进程、红线碎片化 | 未采用 |
| 嵌 Claude Agent SDK | 内置工具全 | 工具语义不兼容。绑 Python/Node | 未采用 |
| Managed Agents | 省所有 agent 层 | 现场数据必须出网 | 不适用 |

## 后果

- 新增工程项：DESIGN.md §4.9 的 Agent 子系统拆分、§4.9.9 Hook、§4.9.10 MCP、§4.9.11 Skill Git 同步。
- `serux-agent` 继续承担工具注册、上下文组装、脱敏管线、Skill / 知识包 / 记忆加载、SkillDraft 生成、审计事件发送、hook 分发。
- API 变化应对：claude-api skill 缓存标记 2026-10-06，实现前按官方文档复核 model id 和 beta header（P-12 已登记）。
- 子 agent 能力放 v0.7+，预留 `subagent_type`、`isolation` 两个字段到工具 schema，不急于落地。

## 可逆性

工具循环在 `serux-agent`，模型调用在 `serux-llm`。将来出现 Rust 原生 SDK 或者场景变化，可以替换循环代码而不动 `serux-policy`、`serux-console`、`serux-transport`。

## 验证

- RL-01 到 RL-10 的测试覆盖就是对自建循环的验证。
- 本 ADR 的下位 ADR（ADR-0022 到 ADR-0027）各自补验证。

## 关联

DESIGN.md §4.9、§4.10、§4.9.8。ADR-0001、ADR-0004、ADR-0015、ADR-0018、ADR-0022 到 ADR-0027、ADR-0029。

## 消息来源

- [Claude Agent SDK](https://code.claude.com/docs/en/agent-sdk)
- [Anthropic SDK Tool Runner](https://docs.anthropic.com/en/docs/build-with-claude/tool-use)
- [Claude Code 的 memdir 源码](file:///E:/AI/Claude%20Code/claude-code/src/memdir)
