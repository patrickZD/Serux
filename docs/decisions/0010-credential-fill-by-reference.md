---
id: ARC-ADR-010
title: ADR-0010 凭据由 Serux 代填，AI 只持有凭据引用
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

# ADR-0010 凭据由 Serux 代填，AI 只持有凭据引用

## 状态

`proposed`，2026-11-09。"口令不进入 AI 上下文"来自维护者的 PRD 草稿，代填机制为本 ADR 的提议。

## 上下文与驱动因素

- 目标重启后串口需要登录，`sudo` 需要口令。全靠 FAE 手动输入时，AI 无法完成"重启后检查"这类流程。
- 口令进入模型上下文，就等于发给了模型端点，并可能出现在日志中。

## 决策

- AI 用 `cred://<device_id>/<name>` 引用凭据，只看到引用和显示名。
- Serux 在两种情况下代填：串口控制台状态为 `credential_prompt` 或 `login_prompt`，且提示出现在 `login` 动作或 sudo 动作的执行窗口内。SSH exec 下 `sudo -S` 的提示标记出现在 stderr。
- 其他时候出现口令提示，由 FAE 在安全输入框中输入或手动输入，Serux 不自动代填。
- 凭据以 `WriteBytes::Secret` 写入，会话记录只留 `secret_redacted` 标记。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 按引用代填 | AI 能完成登录流程。口令不出 T1 | 提示识别错误时可能把口令发进错误上下文 | 提议采用，用执行窗口限制代填时机 |
| AI 直接输入口令 | 实现简单 | 口令进入模型上下文 | 未采用 |
| 始终由 FAE 手动输入 | 最安全 | AI 流程在登录处中断 | 作为兜底 |
| 在目标上配置免密 sudo | 无需代填 | 修改客户设备配置 | 未采用 |

## 后果

- 代填只在 AI 动作的执行窗口内发生，可降低把口令误发给打印了 "Password:" 的其他程序的风险。
- 依赖系统凭据存储。Linux 上 Secret Service 不可用时退化为每次输入（DESIGN.md §4.12）。
- 认证失败不重试，不尝试其他凭据（F-CRED-03）。

## 可逆性

代填逻辑集中在 `serux-console`，可收紧为每次都弹框确认。

## 验证

AC-04 金丝雀凭据测试。提示误识别的反例回放（程序输出中含 "Password:"）。检查状态：待验证。

## 关联

DESIGN.md §2.8、§4.7.1、§4.12、RL-03。ADR-0008。
