---
id: ARC-ADR-030
title: ADR-0030 对话 Checkpoint 与回退
diataxis: explanation
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
adr_status: accepted
supersedes: null
superseded_by: null
---

# ADR-0030 对话 Checkpoint 与回退

## 状态

`accepted`（只限 `conv` 作用域），2026-11-26。原 `proposed`，2026-11-16。v0.3 只做 `conv`（spec Q21，维护者 2026-11-25）。`local`、`full` 依赖 host-work 目录、Skill 草稿和记忆，这些功能未实现，两个作用域保持 `proposed`，随对应功能版本再评审。

**v0.3 对 `conv` 的补充。** Checkpoint 存在对话目录 `<SERUX_HOME>/conversations/<conversation_id>/checkpoints/<checkpoint_id>.json`（字段见 DESIGN §4.13.3），不在会话目录，因为对话不绑连接（ADR-0046）。每个对话最多保留 50 个。`checkpoint.rollback` 写进对话的 `events.jsonl`。回退弹层写明之后的消息数、工具调用数、发往设备的字节数、是否有待审批动作，并写明“设备上已经执行的命令不会撤销”。回退后之后的消息折叠成“已跳过 N 条”，可展开还原，也可以从这里改写后重发；之后发的新消息里模型看不到被跳过的消息。手动 `Ctrl+Shift+Z` 随 `local`、`full` 一起做，不在本版。

## 上下文

- FAE 会反复让 AI 重跑同一段排查，期间走错路、改歪配置、写错 Skill 草稿的情况常见。手动"撤回几条消息"做不到：工具调用已经写进审计，设备端的字节也发出去了。
- Claude Code 的 `/rewind` 和 Opencode 的对话 snapshot 都是只回退会话状态（消息、工具结果、草稿），不碰已经发到目标设备或已写入文件系统的那部分副作用，使用门槛低。
- Serux 的会话状态比两者多一层：审计、记忆候选、Skill 草稿、host-work 目录、writer lease。回退必须覆盖这些，否则"回退了但旧事实还在"会误导下一轮推理。

## 决策

对话以 Checkpoint 为粒度回退，分三类作用域。

### Checkpoint 时机

每条用户消息提交前自动打一次 Checkpoint；AI 发起一次需要审批的动作前再打一次。手动 `Ctrl+Shift+Z` 可以即时打一个。

### 作用域

| 作用域 | 覆盖 | 不覆盖 |
|---|---|---|
| `conv` | 消息列表、工具调用记录、未提交的草稿、模型切换历史、`chat-tabs` 当前选中 | 审计、设备字节、host-work 文件、memory |
| `local` | 以上 + host-work 下该会话的文件 + 该会话写进 `drafts/` 的 Skill 草稿 | 审计、设备字节、memory |
| `full` | 以上 + 回滚该会话写入的 memory 候选 | 审计、设备字节 |

设备侧字节任何作用域都不回退——已发出去的 `arp -d` 不会被撤销。UI 对此直说："设备侧动作不回退，只回退对话"。审计日志永远只追加（RL-10、RL-16），回退动作本身写一条 `checkpoint.rollback` 事件。

### 存储

Checkpoint 存在 `<CONFIG_DIR>/sessions/<session-id>/checkpoints/<ts>.json`，内容是会话状态的全量快照（消息列表、工具结果、草稿）加对 host-work 文件的 copy-on-write 哈希链接。单会话默认保留 50 个 Checkpoint，超出按时间裁剪。

### UI

- 对话里每条消息左侧有 `cp` 圆点（已有），点一下展开"回退到此"。弹出层展示三个作用域选项和"此 Checkpoint 之后发生了什么"（消息数、工具调用数、设备字节数、是否有待审批动作）。
- 默认选中 `conv`。`local` 需要确认。`full` 需要强确认并提示会退回 memory 候选。
- 回退后，被跳过的消息不删，用灰色折叠条表示"已跳过 N 条"，点开可还原。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 不做回退，只允许清空对话 | 最简单 | 排查重做一次代价大 | 未采用 |
| 像 Claude Code `/rewind` 一样只回会话状态 | 轻量 | host-work 和 draft 不同步，下一轮基于错误事实推理 | 未采用，Serux 比 CC 多这几层状态 |
| 分作用域 Checkpoint（本决策） | 用户看得清自己回退了什么 | 存储和实现复杂度高 | 采用 |
| 像 Opencode 做全量 snapshot | 覆盖最全 | 把设备侧字节也 snapshot 会误导"回退=撤销"预期 | 未采用 |

## 后果

- 新增 `serux-store` 的 `CheckpointStore`，与 session store 同生命周期。
- `serux-agent` 在 `user_input.submitted` Hook 之前、`action.proposed` Hook 之前调 `CheckpointStore::snapshot(scope=auto)`。
- host-work 在每次 Checkpoint 时用 copy-on-write（Windows `CopyFileExW`，Linux reflink / 回退到硬链）打点，单次开销 < 50 ms（经验值，实机需测）。
- memory 候选、Skill 草稿：各自实现 `Snapshot` trait，Checkpoint 存指针，不深拷贝。
- 增 AC-30：回退 `conv` 后再发工具调用，审计写一条 `checkpoint.rollback` 带前后 Checkpoint id，哈希链连续。
- 增 AC-31：`full` 回退后，被撤回的 memory 候选不会出现在后续检索里。

## 可逆性

Checkpoint 本身不可逆（回退不回退），但每次回退也会打一个 "pre-rollback" Checkpoint，所以回退可以被再回退回去。

## 验证

- 单元：`CheckpointStore` 的作用域合并逻辑，host-work 的 CoW 失败回退到普通拷贝。
- 回放：回放两条 SSE 工具调用后回退 `conv`，验证消息树重建正确、审计链连续。
- 实机：Windows 11 和 Ubuntu 24.04 上回退 50 次，确认 host-work 快照被正确清理。

## 关联

DESIGN.md §4.9.9（Checkpoint 流程）、§4.10（会话存储）、§4.11（审计）。
RL-10、RL-16。
[[ai-written-memory]]、[[save-as-skill-flow]]、[[host-shell-exec]]。
