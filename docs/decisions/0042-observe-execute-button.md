---
id: ARC-ADR-042
title: ADR-0042 只读模式下建议命令的"执行"按钮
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

# ADR-0042 只读模式下建议命令的"执行"按钮

## 状态

`accepted`，2026-11-26（v0.3 随执行引擎和权限引擎实现，AC-07）。原 `proposed`，2026-11-17。维护者决定：只读（`observe`）模式下，AI 建议命令旁加"执行"按钮，FAE 点击后命令发送到串口或 SSH。本 ADR 取代 ADR-0037 中"按此执行"按钮的部分，按钮名改为"执行"。同日维护者确认分级处理方式（低风险点击即放行，高风险二次确认，R3 禁用）和 `UserClickedSuggestion` 判定来源，DESIGN.md §4.8.4 已同步。

## 上下文

- ADR-0037 写"文字 + 一键'按此执行'按钮"，DESIGN.md AC-44 写"带模拟标记"，两处不一致。
- 按钮发出的命令文本由模型生成，属于不可信输入（RL-04）。如果点击后直接当作用户键入发送，R2、R3 命令也能一键发出，绕过 RL-01、RL-02、RL-14。
- 执行引擎和权限引擎在 v0.3 才有。v0.2 只有 AI 面板。

## 决策

- `observe` 下所有 AI 工具调用仍被拒绝，AI 动作发送字节数为 0（AC-07）。建议命令只是侧栏里的文本。
- 每条建议命令旁显示"执行"按钮。按钮是 FAE 的操作，不是 AI 动作。点击不改变权限模式，AI 不能触发点击。
- 前端只传 `suggestion_id`。后端按 id 取出存下的命令文本，不接受前端回传的命令文本，避免点击前后文本被替换。
- 点击后命令仍进入本地风险分类和 `serux-policy` 判定，不走"用户键入"的直通路径：

| 风险等级 | 点击后的结果 |
|---|---|
| R0、R1 | 点击即确认，直接发送 |
| U（未知） | 弹出确认，显示完整命令 |
| R2 | 弹出单独确认，不能预批（RL-02） |
| R3 | 不发送，按钮置灰，提示 FAE 自己在终端输入（RL-02、ADR-0027） |

- 发送前先写审计（RL-10）：`action.proposed`（`actor=ai`）、`action.approved`（`actor=user`，`suggested_by=ai`）。点击后的字节和结果沿用动作卡片和审计事件。
- 需要写入权。FAE 或其他动作持有写入权时，按钮置灰并说明原因。

## 版本

按钮依赖权限引擎和执行引擎，所以不在 v0.2。v0.2 的建议命令是文本，附"复制"。SSH 的"执行"随 v0.3，串口的"执行"随 v0.4。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 点击后按用户键入直接发送 | 实现最简单 | R2、R3 命令可一键发出，绕过红线 | 未采用 |
| 点击后仍走分类和判定（本决策） | 红线不变，R3 仍不发送 | `serux-policy` 要支持"用户点击建议"这一来源 | 采用 |
| 只读模式不放按钮，FAE 自己复制 | 只读就是只读 | 回到 ADR-0037 要避免的"复制粘贴"体验 | 未采用 |

## 后果

- `serux-policy::decide` 增加动作来源 `UserClickedSuggestion`。`observe` 模式下，来源为 AI 的动作返回 `Deny(ObserveMode)`，来源为 `UserClickedSuggestion` 的动作按风险等级判定。这改变了 §4.8.4 的判定入口，需要评审（CLAUDE.md "Ask first"：默认判定矩阵）。
- `observe` 界面提示改为："当前为只读模式，AI 不会自动发送任何内容，建议命令需要你点击执行"。
- AC-07 和 AC-44 已更新。

## 可逆性

按钮是界面入口加一个判定来源。去掉按钮只需删除入口，判定矩阵的其余部分不变。

## 验证

- 单元：`decide` 对 `UserClickedSuggestion` 在 R0 到 R3 和 U 上的表驱动用例，每个等级一个正例一个反例。
- 模拟：前端回传被篡改的命令文本时，后端只执行存下的文本。点击 R3 建议后发送字节数为 0。
- AC-07、AC-44。

## 关联

DESIGN.md §4.8.1、§4.8.4、RL-01、RL-02、RL-04、RL-10、RL-14、AC-07、AC-44。ADR-0005、ADR-0027、ADR-0037。
