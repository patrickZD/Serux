---
id: ARC-ADR-028
title: ADR-0028 自绘标题栏与窗口外壳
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

# ADR-0028 自绘标题栏与窗口外壳

## 状态

`proposed`，2026-11-15。维护者评审意见：软件要有正常的顶部标题栏。窗口四边可以拖拽缩放。侧栏可以折叠。

## 决策

### 自绘标题栏

Tauri 2 `decorations: false`。标题栏由前端自绘，从左到右：

1. App logo + 名称
2. 菜单栏：文件、编辑、视图、会话、设备、工具、帮助（v0.1，AI 和 Skills 随功能上线再加）
3. 中间留白（`-webkit-app-region: drag` 可拖动）
4. 全局搜索（`Ctrl+K`）
5. 窗口按钮：最小化 / 最大化 / 关闭

菜单结构与功能的详细清单见 DESIGN.md §3.1.1。

### 窗口拖拽缩放

- 四边各 4px 透明命中区，光标自动变 resize 光标。
- 四角 8×8 命中区，支持 nwse / nesw resize。
- 窗口最小尺寸：720×640（2026-11-17 由 960×640 下调，使 ADR-0035 的 760 折点和 AC-41 可验证）。

### 侧栏折叠

- 左右两栏分别有折叠按钮，位于各自标题栏的右侧。
- 折叠状态：宽度收到 48px，显示 icon rail：当前栏的主要入口图标竖排，悬停弹出子面板。
- 快捷键：`Ctrl+B`（左）、`Ctrl+Alt+B`（右）。
- 响应式：窗口宽度 < 1100 自动折叠右栏。< 800 双栏都折叠。

### 窗口阴影

- 用 CSS `box-shadow` 伪造外边框阴影，和 VSCode 一致。
- 深色主题阴影 `0 8px 40px rgba(0,0,0,.35)`，浅色主题 `0 4px 20px rgba(0,0,0,.08)`。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 自绘（本决策） | 跨平台外观一致 | 要自己处理拖拽 | 采用 |
| 保留系统边框 | 实现最简 | Ubuntu 和 Windows 外观不一致 | 未采用 |
| 只在 Windows 自绘 | 本平台一致 | Ubuntu 用户外观差 | 未采用 |

## 后果

- 新增工程项：DESIGN.md §3.1 扩展、§4.14、F-UI-03。

## 可逆性

切回系统边框只需关 `decorations: false`。

## 验证

- 视觉：Windows 10/11、Ubuntu 22.04/24.04 上截图比对。
- 可用性：四边拖拽、折叠、快捷键。

## 关联

DESIGN.md §3.1、§4.14。ADR-0019、ADR-0027。
