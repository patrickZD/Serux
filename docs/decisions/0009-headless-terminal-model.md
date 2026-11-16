---
id: ARC-ADR-009
title: ADR-0009 后端维护无头终端模型供 AI 读屏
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

# ADR-0009 后端维护无头终端模型供 AI 读屏

## 状态

`proposed`，2026-11-09。

## 上下文与驱动因素

- AI 需要理解全屏界面（UEFI 设置菜单、menuconfig）和被 `\r` 反复覆盖的进度行，只看去掉转义序列的字节流做不到。
- 控制台状态机需要知道是否进入备用屏幕、光标在哪一行。
- AI 和状态机不能依赖前端在线（RL-06）。

## 决策

后端用一个无头终端仿真库接收与 xterm.js 相同的字节，维护屏幕网格。AI 的 `read_terminal(view=screen)` 和状态机都从这里读取。候选库为 `alacritty_terminal`（Apache-2.0）和 `vt100`（MIT），在技术验证中二选一，引入前按 ADR-0003 复核许可证。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 后端无头终端模型 | 不依赖前端。状态机和 AI 用同一数据 | 字节被解析两次。与 xterm.js 在边缘情况下可能不一致 | 提议采用 |
| 只用去除转义的字节流 | 实现简单 | 无法理解全屏界面和覆盖行 | 只作为行日志使用 |
| 从 xterm.js 序列化屏幕 | 与 FAE 所见完全一致 | AI 依赖前端在线。每次读取都要 IPC 往返 | 未采用 |

## 后果

- 每个连接多一份 CPU 和内存开销，在 §4.15 的预算中测量。
- 两边渲染不一致只影响 AI 的视图，FAE 看到的以 xterm.js 为准。

## 可逆性

封装在 `serux-term` 内，可更换仿真库。

## 验证

用录制的 vim、htop、UEFI 菜单、进度条输出比较屏幕快照。检查状态：待验证。

## 关联

DESIGN.md §2.4 F-TERM-04、§4.5、§4.6.3。ADR-0001、ADR-0003。
