---
id: ARC-ADR-048
title: ADR-0048 去掉向 cloud 端点首次外发的确认框，脱敏、预览和审计保留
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

# ADR-0048 去掉向 cloud 端点首次外发的确认框，脱敏、预览和审计保留

## 状态

`accepted`，2026-11-23。维护者在真实窗口里试用后决定：“把数据发给云端模型？”这个确认框是多此一举，去掉。本文修订架构红线 RL-08 的后半句（`cloud` 端点首次外发要设备级确认），并取消功能项 F-LLM-04。RL-08 的前半部分（先脱敏，脱敏出错不发）不变。

## 上下文

v0.2 的设计（F-LLM-04、AC-12、RL-08）要求：某台设备第一次向某个 `cloud` 端点发送内容前，弹出确认框，说明数据会离开这台电脑，要求 FAE 确认客户已同意。确认结果按（设备，端点）记在设备档案的 `cloud_consent` 里，也写进审计事件 `consent.cloud`。没有设备的对话，记在对话自己的 `events.jsonl` 里。

实际使用中，这个框有三个问题：

1. FAE 自己配置了一个 `cloud` 端点，知道它在云端，每台设备第一次发消息再被问一次，是重复提醒。
2. 对话里有引用卡片、`@` 引用、读取工具时，发送前已经可以点“预览”看到脱敏后的实际内容和字节数（T61 的 `ai_preview`），确认框里“查看将发送的内容”这个用途已有更直接的入口。
3. 它让“发第一条消息”多一步，却没有给 FAE 新的信息；客户是否同意，FAE 在对话外就知道，对话框里的一个按钮不会替代这件事。

## 决策

**D-A 去掉首次外发的确认。** 向 `cloud` 端点发送不再弹确认框，不再有“等待确认”的回合阶段。`NeedConsent` 事件、`consent_answer` 命令、`consent.cloud` 审计事件、`Consent::check` 都取消。

**D-B 脱敏不变。** RL-08 的前半部分原样保留：发往模型端点的内容必须先经脱敏管线，脱敏出错一律不发。凭据精确匹配、网络标识保留、自定义词、设备级脱敏类别开关都不变。

**D-C 预览和审计不变。** 发送前仍可用“预览”看到脱敏后的实际内容和字节数；每一轮发往模型的内容（脱敏后）和返回内容仍写入 `chat.jsonl`，`llm.request` 仍先于发送写入审计，写不进去就不发（RL-10）。

**D-D 客户是否同意，回到 FAE 的职责。** PRD 的假设 A-09 本来就写着“把设备数据发往云端模型需另行取得客户同意”，由 FAE 负责；现在不再由界面代为提醒一次。发布说明的“数据会发往哪里”一节写明：配置为 `cloud` 的端点，会收到脱敏后的对话内容、引用的终端文字和工具读到的终端文字。端点的 `location`（`cloud`、`private`）仍保留，用于在设置里标明端点位置，不再决定是否询问。

**D-E 磁盘格式：只停止写入，不迁移。** 设备档案里的 `cloud_consent` 不再写入。旧文件里已有的这个键照常能读，读出后忽略，不删除也不改写文件。对话 `events.jsonl` 里已有的 `consent.cloud` 事件是历史记录，原样保留（审计只追加，RL-25）。新写入的文件里没有这两处。

## 后果

**变好的：** 第一次向云端端点发消息不再被打断；少一个对话框、一条事件、一个命令、两处磁盘记录和一组测试。

**变差的：** 一台设备的客户没有同意把数据发往云端时，不会再有界面上的最后一道提醒；FAE 误把这台设备的内容发给了云端模型，只能靠事后审计发现。这是有意承担的风险，缓解办法是 D-B 到 D-D：内容已脱敏，发送前能预览，发出的内容有记录，同意与否由 FAE 在对话外负责。

**改动面：**

| 位置 | 改动 |
|---|---|
| `docs/DESIGN.md` | RL-08 一行去掉后半句；F-LLM-04 标为“已取消，见 ADR-0048”（编号保留，不复用）；AC-12 只保留脱敏命中数为 0；A-09 去掉“由 FAE 按设备确认（F-LLM-04）”；§3.4 流程 A 第 3 步删除；§4.9 和 §4.9.13 里关于 `NeedConsent`、`consent_answer`、“没有设备的对话如何判断外发确认”的段落删除或改写；§4.10.3 的 `location` 说明改成“标明端点位置”；变更记录加一行 |
| `CLAUDE.md` | 架构红线 RL-08 一行同步 |
| `crates/serux-agent` | 回合阶段去掉“等待确认”；去掉 `NeedConsent`、`Consent` 操作和相关状态 |
| `crates/serux-store` | 设备档案不再写 `cloud_consent`（仍可读）；对话事件不再写 `consent.cloud` |
| `src-tauri` | 去掉 `consent.rs`、`consent_answer` 命令，设备 AI 设置里不再有同意记录 |
| `ui/` | 去掉 `ConsentDialog`、`need_consent` 事件和相关状态 |
| 测试和检查单 | 去掉对应用例；`tests/hil/v0.2.0-checklist.md` 里 H-72 的首次外发确认项改写；`docs/release-notes/v0.2.0.md` 的相关说明改写 |

## 不做什么

- 不放宽脱敏，也不新增“关闭脱敏”的开关。
- 不改 `private` 端点的任何行为。
- 不改 RL-13（只连用户配置的模型端点）和 RL-24（所有联网走 `serux-network::check`）。
- 不迁移或删除已有的 `cloud_consent` 记录和 `consent.cloud` 事件。
