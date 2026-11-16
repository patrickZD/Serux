---
id: ARC-ADR-002
title: ADR-0002 FAE 电脑平台为 Windows 与 Ubuntu x64
diataxis: explanation
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
adr_status: accepted
supersedes: null
superseded_by: null
---

# ADR-0002 FAE 电脑平台为 Windows 与 Ubuntu x64

## 状态

`accepted`，2026-11-09，维护者在需求确认中选定。复审触发：macOS 或 ARM64 笔记本用户占比上升到 `<PLATFORM_REVIEW_THRESHOLD>`。

## 上下文与驱动因素

- FAE 笔记本以 Windows 为主。
- Jetson 刷机通常需要 Ubuntu 主机，FAE 会在同一台主机上接串口调试。
- 少数 FAE 使用 Mac，目前不作为目标。

## 决策

支持 Windows 10/11 x64 和 Ubuntu 22.04/24.04 x64。不支持 macOS 和 ARM64 主机。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| Windows + Ubuntu | 覆盖主力笔记本和刷机主机 | CI 需要两个平台。两套安装包 | 采用 |
| 只支持 Windows | 测试面最小 | 刷机主机上用不了，Jetson 场景缺一块 | 未采用 |
| 再加 macOS | 覆盖全部 FAE | 增加签名公证、串口驱动差异和 CI 成本，收益小 | 暂不采用 |

## 后果

- CI 矩阵为 Windows 和 Ubuntu 两个平台。安装包：Windows 用 NSIS 或 MSI，Ubuntu 用 `.deb` 和 AppImage。
- Tauri 2 在 Linux 依赖 WebKitGTK 4.1，Ubuntu 22.04 的可用性待验证。
- Ubuntu 上串口需要 `dialout` 组权限，产品内给出提示（DESIGN.md F-SER-09）。
- Windows 10 已于 2025 年 10 月结束常规支持。仍保留支持，复审时根据内部占比决定是否取消。

## 可逆性

Tauri 和 `serialport` 都支持 macOS，以后增加 macOS 主要是打包、签名和测试工作，不涉及架构变化。

## 验证

AC-15：四个系统版本上安装运行。检查状态：待验证。

## 关联

DESIGN.md §1.4 A-01、AC-15。ADR-0001。
