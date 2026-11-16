---
id: ARC-ADR-008
title: ADR-0008 SSH 使用 russh，AI 命令走独立 exec channel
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

# ADR-0008 SSH 使用 russh，AI 命令走独立 exec channel

## 状态

`proposed`，2026-11-09。"AI 用独立通道执行"来自维护者的 PRD 草稿，库的选择为本 ADR 的提议。

## 上下文与驱动因素

- AI 命令需要准确的退出码、分开的 stdout 和 stderr、超时控制。
- AI 执行时不能干扰 FAE 正在用的交互终端。
- 主机密钥校验、认证方式要在 Serux 内统一处理和呈现。
- 依赖许可证受 ADR-0003 约束。

## 决策

- SSH 客户端使用 `russh`（纯 Rust、异步，许可证在引入时按 ADR-0003 复核）。
- FAE 交互终端用 PTY channel。
- AI 命令默认每个动作开一个 exec channel，不分配 PTY。AI 需要交互式环境时显式选择 `channel: terminal`，此时与 FAE 共用 PTY 并受写入权约束（ADR-0011）。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| `russh` + exec channel | 无 C 依赖。channel 粒度可控。异步 | 成熟度不如 OpenSSH。Windows 上 ssh-agent 支持待确认 | 提议采用 |
| `ssh2` crate（libssh2） | 成熟 | C 依赖，Linux 上依赖 OpenSSL。阻塞 API | 未采用 |
| 调用系统 `ssh` 程序 | 兼容用户已有配置 | 各平台可用性不一。需要解析提示。主机密钥交互不受控 | 未采用 |
| AI 在 FAE 的 PTY 里输入 | 与 FAE 共享工作目录和环境 | 无退出码。干扰 FAE。与串口同样需要哨兵 | 仅作为可选通道 |

## 后果

- exec channel 与 PTY 是不同的远端会话，工作目录和环境变量不共享，系统提示词需要说明。
- 不分配 PTY 时，关闭 channel 不一定能结束远端进程。超时结果注明"远端进程可能仍在运行"。
- `sudo` 通过 `-S` 从 stdin 读口令，由 Serux 代填（ADR-0010）。
- 风险：russh 与某些 SSH 服务端或密钥类型不兼容。缓解：测试矩阵覆盖 OpenSSH 和 Dropbear，实机验证。

## 可逆性

SSH 实现封装在 `serux-transport` 内，更换库不影响上层。

## 验证

进程内 russh 测试服务器、容器内 OpenSSH、Thor 实机。覆盖密码、公钥、keyboard-interactive、主机密钥变化、断线（AC-11、AC-05）。检查状态：待验证。

## 关联

DESIGN.md §2.3、§4.4、§4.7.1、RL-07。ADR-0003、ADR-0010、ADR-0011。
