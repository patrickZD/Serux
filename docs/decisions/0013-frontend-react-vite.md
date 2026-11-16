---
id: ARC-ADR-013
title: ADR-0013 前端采用 React + Vite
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

# ADR-0013 前端采用 React + Vite

## 状态

`proposed`，2026-11-09。

## 上下文与驱动因素

- 界面以卡片、列表、对话流为主，状态较多：审批卡片、动作卡片、引用卡片、连接状态。
- 终端字节流量大，不能经过框架的状态更新。
- 依赖要少，许可证受 ADR-0003 约束。

## 决策

前端使用 React + TypeScript（strict）+ Vite。xterm.js 实例在 React 之外管理，终端字节直接写入 xterm.js，不进入 React state。组件库、状态管理库暂不引入，需要时单独申请。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| React + Vite | 生态最大。资料和 AI 辅助最充分 | 运行时比 Svelte、Solid 重 | 提议采用 |
| Svelte | 产物小 | 生态较小 | 未采用 |
| SolidJS | 细粒度更新，性能好 | 生态较小 | 未采用 |
| 原生 TypeScript | 无框架依赖 | 卡片和对话界面手工维护成本高 | 未采用 |

## 后果

- 终端性能不受 React 重渲染影响。
- AI 回复的 Markdown 渲染需选一个禁用原始 HTML 的库，单独审批（RL-15）。

## 可逆性

后端通过 IPC 与前端解耦，更换前端框架不影响 Rust 部分。

## 验证

与 ADR-0001 的终端性能验证一起进行。检查状态：待验证。

## 关联

DESIGN.md §4.14、RL-15。ADR-0001、ADR-0003。
