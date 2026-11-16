---
id: ARC-ADR-023
title: ADR-0023 Hook 扩展点（五个事件，可阻止或升级）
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

# ADR-0023 Hook 扩展点（五个事件，可阻止或升级）

## 状态

`proposed`，2026-11-15。维护者确认需要 Hooks 机制，本 ADR 确定事件点和边界。

## 上下文

- 排查流程中会有团队策略（例如"客户 X 禁止 reboot"、"R2 批准后同步通知钉钉"）。写死在代码里不够，写进规则又不够表达。Claude Code 的 PreToolUse/PostToolUse/UserPromptSubmit/Stop 是现成的模式。
- 任意脚本挂进主循环会动到 RL-01 和 RL-05，需要严格约束。

## 决策

在五个事件点开放 hook，其它事件只做只读通知。

| 事件 | 触发时机 | 可返回的动作 |
|---|---|---|
| `user_input.submitted` | FAE 刚按 Enter | `allow` / `block(reason)` / `append(text)` |
| `action.proposed` | AI 刚生成一个工具调用 | `allow` / `block(reason)` / `escalate(risk)`（只能升不能降） |
| `action.started` | 权限通过，字节即将发出 | `allow`（继续发送） / `block(reason)`（紧急停） |
| `action.finished` | 命令结束（成功、失败、超时、取消） | `continue`（通知用，不改状态） |
| `stop` | FAE 点停止，或 Agent 终止 | `continue` |

规则：

- Hook 配置在 `<CONFIG_DIR>/hooks.yaml`，每条含 `event`、`matcher`（匹配动作名或类型）、`command`（可执行文件路径）、`timeout_ms`、`owner`、`source_hash`。
- `command` 从 safelist 挑，不可执行任意脚本。首次加载时 FAE 显式确认，确认后记录 source_hash，源文件变更需要重新确认。
- stdin 收事件 JSON，stdout 返回 JSON 响应，exit 0 放行，非 0 阻止。stdout 可返回 `{"action": "escalate", "new_risk": "R2", "reason": "..."}` 升级。
- Hook 调用总耗时超过 `action.proposed` 300 ms、其他事件 1 s 时自动按超时处理。阻塞型事件超时按 `block(timeout)` 处理。
- 组织策略通过团队目录下发 `org-hooks.yaml`，优先级高于本地。

RL-21：Hook 只能升风险不能降。Hook 返回 `escalate` 结果经权限引擎重新判定，升到的风险不能低于本地分类器给出的值。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 五事件点 + safelist 命令（本决策） | 可审计，诱导文本无法替换 hook | 加 hook 要走配置 | 采用 |
| 任意脚本 hook（Claude Code 模式） | 灵活 | FAE 本机沙箱缺失，脚本漏洞风险大 | 未采用 |
| 只做"策略规则"不做 hook | 最简单 | 表达不出"通知钉钉"这类副作用 | 未采用 |

## 后果

- 新增工程项：DESIGN.md §4.9.9、F-AI-15、RL-21、AC-27。
- Hook 运行时的沙箱与 `host_shell` 共用 Job Object / cgroup 配置。
- Hook 的 stdout 内容不作为 AI 上下文（避免二次诱导）。

## 可逆性

事件点可以追加，不要删除已发布事件点以免破坏现有 hook。

## 验证

- 单元：五个事件的 payload schema、超时处理、exit code 到动作的映射。
- 回放：配置一个 `escalate` hook，验证 R1 升到 R2 后弹审批。
- AC-27。

## 关联

DESIGN.md §4.9.9、F-AI-15、RL-21。ADR-0022、ADR-0024、ADR-0027。
