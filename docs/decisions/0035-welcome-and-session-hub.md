---
id: ARC-ADR-035
title: ADR-0035 首次启动欢迎屏与会话工具条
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

# ADR-0035 首次启动欢迎屏与会话工具条

## 状态

`proposed`，2026-11-16。

## 上下文

- 原型里打开 Serux 直接进入三栏工作区，但初次启动时左侧设备列表为空、中间终端空白、右侧没有会话，页面没有告诉用户下一步做什么。
- MobaXterm 的 Session 中心（顶部 "Session / Servers / Tools / Sessions / Split / MultiExec" 工具条 + 弹出式会话类型选择）是 FAE 熟悉的交互：新建哪种会话、从哪里恢复、最近连过什么，在一个屏幕上能看完。
- "设置、Skills、AI 面板"这些入口原来只能通过菜单栏点进去，新用户要翻一遍菜单才能知道这软件能干什么。

## 决策

### Welcome 屏

路径：`#welcome`，首次启动、`startup.show_welcome = true` 时，或当所有会话都关闭后自动显示。

组成从上到下：

1. Hero：App logo + 版本 + 一句话定位。
2. 四块 `qcard` 快速入口：新建串口会话、新建 SSH 会话、打开本机终端、恢复上次会话。恢复卡片显示上次会话的设备名和时间，点击打开。
3. 双栏：
   - 左 "最近会话"：最多 5 条，带连接类型彩标（COM 蓝、SSH 绿、PWSH 紫）和最后使用时间。点击直接打开。
   - 右 "上手指引"：4 条，分别讲模型端点、Skill 根目录、权限分层、关键快捷键。每条有图标和一句话解释。
4. 底栏：当前权限模式、当前模型端点、Skill 根路径、"启动时跳过本页" 链接。

Welcome 屏不是模态。关闭最后一个会话 tab 会退回 Welcome；在 Welcome 里新建会话后它被替换成三栏工作区。

### Toolstrip 工具条

常驻在标题栏下方，Welcome 屏和主界面都有。按钮从左到右：

| 按钮 | 作用 | 对应命令 |
|---|---|---|
| 新建会话 | 弹会话类型选择（串口 / SSH / 本机终端），类似 MobaXterm | `session.new` |
| 会话 | 打开会话管理器（全部会话、收藏、分组） | `session.manager` |
| 设备 | 打开设备档案列表 | `device.manager` |
| 分屏 | 把当前终端拆成左右或上下 | `terminal.split` |
| 同步输入 | 多个终端并行输入同一条命令（MobaXterm MultiExec） | `terminal.multi_exec` |
| 录制 | 开始 / 停止日志录制 | `log.record` |
| 导入 / 导出 | 会话 / Skill / 记忆的 bundle | `bundle.io` |
| Skills | Skill 管理面板 | `skills.open` |
| AI | 打开 / 关闭 AI 侧栏 | `ai.toggle_sidebar`（ADR-0032） |

右端是搜索框。Welcome 屏下搜索最近会话；主界面下显示"当前：<设备名·连接>"。

Toolstrip 按窗口宽度收缩：
- 宽度 < 1200 隐藏文字标签，只留 22×22 图标。
- 宽度 < 760 把超出项挤进 `⋯` overflow 菜单。

### 菜单栏精简

把 "AI" 和 "Skills" 两项从菜单栏去掉。它们现在挂在 toolstrip 上，重复出现在菜单里是干扰。菜单栏剩：文件、编辑、视图、会话、设备、工具、帮助。

### v0.1 范围（2026-11-17 修订）

v0.1 没有 AI 和本机终端。快速入口只有三块，上手指引和底栏不含 AI 项，工具条不含分屏、同步输入、会话管理器、Skills、AI。逐项对照见 DESIGN.md §3.7。AC-41 的折叠对象相应改为"录制、导入 / 导出"。

### 不包括

- Welcome 屏不是 Dashboard。不显示设备运行状态、告警、使用统计。这些放会话管理器里。
- 不在 Welcome 屏嵌入 AI 对话入口。首次启动前模型端点很可能没配，直接显示 AI 会推一个空对话。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 不做 Welcome，第一个会话向导 | 简单 | 首次体验仍然空白 | 未采用 |
| 向导式多步 | 引导明确 | 对老用户是阻塞 | 未采用 |
| Welcome 屏 + 工具条（本决策） | 老用户不被挡，新用户看得到入口 | 实现工作量多一块 | 采用 |
| 把工具条做成浮动面板 | 可拖动 | 位置不固定，菜单级入口漂移 | 未采用 |

## 后果

- 新增前端组件 `<Welcome>` 和 `<Toolstrip>`，分别挂在 window 根节点和标题栏下。
- 新增配置项 `startup.show_welcome`（默认 `true`）。
- 菜单栏 `AI` / `Skills` 条目移除；相应 F-UI-02 更新（§3.1 待追加）。
- 新增 AC-40：首次启动显示 Welcome；新建一个串口会话后 Welcome 被工作区替换；关闭所有会话后回到 Welcome。
- 新增 AC-41：窗口宽度 760 时 toolstrip 的"录制、导入 / 导出"被折到 overflow 菜单，常用按钮仍可见。

## 可逆性

关闭 Welcome 只需 `startup.show_welcome = false`。toolstrip 的隐藏在视图菜单里有开关，但默认开。

## 验证

- 视觉：Windows 11、Ubuntu 24.04 上 1920×1080 和 1280×720 两种分辨率下的 Welcome 布局。
- 可用性：四张 qcard 点击分别进入正确的新建流程。
- 国际化：中英两套文本的长字符串不溢出 qcard。

## 关联

DESIGN.md §3.1（菜单栏结构）、§3.2（Welcome 屏 — 待追加）、§4.17（工具条）。
ADR-0027（命令面板）、ADR-0028（标题栏）、ADR-0031（多会话）、ADR-0032（快捷键）。
