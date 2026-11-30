---
id: ARC-ADR-060
title: ADR-0060 跨协议换端点保留对话上下文（修订 DESIGN §4.9.10 不变量 6）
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

# ADR-0060 跨协议换端点保留对话上下文

## 状态

`accepted`，2026-11-29，维护者决定。起因：维护者在模型选择器里从 `claude-haiku-5-5`（Anthropic 协议）换到 `gpt-6.2-sol`（OpenAI 兼容协议），选项上标着“会开新对话”，问对话是否一定绑定模型、能否带着上下文换。修订 DESIGN §4.9.10 不变量 6 和 §4.9.13“换端点”一段。

## 上下文

- 不变量 6（v0.2）：跨协议换端点不复用历史，开新对话。理由是 Anthropic 的思考块带签名，只对产生它的模型有效。
- 同一份 DESIGN 的 §4.9.13 已经允许跨协议**恢复**：从 `chat.jsonl` 重建历史，保留文字和工具往返，丢弃不透明块；含 compaction 块时返回 `NotPortable`。§4.9.13 区分两者的理由是“实时换端点发生在一次正在进行的思考链中”。但 `switch_endpoint` 只在回合空闲时受理（`check_phase`），不存在“进行中的思考链”。
- `chat.jsonl` 的 `in` 行本来就不含不透明块（T73，§4.9.13 已知限制 2），所以从记录重建出的历史天然不带思考签名，可以发给任一协议。
- T146 的 `Conversation::rewind` 已经实现“从打开的对话自己的记录重建并原地替换历史，id 不变、文件不关”。

## 决策

| 编号 | 决定 |
|---|---|
| X1 | 跨协议换端点时，从当前对话的 `chat.jsonl` 按目标协议重建历史（`prepare_resume` + `install`，与 `rewind` 同一条路径），对话 id 不变，条目照旧显示，下一条消息接着这段历史发给新端点 |
| X2 | 重建失败时回落到开新对话（v0.2 的行为）。失败包括：记录含 compaction 块而目标不是 Anthropic（`NotPortable`）、记录读不到（对话还没有文件，或 `NotFound`、`Unreadable`）、脱敏器出错。回落时窗口照常收到 `Reset` 和新的 `ConversationChanged` |
| X3 | 重建时按 §4.9.13 的预算规则（端点上限的 50%）从最早的整轮截断，截断时窗口收到 `resume_truncated` 提示 |
| X4 | 这次重建不发 `resumed` 提示，只发 `switched`。`ResumeData` 加 `announce` 字段区分恢复和换端点 |
| X5 | 重建后保留当前设备和联网工具的选择（同 `rewind`）。`last_context` 清空，下一条消息重新带上 `<serux_context>`，新模型能看到设备信息 |
| X6 | 不另写 `note` 行：记录里没有不透明块，重建没有可丢的块；compaction 块由 X2 处理 |
| X7 | 模型选择器去掉“会开新对话”标记。含 compaction 的对话很少，窗口事先不知道；真回落时对话区被清空、出现新对话，FAE 看得到 |

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| 维持 v0.2：跨协议一律开新对话 | 不采用。维护者明确要带上下文；§4.9.13 已有可用的转换 |
| 在内存里转换历史：遍历 `History`，去掉 `Opaque` 块 | 不采用。要在 `serux-agent` 里另写一套转换并另测一遍；从记录重建复用了恢复、回退两条已测路径，结果与“关掉再恢复”一致 |
| compaction 时拒绝切换、返回错误 | 不采用。FAE 选了新模型却换不过去，还要再点“新对话”；回落到新对话更直接 |

## 后果

- 换到新协议后，新模型看不到之前的推理过程（思考块），只看到文字、工具调用和工具结果。
- 跨协议后提示词缓存失效，这在 v0.2 开新对话时同样如此。
- 新端点上下文窗口更小时，最早的几轮不进上下文，界面标出“不在上下文里”的轮次（§4.9.13 的现有显示）。

## 对红线的影响

- RL-08：重建时文字再过一次脱敏器，出错则回落，不发送任何东西。
- RL-04、RL-25：不变。重建只读记录，不改记录，不改审计。
- 不改磁盘格式，不新增依赖。

## 验证

- `conversation_tests::switch_another_protocol_reads_the_open_conversation_again_and_goes_on_in_it`：恢复一个 Anthropic 对话后换到 OpenAI 端点，对话 id 不变，条目都在，只有一条 `resumed` 提示，有 `switched` 提示，下一次请求带着 6 条旧消息和 1 条新消息。
- `conversation_tests::switch_another_protocol_after_server_compaction_starts_a_new_conversation`：含 compaction 的对话换到 OpenAI 端点，对话 id 变化，下一次请求只有 1 条消息。
- 同协议换端点的行为不变（`conversation_same_protocol_switch_keeps_the_history_and_another_without_a_record_starts_over`）。

## 关联

DESIGN §4.9.10 不变量 6、§4.9.13、§4.9.9 `SwitchEndpoint`。ADR-0046（对话历史与恢复）。
