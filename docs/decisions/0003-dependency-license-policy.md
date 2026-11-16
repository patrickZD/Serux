---
id: ARC-ADR-003
title: ADR-0003 依赖许可证准入清单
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

# ADR-0003 依赖许可证准入清单

## 状态

`accepted`，2026-11-09。维护者确认"先内部使用，保留对外发布"。许可证清单的具体条目由本 ADR 提出，最终以法务意见为准（`<LEGAL_REVIEW>`）。

## 上下文与驱动因素

- 产品先内部使用，以后可能对客户或外部 FAE 闭源发布。到时候替换依赖的成本远高于一开始就限制。
- Rust 默认静态链接。LGPL 要求用户能替换库并重新链接，静态链接下很难满足。

## 决策

随产品分发的依赖（Rust crate、npm 包、内置资源）只能使用以下许可证：

- 允许：MIT、Apache-2.0、Apache-2.0 WITH LLVM-exception、BSD-2-Clause、BSD-3-Clause、ISC、Zlib、0BSD、CC0-1.0、BSL-1.0、Unicode-3.0、Unicode-DFS-2016。
- 有条件允许：MPL-2.0，只以未修改形式使用。如需修改，修改的文件按 MPL 公开，先征得维护者同意。
- 禁止：GPL 全系、LGPL 全系、AGPL、SSPL、EUPL、含非商业条款的许可证、无许可证或许可证不明的包。

只在开发和测试机上使用、不链接也不分发的工具（如 `socat`、com0com）不受此限。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 准入清单 + 自动检查 | 对外发布时不需要替换依赖 | 部分库不可用 | 采用 |
| 允许 LGPL，动态链接 | 可选库更多 | Rust 生态动态链接不常见，合规负担重 | 未采用 |
| 不限制，发布前再审 | 前期快 | 发布前可能要重写核心模块 | 未采用 |

## 后果

- 每次新增依赖：先征得维护者同意，再检查许可证（CLAUDE.md "Ask first"）。
- Rust 用 `cargo deny check licenses` 检查，配置在 `deny.toml`。
- 前端许可证检查工具 `<NPM_LICENSE_TOOL>` 待选定，引入它本身也要走依赖审批。

## 可逆性

放宽清单只需修改本 ADR 和 `deny.toml`。收紧清单可能需要替换已有依赖。

## 验证

AC-17：CI 中运行许可证检查。检查状态：待验证。

## 关联

DESIGN.md RL-12、AC-17。ADR-0001。
