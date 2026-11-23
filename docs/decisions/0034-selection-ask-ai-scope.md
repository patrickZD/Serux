---
id: ARC-ADR-034
title: ADR-0034 选中即问 AI 的作用范围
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

# ADR-0034 选中即问 AI 的作用范围

## 状态

`proposed`，2026-11-16。修订 ADR-0027 "终端选中即问 AI" 一节的按钮命名和快捷键。

## 上下文

- 原型里"选中弹出三个按钮"先后出现在串口终端、AI 侧栏输入框和 PowerShell 终端上。维护者评审意见：输入框不需要，本机 PowerShell 终端需要。
- 侧栏输入框里的文字本来就是用户要发给 AI 的内容。在这里选中再点"问 AI"等于把草稿转一圈又送回去，没有新信息。
- 本机终端（ADR-0033）是联调里另一半事实的来源：`Test-NetConnection` 失败、`arp -a` 缺条目、`ipconfig` 网关不对，这些都需要和板子输出放在一起问。
- ADR-0027 用的按钮名是"问 AI / 复制 / 加到对话"，快捷键是 `Ctrl+Shift+A` / `Ctrl+Shift+Q`；ADR-0032 的键位表用的是 `Ctrl+I` / `Ctrl+L`。两处不一致，需要定一个。

## 决策

### 哪里有

| 区域 | 选中后弹按钮 | 说明 |
|---|---|---|
| 串口终端 | 是 | |
| SSH 终端 | 是 | |
| 本机终端（PowerShell、cmd、bash、WSL） | 是 | 选区进入模型请求前按 §4.11 脱敏（RL-08），审计 `source=human-pty` |
| 时间线事件的命令行和输出 | 是 | |
| AI 侧栏输入框 | 否 | 草稿本来就要发给 AI |
| AI 消息、问题确认卡片、审批卡片 | 否 | 内容已在会话上下文里。需要引用某条消息时，后续单独设计"引用回复" |
| 设置面板等其他界面 | 否 | |

### 三个按钮

| 按钮 | 行为 |
|---|---|
| 问 AI | 在选中行下方原地展开内联对话，选区作为引用卡片放在顶部。内联对话可以切换模型，可以追问，可以一键转到侧栏 |
| 发送到对话 | 把选区作为引用卡片插入当前侧栏会话的输入框，不发送，不清空已有草稿 |
| 复制 | 复制选区原文到剪贴板 |

引用卡片记录来源：连接 ID（如 `COM5`、`Local pwsh`）、行号范围、首行时间戳。

### 浮层位置

- 默认在选区末尾右侧同一行显示，不推动下面的终端行。
- 右侧空间不够时翻到选区上方。
- 选区取消、终端滚动、按 `Esc` 时浮层消失。

### 快捷键

沿用 ADR-0032 的键位，替换 ADR-0027 的写法：

| 命令 | 键位 | 作用域 |
|---|---|---|
| `ai.ask_on_selection` | `Ctrl+I` | terminal、pwsh、timeline |
| `ai.send_to_chat` | `Ctrl+L` | terminal、pwsh、timeline |

`Ctrl+I`、`Ctrl+L` 在终端里没有选区时原样发给终端（`Ctrl+L` 在 bash 里是清屏），只有存在选区时才被 Serux 截获。

### 选区上限

单次引用最多 200 行（2026-11-23 修订，原写“400 行或 32 KB，超出截断并标注”）。选区超过 200 行时不生成引用卡片，提示“选区超过 200 行，请缩小范围后再引用”，由用户缩小选区。不截断的原因：引用卡片只保存（设备、连接、起始行、行数），内容由后端从会话记录按这个范围读取，读取接口 `record_window` 一次最多 200 行；截断后卡片上写的行数和模型实际看到的不一致，比让用户重选更容易误导。AI 需要更多内容时调用 `read_terminal` 按范围读取。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 所有可选文字都弹按钮 | 一致 | 输入框、消息里出现无意义的入口，干扰正常复制 | 未采用 |
| 只在远端终端弹 | 改动小 | 本机联调那一半事实要手动复制粘贴 | 未采用 |
| 终端输出类区域都弹（本决策） | 覆盖排查需要的事实来源 | 本机终端选区要多走一次脱敏 | 采用 |

## 后果

- 前端 `<SelectionPopover>` 挂在 xterm.js 实例和时间线事件组件上，不挂在侧栏输入框和消息组件上。
- `ai.ask_on_selection`、`ai.send_to_chat` 的 `when` 子句改为 `focus:terminal || focus:pwsh || focus:timeline` 且 `has_selection`（ADR-0032）。
- 本机终端的选区只在用户点按钮或按快捷键后进入 AI 上下文，与 RL-26 一致。
- 新增 AC-38：在 PowerShell 终端选中 `TcpTestSucceeded : False` 后点"问 AI"，内联对话出现在该行下方，引用卡片来源为 `Local pwsh`；同一操作在侧栏输入框中不出现浮层。
- 新增 AC-39：无选区时在 bash 终端按 `Ctrl+L` 清屏正常；有选区时按 `Ctrl+L` 引用卡片插入侧栏输入框，终端不清屏。

## 可逆性

浮层挂载点是组件级开关。要在输入框恢复，只需给对应组件挂上 `<SelectionPopover>`，不涉及数据格式。

## 验证

- 单元：`has_selection` 条件下键位分派；选区超过 200 行时拒绝并提示。
- 模拟：PowerShell 选区含合成凭据，进入模型请求前被替换（§4.11）。
- 实机：Windows 11 PowerShell 7.4、Ubuntu 24.04 bash 上验证 `Ctrl+L` 有无选区两种行为。

## 关联

DESIGN.md §3.6、§4.11、§4.17。ADR-0027（被修订一节）、ADR-0032、ADR-0033。RL-08、RL-26。

## 版本

v0.2 只实现“发送到对话”和“复制”，以及“问 AI”打开侧栏并放入引用卡片。在选中行下方原地展开的内联对话后移到 v0.3（2026-11-21，spec v0.2 Q3）。原型图 5 画的是完整形态。
