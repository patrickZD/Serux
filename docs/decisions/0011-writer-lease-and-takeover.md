---
id: ARC-ADR-011
title: ADR-0011 每条连接单一写入者，FAE 可随时接管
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

# ADR-0011 每条连接单一写入者，FAE 可随时接管

## 状态

`proposed`，2026-11-09。"用户随时可以接管"来自维护者的 PRD 草稿，写入权机制为本 ADR 的提议。

## 上下文与驱动因素

- 串口只有一条输入流。AI 和 FAE 同时输入，字节会交错，命令会被破坏。
- FAE 输入了一半的命令，AI 再输入，就会接在后面一起执行。
- FAE 必须能随时收回控制，且不依赖模型是否响应。

## 决策

- 每条连接一个写入权，持有者为 `User`、`AiAction(id)`、`System(reason)` 之一，默认 `User`。
- AI 动作只有在持有者为 `User`、控制台空闲、FAE 最近 `<USER_IDLE_MS>` 毫秒无按键时才能取得写入权。
- AI 持有写入权时，FAE 的按键不发送，界面显示横幅和接管入口，前端收到 `input_rejected` 事件。
- 接管在 `serux-console` 内立即生效，不等待 Agent 循环。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 写入权 + 接管 | 不交错。FAE 始终能收回控制 | FAE 在 AI 执行期间不能随手输入 | 提议采用 |
| 不做仲裁 | 实现最简单 | 命令交错 | 未采用 |
| AI 执行期间锁住 FAE，不提供接管 | 实现简单 | FAE 失去控制 | 未采用 |
| 缓存 FAE 按键，AI 结束后再发 | FAE 输入不丢 | 延迟发送的按键可能落在已变化的上下文中 | 未采用 |

## 后果

- 接管时运行中的动作结果为 `cancelled` 或 `unknown`（DESIGN.md §4.7.4）。
- SSH exec channel 不占用写入权，SSH 场景下 FAE 基本不受影响。

## 可逆性

仲裁逻辑集中在 `serux-console`，可调整取得条件。

## 验证

AC-08：接管延迟测试，在断开模型网络的条件下重复。检查状态：待验证。

## 关联

DESIGN.md §3.3、§4.7.4、RL-05。ADR-0007、ADR-0008。
