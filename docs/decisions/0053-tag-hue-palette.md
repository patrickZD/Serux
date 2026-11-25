---
id: ARC-ADR-053
title: ADR-0053 客户标签改用 24 色相色盘，磁盘存色相编号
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

# ADR-0053 客户标签改用 24 色相色盘，磁盘存色相编号

## 状态

`proposed`，2026-11-26。依据 v0.3 spec Q23（维护者 2026-11-25）。修订 ADR-0041 的“6 色色板”。

## 上下文

ADR-0041 的标签只有 6 个色名（`violet`、`pink`、`teal`、`indigo`、`sand`、`steel`）。客户多了以后颜色重复，FAE 无法选自己想要的颜色。RL-19 要求颜色读 `--srx-*` 变量，不写死色值；ADR-0041 要求标签文字对比度不低于 4.5:1。

## 决策

| 编号 | 决定 |
|---|---|
| H1 | 新建或修改标签时弹出色盘：24 种色相（每 15 度一种）排成一圈，点一下选中 |
| H2 | `tags.json` 的 `color` 改存整数 0 到 23，色相角度为编号乘 15 |
| H3 | 每种色相在深色和浅色主题下各有一个取值，由 `tokens.css` 给出（`--srx-tag-h0` 到 `--srx-tag-h23`），对各自背景的对比度都不低于 4.5:1，新值进 `contrast.test.ts`（RL-19） |
| H4 | 旧色名照读，映射到最近的编号：`violet` 17、`pink` 22、`teal` 12、`indigo` 16、`sand` 2、`steel` 14（按深色主题现有变量的色相算）。写出时一律用编号 |
| H5 | `color` 是越界数字或未知字符串时，该标签按默认色（编号 14）显示，其余标签照常读，标签本身不丢 |
| H6 | 原有 `--srx-tag-*` 六个变量本版保留，后续版本确认没有引用后再删 |

## 对红线的影响

不改任何红线。RL-19：颜色读 `--srx-*` 变量。ADR-0041 中“不使用 R0 到 R3、`--warn`、`--mem` 的色相”：24 色盘覆盖整圈，必然与这些色相相近。标签胶囊是浅色底加同色文字加描边，且旁边没有状态图标，所以不会被当成风险等级；该限制在本 ADR 中取消，改由“标签只出现在标签胶囊里，不用于状态指示”约束。

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| 自由取色（任意十六进制） | 否决。无法保证两个主题下的对比度 |
| 在 6 色基础上加到 12 色 | 未采用。客户仍可能超过 12 个，且和 24 色盘的改动量相同 |
| 磁盘存十六进制色值 | 否决。主题切换时同一个色值不能同时满足两个背景的对比度 |

## 后果

**变好的：** FAE 能给更多客户选不同颜色。

**变差的：** 旧版本读到数字时该标签回落到默认色，标签本身不丢。`tokens.css` 多 48 个变量（24 色相乘 2 个主题）。

**改动面：** `ui/src/theme/tokens.css`、`contrast.test.ts`、色盘组件；`crates/serux-store`（`tags.json` 读写）；`docs/DESIGN.md` §4.13.3、§3.7；原型图 8 新增色盘（T114）。

## 验证

AC-184：每种色相在两个主题下的对比度不低于 4.5:1；旧色名读进来显示正确并在保存后写成编号；越界数字和未知字符串回落默认色。
