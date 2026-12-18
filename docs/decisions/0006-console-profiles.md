---
id: ARC-ADR-006
title: ADR-0006 多控制台支持由控制台配置文件数据驱动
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

# ADR-0006 多控制台支持由控制台配置文件数据驱动

## 状态

`proposed`，2026-11-09。维护者确认 AI 需支持启动日志、Bootloader、登录提示、Linux shell、MCU 命令行全部状态。实现方式为本 ADR 的提议。

## 上下文与驱动因素

- 同一条串口连接上的控制台会随启动过程变化：启动日志、UEFI 或 U-Boot、登录提示、Linux shell。
- MCU 命令行种类多（NuttX、RT-Thread、Zephyr、自研），提示符和命令集各不相同，客户还会自定义。
- 增加一种控制台不应需要发布新版本。

## 决策

每类控制台用一个 TOML 配置文件描述：提示符特征、登录与密码提示、分页器特征、换行与发送节奏、中断序列、命令结束判定方式、风险分类条目。内置配置文件编译进程序。FAE 可在用户目录添加或覆盖，覆盖时只能调高风险等级。配置文件带 `schema_version` 字段，加载时校验，失败时拒绝该文件。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| TOML 配置文件 | FAE 可自行扩展。变更可审查 | 表达能力有限，复杂判定要靠状态机代码 | 提议采用 |
| 每种控制台写 Rust 代码 | 表达能力强 | 每加一种都要发版 | 未采用 |
| 插件（WASM 或动态库） | 可扩展且表达能力强 | 复杂。插件代码本身成为风险 | 未采用 |
| 让模型识别控制台类型 | 无需配置 | 结果不确定，不能作为写入依据 | 未采用 |

## 后果

- 状态机代码通用，差异全部在配置文件里。
- 配置文件格式成为对外约定，修改要兼容旧版本或提供迁移。
- 各配置文件的提示符特征、Bootloader 发送延时需要实机校准（DESIGN.md P-07、P-13）。

## 可逆性

格式可以升级。已有配置文件按 `schema_version` 迁移。

## 验证

用录制的控制台文本做回放测试，每个内置配置文件至少覆盖空闲、执行中、超时三种情况。检查状态：待验证。

## 关联

DESIGN.md §4.6、RL-14。ADR-0005、ADR-0007。
