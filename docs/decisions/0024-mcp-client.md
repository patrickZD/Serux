---
id: ARC-ADR-024
title: ADR-0024 MCP 客户端支持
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

# ADR-0024 MCP 客户端支持

## 状态

`proposed`，2026-11-15。维护者确认需要 MCP 支持。

## 上下文

- 客户现场常有内部系统（CMDB、工单、知识库）。把它们挂到 AI 上能大幅缩短排查时间。
- MCP（Model Context Protocol）在 2026 年已成为跨 Agent 工具的事实标准，覆盖 Claude Code、Codex、Cursor 等。
- 设计扩展点在 v0.1 就要立起，实际落地可以放后面版本。

## 决策

Serux 作为 **MCP 客户端**，不作为 MCP server。支持两种接入：

### 工具提供者（MCP tool server）

- 外部 MCP server 的工具挂到 `list_skills` 同层，带来源标记（`mcp://<server-id>/<tool-name>`）。
- 工具参数经 §4.8.2 分类器，默认 **R2**。MCP server 的 schema 可以声明 `risk_hint` 降级到 R1，不能降到 R0。
- MCP 工具的结果经脱敏管线（§4.11）后回传给 AI。
- 分布式调用遵守写入权（§4.7.4）。

### 资源提供者（MCP resource server）

- 把 server 的资源挂到知识包的远程来源（§4.9.4），只读。
- 资源内容走脱敏管线才进入模型上下文。

### 配置与绑定

- MCP server 在 `<CONFIG_DIR>/mcp.yaml`，每条含 `name`、`url` / `command`（stdio）、`auth`、`enabled`。
- 绑定到 Skill Set（ADR-0017）。不同模型端点的 Skill Set 可以带不同 MCP server，支持"客户 A 用内网 CMDB，客户 B 不用"。
- 认证凭据存系统凭据库（§4.12）。
- 网络能力按 ADR-0029 的 `limited` 白名单控制。

### 边界

- RL-22：MCP server 产出的工具不绕过 `serux-policy`。工具的 `allowed_callers`、`strict` 都必须经 Serux 包装器校验。
- MCP server 本身可以是任意远程服务，Serux 把它视为不可信来源：schema 中声明的描述不能作为权限判定依据（和 RL-04 一致）。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 作为客户端（本决策） | 接入成熟生态 | 需要协议解析 | 采用 |
| 作为 server | Serux 成为生态一员 | 客户端场景目前更紧迫 | v1.0+ 再评估 |
| 不支持 MCP | 实现最少 | 错过已部署的生态 | 未采用 |

## 后果

- 新增工程项：DESIGN.md §4.9.10、F-AI-16、RL-22、AC-28。
- 实际落地放 v0.5（§4.9 成型后）。v0.1 到 v0.4 期间，工具注册器预留 MCP 来源分类。

## 可逆性

MCP 实现封装在 `serux-mcp` 子模块。更换客户端库或移除整个功能只影响这一层。

## 验证

- 单元：stdio 和 HTTP 传输、schema 解析、`risk_hint` 降级上限。
- 回放：构造一个 MCP server 返回 R0 工具，校验 Serux 把它锁回 R2（RL-22）。
- AC-28。

## 关联

DESIGN.md §4.9.10、F-AI-16、RL-22。ADR-0004、ADR-0017、ADR-0022、ADR-0029。
