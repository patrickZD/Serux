---
id: ARC-ADR-031
title: ADR-0031 侧栏多并发 AI 会话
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

# ADR-0031 侧栏多并发 AI 会话

## 状态

`proposed`，2026-11-16。参考 Cursor Agents Window 的多 Agent 列表。

## 上下文

- 现场排查里一个 FAE 会同时追多条线索：一个会话在跑 BSP 固件升级（几分钟级），一个会话分析内核 panic 的日志，一个会话继续看以太网为什么 100% 丢包。单会话串行等待不现实。
- Claude Code 的会话切换要走 CLI 进程，Cursor 用 Agents Window 的 tab 切换，后者更贴合 Serux 的 GUI 形态。
- 侧栏目前只承载一条对话，被独占后用户要么丢上下文新开窗口，要么放弃并发。

## 决策

侧栏顶部增加一行 `chat-tabs`，每个 tab 是一条独立的 AI 会话。

### 会话互斥性

- 每条会话独立持有模型选择、对话历史、Checkpoint 历史、未提交的草稿、引用池。
- 共享：设备连接、writer lease（§4.6.5）、审计、记忆。单条会话发到设备的字节仍走统一的 `policy + Approved<_>`（RL-01）。
- 并发上限：默认 8 条活跃会话，第 9 条会提示归档一条。活跃定义：有未读事件或在运行工具调用。

### Tab 状态可视

每个 tab 显示一个状态圆点：

| 圆点 | 含义 |
|---|---|
| 灰 | 空闲 |
| 蓝脉动 | 有工具调用在执行或模型在流式输出 |
| 绿 | 刚完成，还未被用户查看 |
| 橙 | 卡在"问题确认"等用户回答 |
| 红 | 上一次动作失败或被拒绝 |

tab 文字是会话标题——模型第一次回复后由模型自取一句话，用户可改。关闭用 `×`，带二次确认（这条会话有未保存草稿时）。

### 写入权与接管

- 多条会话里只有一条持有某条设备连接的 writer lease。其他会话要发字节时会在 UI 上看到"该连接当前写入权在会话 X"，一键申请接管。
- 接管动作本身是 R2，走 ask；FAE 本人手动接管不需要（§4.6.5）。

### 快捷键

- `Ctrl+N` 新建会话（在当前侧栏新建一条 tab）。
- `Ctrl+Tab` / `Ctrl+Shift+Tab` 在侧栏 tab 间切换。
- `Ctrl+W` 关闭当前 tab（和终端 tab 的 `Ctrl+W` 是同一键位，由焦点上下文分派，不冲突）。
- `Ctrl+Shift+H` 打开"所有会话历史"抽屉——包含已归档的会话。

### 存储

每条会话是 `<CONFIG_DIR>/sessions/<session-id>/chats/<chat-id>/`。归档不删，只在 UI 隐藏。单个设备会话（session）下的所有 chat 共享设备连接、audit、memory 命名空间。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 单会话，用历史抽屉切换 | 简单 | 真并发做不到，每次切换丢思路 | 未采用 |
| 一个 AI 窗口对应一个浮动窗 | 和 Cursor Agents Window 一致 | 多窗口管理成本高，和自绘标题栏 ADR-0028 冲突 | 未采用 |
| 侧栏内多 tab（本决策） | 视觉连续，和终端 tab 对称 | 并发工具调用要调度 | 采用 |

## 后果

- `serux-agent` 支持多个 `AgentSession` 实例并发跑，每个有独立 token budget 账本。
- 共享资源（writer lease、设备连接、audit）通过 `serux-console` 的调度器序列化。
- UI 组件 `<ChatTabs>` + `<ChatPane>`，tab 状态由 session 事件总线驱动。
- 新增 AC-32：三条并发会话各自发起工具调用，审计里每条带正确 `chat_id`，互不串。
- 新增 AC-33：会话 A 持 writer lease 时，会话 B 发字节被阻止；B 申请接管，A 看到接管提示并让渡。

## 可逆性

单会话模式可通过 `ui.sidebar.multi_chat = false` 关闭，回到单 tab。数据不会丢失。

## 验证

- 单元：`AgentSession` 实例间状态隔离；`SessionBus` 事件按 chat_id 过滤。
- 模拟：双会话并发向同一连接发字节，lease 调度器拒绝第二条。
- 实机：三条会话各自运行 30 分钟混合工作，内存增长 < 150 MB（工程目标）。

## 关联

DESIGN.md §4.6（设备会话模型）、§4.6.5（writer lease）、§4.10（会话存储）、§4.17（侧栏）。
[[writer-lease-and-takeover]]、[[checkpoint-rollback]]、[[title-bar-and-window-chrome]]。
