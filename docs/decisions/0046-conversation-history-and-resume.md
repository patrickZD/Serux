---
id: ARC-ADR-046
title: ADR-0046 对话历史与恢复：对话不绑连接，独立目录，从 chat.jsonl 重建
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

# ADR-0046 对话历史与恢复：对话不绑连接，独立目录，从 chat.jsonl 重建

## 状态

`proposed`，2026-11-22。维护者同日确认了 DESIGN.md §4.9.13 的方向和四个待决点（见“决策”）。DESIGN.md 的对应正文是 §4.9.13，以及 §4.9.9 的生命周期、§4.13 的存储。部分取代 ADR-0043 的 D-A（“每台设备一个 `Conversation`”）和 D-I 里“对话持久化后恢复”一项。

## 上下文

ADR-0043 把对话绑在设备的会话目录上：设备最后一个连接关闭，对话就结束，`chat.jsonl` 写在会话目录里。这有三个问题。没有连接时不能问“这个报错是什么意思”。一次排查常常跨几台设备和几次重连，对话却被切成碎片。对话关闭后无法回看，也无法接着聊，而同类工具（Codex CLI 的 `/resume`）把这当作基本能力。

## 决策

**D-A 对话不绑连接。** 应用同一时刻一个活动对话。`Send` 不再返回 `NoSession`，最后一个连接关闭或新连接打开都不影响对话，`Closed` 事件不再发出。对话在用户开始新对话、恢复另一个对话或退出应用时结束。取代 AC-75，与 AC-89 一致。

**D-B 对话自己的目录。** `<SERUX_HOME>/conversations/<id>/` 下放 `meta.json`、`chat.jsonl`、`events.jsonl`，不受 `storage.sessions_dir` 影响。id 是 `YYYYMMDD-HHMMSS-<4 位十六进制>`（UTC），用 `create_dir` 创建，重名换后缀重试最多 8 次。理由：对话可以跨设备也可以不涉及设备，放进任何一个设备的会话目录都是错的归属；固定在家目录下，删除和保留不会碰会话记录。

**D-C 对话自己的审计。** AI 侧的审计事件（`conversation.started`、`conversation.resumed`、`llm.request`、`llm.error`、`consent.cloud`、`redaction.changed`）写进对话的 `events.jsonl`，沿用哈希链格式。`consent.cloud` 自 ADR-0048 起不再写入，见 ADR-0048。设备相关的事件仍写设备会话。RL-10（先写审计再发字节）不变：对话目录或事件写不进去，这一轮不发送。

**D-D 无设备对话的外发确认。** 没有当前设备时：脱敏用默认类别、没有自定义词；`cloud` 端点的确认记在对话自己的 `events.jsonl`，每个对话每个端点问一次，不写进任何设备档案。（维护者 2026-11-22 确认。）这一条的确认部分已由 ADR-0048 取消，见 ADR-0048；脱敏部分不变。

**D-E 恢复只读 `chat.jsonl`。** 从已经脱敏的 `out`、`in`、`tool` 行重建线上历史，不读设备会话和原始字节，所以不会重放任何未脱敏内容（RL-08、RL-16）。重建出的文字再过当前脱敏器。遇到坏行就在该行停止，把有效前缀复制到新对话目录继续，原目录不动。

**D-F 跨协议恢复允许。** 内部消息模型与协议无关，所以保留文字和工具往返，丢弃全部不透明块并写 `note`。含 compaction 块的对话不能跨协议恢复（`NotPortable`）。（维护者确认。）

**D-G 恢复预算 50%。** 超过端点上下文上限的 50% 时，从最早的整轮丢弃，给本回合的工具读取和回复留空间。被丢弃的轮仍在界面显示，`chat.jsonl` 不变。（维护者确认。）

**D-H 删除对话同时删它的 `events.jsonl`。** 这不违反 RL-25：RL-25 说的是 Checkpoint 回退不改审计，而删除对话是用户整体删除一个对话的全部记录，与会话目录的保留清理（§4.13.2）同类。（维护者确认。）

**D-I 旧的会话目录 `chat.jsonl` 不迁移、不读、不删。** v0.2 之前没有发布过，没有需要保住的用户数据。

## 后果

- 新增磁盘格式：`conversations/<id>/` 下三个文件和 `meta.json` 的字段。`meta.json` 带 `schema_version`，更大的版本按“不可读”处理且不改写。
- `meta.json` 每回合更新一次，崩溃最多少记一个回合，不影响恢复。
- `pending-events.jsonl` 缩小职责：只接收没有活动对话目录时的 `redaction.changed`，创建对话目录时并入。
- 对话的 `events.jsonl` 沿用 `AuditEvent` 的类型。其中 `session_id` 字段存放对话 id，不新增字段名，这样哈希链校验和导出工具不用改。
- 窗口侧：事件的 `conversation` 字段由设备 id 改为对话 id；`ai_attach` 不带设备；`ai_send` 带可省的 `device`。
- 回合运行中输入框仍接受 `/` 命令（`/stop` 等），普通文字返回 `Busy`。

## 备选

- 继续绑会话目录、只在没有连接时开一个临时对话：同一个排查会被拆成多个对话，恢复要跨两种目录，放弃。
- 把对话存在 SQLite：要新增依赖，也与会话记录的 JSONL 风格不一致，放弃。
- 全局一份确认而不是记在对话里：一次点击覆盖所有对话，与 RL-08 的“设备级确认”精神不合，放弃。
