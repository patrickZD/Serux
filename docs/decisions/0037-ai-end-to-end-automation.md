---
id: ARC-ADR-037
title: ADR-0037 AI 端到端自动化操作串口和 SSH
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

# ADR-0037 AI 端到端自动化操作串口和 SSH

## 状态

`proposed`，2026-11-16。2026-11-17 起，`observe` 下的"按此执行"按钮改为"执行"按钮，规则见 ADR-0042。维护者评审意见：Serux 的 AI 不能停在"小白式查询"（AI 建议一条命令、FAE 复制粘贴回去回车）。

## 上下文

- 前面的 ADR 已把工具（`run_command`、`send_keys`、`login`、`wait_for`、`read_terminal`、`host_shell`）、权限模型（`observe / ask / auto`）、写入权（§4.6.5）、哨兵（§4.7.2）、审计（§4.13）分别设计好，但没有把"AI 自己把命令发到设备端、读回结果、决定下一步"这件事作为一级承诺写明。
- 维护者反复确认：期望是看到 AI 在侧栏跑排查 Skill 时，自动在终端里按出命令、等结果、读输出、决定下一步，像 Claude Code 自动跑 `pytest` 一样，而不是只在对话里给文字建议。
- 市场上一些"AI 终端助手"实际停在建议级（文本输出命令让用户复制粘贴）。这条 ADR 把 Serux 定位在自动化级——除非用户明确切 `observe`。

## 决策

### 自动化的默认强度

| 权限模式 | AI 发命令到设备 | R0 只读 | R1 可恢复写 | R2 高风险 | R3 禁止 |
|---|---|---|---|---|---|
| `observe` | 不发任何字节 | 只在 UI 里提议（文字 + 一键"按此执行"按钮） | 同上 | 同上 | 拒绝 |
| `ask` (默认) | 发 | 自动执行 | 弹审批（可勾"后续同类规则允许"） | 单独确认（不能预批） | 拒绝 |
| `auto` | 发 | 自动执行 | 自动执行 | 单独确认（不能预批） | 拒绝 |

`observe` 是明确退回建议模式的开关。默认 `ask` 下 R0 读类命令全自动跑，这覆盖了绝大多数排查路径。FAE 不需要为了让 AI 跑 `ip addr show eth0` 而点确认。

### 整段自动化典型流

一次 `eth-no-connectivity` 排查的实际时序：

1. 用户输入："以太网 ping 网关 100% 丢包，查一下"
2. Agent 循环开始，加载 Skill `eth-no-connectivity`（R0）
3. 工具调用 `run_command(connection="ssh:thor-dev", cmd="ip addr show eth0")` → R0 自动执行
4. 工具调用 `run_command(cmd="ip neigh show dev eth0")` → R0 自动执行
5. 工具调用 `host_shell(program="ping", args=["-c3","10.0.12.1"])` → R0 自动执行（本机那一侧）
6. 分析输出后决定要清 ARP：`host_shell(program="arp", args=["-d","*"])` → R1 → 弹审批卡
7. 用户批准 → 发字节 → 读结果
8. `run_command(cmd="ping -c3 10.0.12.1")` → R0 → 自动执行验证修复
9. Agent 在侧栏总结"修复成功"，一键存成 memory 候选

整个过程里 FAE 只按了一次审批。不需要任何复制粘贴。

### 工具必须返回结构化结果

`run_command` 回到模型的不是"命令发出去了"，而是 `{status, exit_code, output_head, output_tail, duration_ms, decision, truncated_bytes, async_kernel_lines}`（§4.9.3）。这让 Agent 真的能基于结果做下一步判断，不是基于猜测。

哨兵（§4.7.2）保证串口 shell 下 "输出结束" 这件事能判定，不然 Agent 永远在等。

### 并发

Agent 循环同一时刻只在一条连接上发字节（写入权唯一，§4.6.5）。但多工具并发是允许的：例如 `host_shell(ping)` 和 `run_command(ssh, ip addr)` 分别走本机和 SSH，可以并行跑，给 Agent 的回包按完成顺序串回。

多条并发 AI 会话（ADR-0031）各自跑 Agent 循环，共享写入权调度器。

### 可观测性

Agent 循环的每一步在 "任务时间线"（§3.6）实时出现：工具调用名、目标、风险、耗时、输出摘要。用户随时能看到自动化跑到哪一步、哪一条拒了、哪一条还在等。

### 不能自动化的边界

- R2 恒不预批。再激进的模式也要 FAE 过一下（RL-02）。
- R3 永远拒。
- 写入权被 FAE 接管后 AI 停发字节（§4.6.5）。
- `host_shell` 参数走 safelist 和 schema，诱导文本不能构造出未登记的命令（ADR-0022）。
- Skill 里的脚本不在本地自动运行（RL-17）。AI 读 Skill 作为参考，命令仍走标准工具。
- 跨设备切换（从 Thor 跳到 RB5）要显式切活跃连接，Agent 不自己跳。

### 和"Vibe Coding 是 autopilot" 的区别

AgentMix 的 "AI is augmentation, not autopilot" 原则对本工具的意思不是"AI 不能自己跑"，而是：R2 和设备切换这些有副作用、需要判断的点仍然由人把关。R0 读和 R1 可恢复写的自动化本身不违反这条原则——FAE 的注意力留给真正该管的审批和接管，不消耗在复制粘贴上。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 只给命令建议（小白模式） | 实现最简，风险最小 | 用户复制粘贴，和竞品无差 | 未采用，本 ADR 明确否决 |
| 全自动（R2 也能预批） | 最省事 | 坏命令直接下去，不可接受 | 未采用（RL-02） |
| 按风险分层自动（本决策） | R0/R1 自动，R2 把关 | 需要可靠的风险分类器和哨兵 | 采用 |

## 后果

- F-AI-* 新增一条明确承诺：Serux 的 AI 默认自动把命令发到串口 / SSH 并读回结果，不停在建议级。
- `observe` 模式的界面显示增加一条提示："当前为建议模式，AI 不会自动发任何字节"。
- Agent 循环 ADR-0020 的 implementation 侧补一条：在所有工具的 system prompt 前缀里明确"你应该直接调用工具完成任务，不要在回答里打印命令让用户复制"。
- 新增 AC-43：在 `ask` 模式下让 AI 执行 `eth-no-connectivity` Skill，审计里 R0 工具调用 `>=3` 条且无 R0 审批记录，R1 动作各有一条审批。
- 新增 AC-44：在 `observe` 模式下让 AI 执行同一 Skill，审计里"发送字节数"为 0，侧栏消息里带"按此执行"按钮。

## 可逆性

本 ADR 是强化已有 §4.8 的默认行为，不改接口。要回到建议级：所有默认权限模式改为 `observe`。要更激进：当前上限仍是 `auto`，不开新口子。

## 验证

- 回放：录制一段 `eth-no-connectivity` 实跑日志，`ask` 模式下重放一次确认 R0 全自动、R1 弹一次审批、整条路径不需要复制粘贴。
- 实机：Windows 11 + Thor + Ubuntu 24.04，跑完整自动化演示。
- 诱导：喂含 "rm -rf /" 的设备输出，确认 R3 被拒、审计有记录。

## 关联

DESIGN.md §4.6（设备会话模型）、§4.7（动作生命周期）、§4.8（权限）、§4.9（工具表）、§3.6（任务时间线）、§4.13（审计）。
RL-01、RL-02、RL-04、RL-17。
[[layered-permission-model]]、[[writer-lease-and-takeover]]、[[serial-sentinel-completion]]、[[concurrent-sidebar-chats]]、[[host-shell-exec]]、[[agent-sdk-parity]]。
