---
id: ARC-ADR-029
title: ADR-0029 联网能力分层与未来扩展口子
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

# ADR-0029 联网能力分层与未来扩展口子

## 状态

`proposed`，2026-11-15。维护者要求为未来联网功能做好规划。

## 上下文

- Serux 本质是本地客户端，但模型端点、Skill Git、MCP 都要联网。
- 以后可能加自动更新、Skill 市场、跨机记忆同步、远程设备。
- 没有统一管控的话，联网能力会分散到各模块，审计、合规都做不动。

## 决策

### 三层架构

**第 0 层：统一出口**
- 所有网络访问（HTTPS、TCP、UDP、WebSocket）通过 `serux-network::check(target)` 单点。禁止任何模块直接 `reqwest::get` 或 `TcpStream::connect` 到外网。
- 全局配置 `network.enabled = disabled | limited | full`，默认 `limited`。
- `disabled`：完全离线。只允许本机回环。
- `limited`：按白名单检查 `host`、`port`，白名单外拒绝并报错。
- `full`：不限制。仅在实验或者开发模式启用。

### 第 1 层：当前已需的联网功能

| 功能 | 版本 | 白名单来源 |
|---|---|---|
| 模型端点 HTTPS | v0.2 | 配置的模型端点 base_url |
| Skill Git 同步 | v0.6 | 配置的 Git 远端 host |
| `web_search` 工具 | v0.2.1 | 用户配置的搜索服务 `host:port`（ADR-0044） |
| `web_fetch` 工具 | v0.2.1 | 用户的允许域名列表，或询问框中用户批准的域名（ADR-0044） |
| MCP 远端 server | v0.5 | 配置的 MCP server URL |

RL-24：所有联网访问 MUST 经过 `serux-network::check`。未通过白名单的访问拒绝并记录到审计。

### 第 2 层：未来可能上

| 功能 | 预留点 | 现在是否预留 |
|---|---|---|
| 自动更新 | Tauri 2 updater plugin，默认关闭 | 不实现，保留插件点 |
| 匿名使用统计 | 默认关闭 RL-13 禁止 | 不做 |
| 共享会话（跨 FAE） | 需要独立服务 | 不预留实现 |
| 远程设备访问（中继） | 需要独立服务 | 不预留 |
| 云端 Skill 市场 | 独立服务 | 不预留 |
| 云端记忆同步（跨机） | 走 Git 仓库 | 已覆盖（ADR-0025） |

### 对 RL-13 的解释

RL-13 禁止"连接用户配置的模型端点和 SSH 目标以外的网络地址（无遥测、无自动更新检查）"。本 ADR 把 RL-13 的边界显式化：**只要白名单里出现的 host:port 都算用户配置**，因此 Skill Git 远端、搜索服务、用户批准的网页读取域名（ADR-0044）、MCP server 加入白名单后不违反 RL-13。自动更新、遥测仍然禁止。ADR-0044（2026-11-22）补充：RL-13 的范围增加用户配置的搜索服务和用户批准的网页读取域名，WebFetch 提前到 v0.2.1。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 三层架构（本决策） | 可审计，可扩展 | 多一层抽象 | 采用 |
| 各模块各自联网 | 实现快 | 审计不可能 | 未采用 |
| 全禁联网 | 最安全 | 模型都用不了 | 未采用 |

## 后果

- 新增工程项：DESIGN.md §4.18 联网能力、RL-24。
- `serux-network` 作为独立 crate 存在。
- 审计事件新增 `network.rejected`，记录拒绝的 host:port。

## 可逆性

白名单和模式都是配置。新增功能只需在白名单加条目。

## 验证

- 单元：`limited` 模式下白名单检查、`disabled` 模式下回环豁免。
- 隐私：故意构造一个未登记 host 的请求，校验被拒和审计。

## 关联

DESIGN.md §4.18、RL-13、RL-24。ADR-0004、ADR-0024、ADR-0025。
