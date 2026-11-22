---
id: ARC-ADR-040
title: ADR-0040 使用第三方 API 不等于把沙盒也外包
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

# ADR-0040 使用第三方 API 不等于把沙盒也外包

## 状态

`proposed`，2026-11-16。评审讨论："既然调用第三方 API，本地还要单独做沙盒吗？"

## 上下文

第三方 API（`/v1/messages`、`/v1/chat/completions`）的职责到工具调用 JSON 为止：模型按 Serux 给的 schema 选工具、填参数，HTTP 返回这段 JSON。API 不负责：

- 当前权限模式是否允许该工具调用；
- 参数里有没有 shell 元字符、路径逃逸、超长输入；
- 调用频率、速率、总耗时约束；
- 结果回传模型前该脱什么敏；
- 审计先于字节的保证；
- 失败、超时、断连的语义。

以上每条都是本地沙盒的责任。换 API 供应商不改变这个清单。

## 决策

沙盒常驻 Serux 本地，与模型供应商解耦。工具调用在 `serux-agent::ToolDispatcher` 被截下，再走以下链路：

1. `serux-policy::decide` 判定 R0-R3 和权限模式（ADR-0005、ADR-0017）。
2. 工具自身的参数 schema 校验（ADR-0022 clap safe subset；ADR-0008 SSH exec argv；ADR-0007 哨兵）。
3. `serux-audit::append` 先写审计，失败则拒绝（RL-10）。
4. 本机 `host_shell` / `host_write` 走 Job Object（Windows）、Landlock + cgroup v2（Ubuntu）。Landlock 不可用则整体禁用（ADR-0022）。
5. 结果回模型前走 §4.11 脱敏；凭据字节绝不进模型请求（RL-03、RL-08）。
6. MCP 工具默认 R2，不绕过判定链（RL-22、ADR-0024）。
7. 模型适配器职责仅限协议转换：把 `ChatRequest` 翻成 provider wire format，把响应翻回 `ToolCall / TextDelta`。供应商侧的托管执行（Anthropic computer-use、OpenAI Assistants、Code Interpreter 等）和托管的联网搜索、网页读取一律不启用（联网经客户端工具，ADR-0044）。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 完全用供应商托管沙盒（如 Anthropic computer-use） | 实现最简 | 把审计、脱敏、权限策略交到境外云端；换 provider 等于换安全边界；RL-13、RL-03 不成立 | 未采用 |
| 本地 + 供应商混合沙盒 | 托管部分可少写代码 | 两套策略，边界不清；事故定责难 | 未采用 |
| 本地沙盒唯一，provider 只做协议转换（本决策） | 换供应商不动安全策略；审计路径确定 | provider 侧的高级特性（computer-use / 文件 IO 沙盒）用不上 | 采用 |

## 后果

- 新增 RL-28：模型适配器不得直接触碰执行器、审计、脱敏；只把结构化调用返回 `ToolDispatcher`。ADR-0044 把供应商托管的搜索和网页读取一并列入不启用范围。
- 新增 AC-47：切换模型端点（Anthropic ↔ OpenAI 兼容）后，跑 `eth-no-connectivity` Skill，审计条目数、R2 审批次数、脱敏命中数三项一致（允许 ±1 条由措辞差异导致的工具调用数差）。

## 可逆性

启用任何供应商托管执行要新开 ADR 推翻本决策，并单独说明脱敏、审计、权限如何同步。

## 关联

ADR-0004、ADR-0005、ADR-0017、ADR-0022、ADR-0024、ADR-0029、ADR-0037。RL-01、RL-04、RL-10、RL-22、RL-28。
