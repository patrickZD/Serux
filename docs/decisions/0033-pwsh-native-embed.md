---
id: ARC-ADR-033
title: ADR-0033 PowerShell 用原生 PTY 嵌入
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

# ADR-0033 PowerShell 用原生 PTY 嵌入

## 状态

`proposed`，2026-11-16。修订 ADR-0021 中关于本机终端的实现细节。

## 上下文

- 首版 mockup 为 PowerShell 本机终端做了一个底部"命令输入条"，视觉上和远端终端分开。实际用起来问题多：历史命令 `↑↓` 不能上翻、Tab 补全不生效、`Ctrl+C` 中断不工作、多行脚本体验差。
- 这些能力 PowerShell 自己都有，走原生 PTY 直接暴露就可以，不必再自制一层。
- 自制输入条诱导我们在前端重新实现一遍 readline 行为，容易做漏做错。

## 决策

**PowerShell 本机终端不自制输入条，全交给原生 PTY**：

### Windows

用 **ConPTY**（`CreatePseudoConsole`），这是 Windows 10 1809+ 的标准做法，和 Windows Terminal、VS Code 用同一套机制。

### Ubuntu / Linux

用 `unix-pty`（`forkpty` + `openpty`），和 xterm.js 搭配是标准做法。

### 前端

xterm.js 直接接 PTY 字节流。底部没有独立的 `pedit` 输入框。光标 / 输入 / 历史 / 补全全部由 PowerShell 或 bash 自己处理。

### UI 保留的东西

- 头部状态条：shell 名、pid、UTF-8、上一条命令的退出码和时间。这些来自 Serux 对 PTY 的旁路观察（通过 shell integration escape sequences，参照 Windows Terminal 的 `OSC 133`），不需要 shell 配合也能大致判断，有配合更准。
- 右键菜单：复制、粘贴、清屏、打开所在目录。
- 选中文字弹"问 AI / 发送到对话 / 复制"，和远端终端一致。

### 不包含

- 不做字符级重写、字符替换、命令预检。PowerShell 的输入对 AI 侧不可见；只有命令**执行后**的输出和退出码进入会话上下文（走标准的 host-shell 事件通道）。
- 不代理 `Ctrl+C` / `Ctrl+Break`；这些直接给 PTY。
- 不做自己的 prompt 识别逻辑；shell integration 有则读，无则不显示退出码。

### 和 `host_shell` 的边界

- 本机终端 tab（本 ADR）是**人工交互**通道。AI 不能在这里"键入"命令。
- `host_shell`（ADR-0022）是 **AI 驱动**通道，走 safelist 和参数 schema，结果进会话上下文。
- 两者共享审计格式但来源字段不同（`source=human-pty` vs `source=ai-tool`）。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 保留自制输入条，Readline 自己实现 | UI 一致可控 | 复刻 bash/pwsh 行为，长期维护成本大 | 未采用 |
| 启动一个 xterm.js 连到 ConPTY（本决策） | 零 Readline 工作，行为和原生一致 | 无法预处理用户输入 | 采用 |
| 外挂 Windows Terminal 窗口 | 零工作量 | 跳出 Serux 外壳，和"统一外壳"（ADR-0028）冲突 | 未采用 |
| 只做只读的日志跟随 | 安全 | FAE 需要真正输入命令 | 未采用 |

## 后果

- `serux-transport` 新增 `PtyLink` 实现，Windows 走 ConPTY，Linux 走 `nix::pty`。接口和已有 `ByteLink` 对齐——这是 ADR-0021 的终端 tab 复用点。
- 前端 `<PwshPane>` 组件简化为 xterm.js + 头状态条，不再有 `.pfoot / .pedit`。
- 底部状态条读 `OSC 133` 行标记。没有标记时退出码位显示 `--`。
- 审计：`source=human-pty`，字节内容按 §4.11 脱敏（凭据），命令**不入 AI 上下文**除非用户显式"发送到对话"。
- 新增 AC-36：本机终端里 `Ctrl+C` 中断生效；`↑` 恢复上一条命令。
- 新增 AC-37：本机终端里执行 `echo $env:MY_SECRET`，审计里的字节按脱敏规则替换为 `<REDACTED>` 或原值（依据 §4.11 是否命中凭据模式）。

## 可逆性

本决策只是 UI 简化，不改数据接口。如果未来发现需要预处理（例如危险命令预检），可以在 `PtyLink` 上游加过滤层，不必推翻本 ADR。

## 验证

- 单元：ConPTY 读写、UTF-8 处理、窗口 resize。
- 实机：Windows 11 + PowerShell 7.4，Ubuntu 24.04 + bash，各跑一轮：`↑↓` 历史、Tab 补全、`Ctrl+C` 中断、`Resize-Window`。
- 对照：和 Windows Terminal 做并排对比，输入 / 输出行为一致。

## 关联

DESIGN.md §4.17（本机终端 tab）。
[[host-terminal-tab]]（ADR-0021 的实现细节修订）、[[host-shell-exec]]（AI 执行通道，另一条路）。
