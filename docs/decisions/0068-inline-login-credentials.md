---
id: ARC-ADR-068
title: ADR-0068 login 工具接受内联凭据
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

# ADR-0068 login 工具接受内联凭据

- **状态**: proposed
- **日期**: 2026-12-06
- **关联**: RL-03, ADR-0051, DESIGN.md §4.9.2

## 背景

FAE 在现场经常在消息里直接写"用户名：user，密码：admin 登录系统"。
当前 `login` 工具只接受 `credential_ref`（凭据引用），密码从凭据库
或安全对话框获取。如果凭据库没有对应条目，弹出空白对话框，AI 卡住。

自动化场景下（重启后自动登录、批量操作），弹对话框中断执行流是不可
接受的。

## 决策

### L1 login 工具增加可选 username + password 参数

`login` 工具在现有 `credential_ref` 之外，接受可选的 `username` 和
`password` 字段。三种用法互斥：

1. `credential_ref` — 从凭据库查找（现有行为）
2. `username` + `password` — 内联凭据，直接使用
3. 两者都没有 — 弹安全对话框（现有行为）

### L2 密码在工具调用后立即脱敏

模型输出中的 `password` 字段在工具调用执行后，从对话历史中替换为
`"[REDACTED]"`，不进入后续的模型请求上下文。这与 RL-03 的要求一致：
凭据不进模型请求（后续轮次）、日志、审计、导出、前端状态、崩溃信息。

### L3 密码发往设备走 WriteBytes::Secret

内联密码和凭据库密码走同一条安全路径：`WriteBytes::Secret`，
`serux-transport` 的日志层不记录其内容。

### L4 审计事件不含密码

`action.proposed` 和 `credential.filled` 的 payload 不包含密码值，
只记录 `"source": "inline"` 表示凭据来源。

### L5 用户名可进审计

用户名不是秘密（设备上 `whoami` 就能看到），`credential.filled` 的
payload 记录 `"user": "..."` 供审计追踪。

### L6 credential_ref 优先

如果模型同时传了 `credential_ref` 和 `username`/`password`，
`credential_ref` 优先。这鼓励模型优先使用已保存的凭据。

## 对 RL-03 的影响

RL-03 原文："凭据不进模型请求、日志、审计、导出、前端状态、崩溃信息。"

- 模型请求：密码在当前轮次的工具调用参数里出现一次，之后从历史中脱敏
  为 `[REDACTED]`，不进入后续轮次。
- 日志/审计/导出/崩溃：不含密码。
- 前端状态：工具调用卡片显示 `password: [REDACTED]`。

这是 RL-03 的**放松**：密码在当前轮次的模型输出里短暂出现。接受的理由
是用户自己在消息里明确提供了密码，且密码在执行后立即脱敏。
