---
id: ARC-ADR-027
title: ADR-0027 风险等级 UI 内部化 + 命令面板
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

# ADR-0027 风险等级 UI 内部化 + 命令面板

## 状态

`proposed`，2026-11-15。维护者评审意见：R0/R1/R2/R3 不应该暴露给用户，普通模式里要隐藏。同时对话框要支持 `/` 命令和智能提示，像 Cursor 和 Claude Code。

## 上下文

- 本地内部需要 R0-R3 来做风险判定（§4.8），但对 FAE 展示这几个字没有意义，FAE 看到的应该是"这条命令会做什么"。
- Cursor、Claude Code 的交互已经验证了：`/` 弹命令、`@` 弹引用、模糊匹配。

## 决策

### 风险等级内部化

- 审批卡片 UI **不显示** `R0/R1/R2/R3` 文字标签，改用：
  - 颜色（绿 / 蓝 / 橙 / 红）作为背景或边框。
  - 图标（勾 / 点 / 三角 / 禁止）。
  - 人话一句描述，格式："**将 <动作>**，<后果简述>"。
- R0 **不弹窗**，只在时间线写一行小字。
- R1 用 **inline 轻量确认**：时间线中 Approve 按钮一个回车就过。
- R2 用 **阻塞对话框**：列出命令、影响、设备、必须显式点 "确认 <动作>"。
- R3 **直接报错**，提示 FAE 自己在终端里输入。
- 文字标签只出现在：审计日志、配置文件、Hook payload、调试面板（`Ctrl+Shift+P → Toggle debug info`）。

### 命令面板

- **`/`**：命令模糊搜索。内置命令：`/skill <name>`、`/model <name>`、`/connect uart|ssh`、`/stop`、`/approve`、`/memory`、`/export`、`/new chat`、`/clear`。
- **`@`**：引用选择器。候选：当前终端选区、最近 N 行输出、某次 AI 动作、Skill 产物、`host_probe` 结果、白名单内文件、个人记忆库条目。
- 面板出现在输入框上方，Fuzzy 匹配。
- 快捷键：`Ctrl+K` 唤起全局搜索（跨所有设备、Skill、记忆）。`Ctrl+Shift+P` 命令面板但带调试命令。

### 终端选中即问 AI

- 选中后终端上方浮出 **问 AI / 复制 / 加到对话** 三按钮。
- 问 AI：把选区作为引用卡片插入对话输入框，光标落到输入框末尾。
- 加到对话：只插入引用，不清空现有输入。
- 快捷键：`Ctrl+Shift+A`（问 AI）、`Ctrl+Shift+Q`（加到对话）。

### 时间线事件按钮

- 每条动作卡片悬停时右侧出现图标按钮：
  - 复制命令、复制输出、下载事件 JSON、粘贴到终端（不执行）、重新执行、跳转到源文件（Skill 条目）。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 隐藏风险标签 + 高级模式切换 | 覆盖进阶 FAE | 两套 UI 维护成本高，大部分 FAE 用不到高级模式 | 未采用，不做高级模式 |
| 完全隐藏（本决策） | UI 简单清晰 | 调试时看不到 R 值 | 采用，配 `Ctrl+Shift+P` 调试面板找回 |
| 全暴露 R0-R3 | 逻辑直白 | 增加 FAE 认知负担 | 未采用 |

## 后果

- 新增工程项：DESIGN.md §3.6 扩展、F-UI-01（命令面板）、F-UI-02（事件按钮）。
- §3.2 审批卡片样式改为颜色 + 图标 + 人话。
- 旧审批卡片里的 "R2 高风险" 文字标签全部去掉。

## 可逆性

增加风险字样只需改审批卡片组件，不影响后端。

## 验证

- 视觉：三种主题下 R0-R3 对比度和图标清晰度（AC-24 已覆盖对比度）。
- 可用性：盲测 FAE 能否从卡片正确识别风险（目标：10/10 识别 R2 不可预批准）。
- AC-24。

## 关联

DESIGN.md §3.2、§3.6、§4.8.2。ADR-0005、ADR-0017、ADR-0019。
