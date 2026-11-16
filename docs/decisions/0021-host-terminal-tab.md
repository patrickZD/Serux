---
id: ARC-ADR-021
title: ADR-0021 内嵌本机原生终端作为设备工作区的一类标签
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

# ADR-0021 内嵌本机原生终端作为设备工作区的一类标签

## 状态

`proposed`，2026-11-15。维护者评审提出：希望在 Serux 里能打开 Windows 原生终端。

## 上下文与驱动因素

- 排查双端通信问题时，FAE 经常要在本机开 PowerShell 跑 `ping`、`nslookup`、`tracert`、`ipconfig`、`arp -a`、`netstat`、`ssh` 这些。额外开 Windows Terminal 窗口，等于再多一个前台窗口切换。
- Ubuntu 侧同理：排查时要 bash 跑 `ip`、`ss`、`tcpdump`、`screen`、`minicom`。
- `host_probe` 只覆盖结构化查询（ADR-0018），有意不提供任意 shell。本机终端面向 FAE，不面向 AI，是不同的通道。

## 决策

把"本机终端"作为设备工作区的一类标签，与 COM、SSH 标签并列。实现要点：

- 后端新增一条本机 shell 通道，由 Rust 用 `portable-pty` crate 或等效方式启动子进程，接入 xterm.js。
- Windows 默认启动 `pwsh.exe`（PowerShell 7），缺失时退回 `powershell.exe`，再退回 `cmd.exe`。
- Ubuntu 默认启动 `$SHELL`，常见为 `bash`。
- WSL：Windows 上附加启动项"WSL (<distro>)"，若检测到安装过。
- 本机终端不属于任何设备连接，但显示在当前设备工作区里。为此在数据模型中新增 `LocalShell` 实体，不进入 `Connection` 集合，不参与写入权，不被 AI 工具访问。
- 标签名默认 `Local pwsh` / `Local bash`。FAE 可改。关闭标签即结束子进程。

### 不做什么

- AI 不能通过工具读取或控制本机终端。本机终端是 FAE 自用通道。读取本机信息的 AI 路径是 `host_probe`（RL-18）。
- 本机终端的输入和输出不进入脱敏管线，不进入会话记录。只在前端有回滚缓冲。原因：本机终端的内容是 FAE 的，不是客户设备输出，不应作为 AI 上下文或审计对象。
- 本机终端不参与导出报告。导出报告面向客户设备排查，混入本机 shell 内容会让材料不清晰。
- 本机终端不触发 `writer_lease`、`approval` 流程。
- 本机终端不改变 §4.1 的信任边界：它仍在 T1 内，只不过是 FAE 直接驱动的子进程，与 AI 路径隔离。

### 配置项

- `local_shell.enabled`（默认 `true`）：整体开关。
- `local_shell.custom_programs`：FAE 可追加启动项，例如"WSL Ubuntu-24.04"、"Cygwin bash"。
- 组织策略可把它整体关闭。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 作为设备工作区的标签（本决策） | FAE 不用切窗。标签和 COM、SSH 一致 | 要实现 PTY | 采用 |
| 单独窗口 | 实现简单 | 又多一个前台窗口 | 未采用 |
| 外部调用 Windows Terminal / GNOME Terminal | 零实现成本 | 还是另一个窗口。配置和主题不统一 | 未采用，保留作为降级方案 |
| 把本机终端作为 `Connection`，纳入写入权和审计 | 数据模型统一 | AI 可能通过工具操作到 FAE 的本机 shell，和 `host_probe` 的保守设计冲突 | 未采用 |
| AI 能读本机终端 | 排查更顺 | 本机 shell 的内容不脱敏、不审计。AI 读了会把 FAE 的个人操作送到模型端点 | 未采用 |

## 后果

- 新增工程项见 DESIGN.md F-TERM-05、§4.17 本机终端通道、RL-20。
- Windows 下 `portable-pty` 使用 ConPTY API，需要 Windows 10 1809 及以上。目标平台满足。
- Ubuntu 下 PTY 走 `openpty`，常规可用。
- 本机终端的字体、主题复用 xterm.js 主题（§4.16 变量）。
- 风险：`pwsh.exe` 不在 PATH 时首次使用体验差。缓解：首次打开时显示下载 PowerShell 的说明链接，同时直接可用 `powershell.exe` 或 `cmd.exe`。
- 本机终端与 Claude Code、Codex 共用 `~/.claude/skills/` 这类目录的情况不冲突：Serux 的 Skill 走 `serux-agent`，本机终端只负责 FAE 自己的命令。

## 可逆性

本机终端封装在 `serux-term-local`（新 crate 或 `serux-term` 的子模块）。取消时去掉工作区的标签入口，PTY 代码不影响其他模块。

## 验证

- 单元：PTY 读写、窗口尺寸事件、关闭标签正确回收子进程。
- 兼容：Windows 10/11、Ubuntu 22.04/24.04 上默认 shell 启动。
- 隔离：AI 工具列表中无法枚举 LocalShell。审计日志中没有本机终端的输入输出。
- 检查状态：待验证。

## 关联

DESIGN.md §4.1、§4.17、F-TERM-05、RL-20。ADR-0001、ADR-0018。
