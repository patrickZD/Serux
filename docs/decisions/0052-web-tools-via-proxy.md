---
id: ARC-ADR-052
title: ADR-0052 联网工具经用户配置的 HTTP 代理，修订 RL-24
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

# ADR-0052 联网工具经用户配置的 HTTP 代理，修订 RL-24

## 状态

`proposed`，2026-11-26。依据 v0.3 spec D3、D4、Q7、Q8（维护者 2026-11-25 批准方向）。修订 RL-24 的措辞和 ADR-0044 的“`web_fetch` 直连目标站”。

## 上下文

开着代理的 FAE 读不了网页。Mihomo 的 fake-ip 模式把域名都解析到 `fake-ip-range`，这一段由用户自己配置，可以是任意段（含 `10.x`）。`web_fetch` 现在在本机解析目标域名并检查解析后的地址（RL-24），落在私网就拒绝，所以所有域名都被判为内网。Serux 按地址段认不出 fake-ip（依据：Mihomo 文档 `wiki.metacubex.one/config/dns`）。

只靠改本机代理配置（`enhanced-mode` 改成 `redir-host`，或把域名写进 `fake-ip-filter`）要每个 FAE 各配一次。

## 决策

| 编号 | 决定 |
|---|---|
| P1 | `search.toml` 顶层加可选键 `proxy`，取值 `http://host:port`，不带路径和用户信息，空表示直连。`web_search` 和 `web_fetch` 共用。端点已有各自的 `proxy`（§4.10.3），不合并，不改 `endpoints.toml` |
| P2 | 只支持无认证的 HTTP 代理（CONNECT 隧道），TLS 仍和目标端到端。不支持 SOCKS、认证代理、PAC。不读系统代理和 `HTTP_PROXY`（联网目标只来自用户配置，RL-13） |
| P3 | 经代理的请求不在本机解析目标域名，解析后地址的检查交给代理。直连的请求（没填 `proxy`，或目标是回环地址、`allow_private_hosts` 里的 `host:port`）仍由 Serux 解析、检查并钉住连接 |
| P4 | `serux-network::check` 对目标和代理的 `host:port` 各判定一次，代理地址视为用户已配置。`disabled` 模式下代理必须是回环地址 |
| P5 | 经代理时 `WebGate` 的 URL 检查不变：URL 里直接写回环、私网、链路本地地址的请求仍被拒绝，域名白名单、询问、重定向规则不变 |
| P6 | 没填代理且域名解析到回环、私网、链路本地或保留地址时，返回新的固定错误类别 `PrivateResolved`，卡片问 FAE 是否开着代理，不解释 fake-ip（D4，§4.9.14） |
| P7 | `web.search`、`web.fetch` 审计事件加 `via_proxy` |
| P8 | “测试连接”同样经代理 |

### RL-24 新措辞

> RL-24 所有联网走 `serux-network::check`，`limited` 模式白名单外拒绝。用途为 `ssh`、`model`、`web_search`、`web_fetch`，新增用途先改本条。直连的 `web_fetch` 请求在解析后的地址上再检查一次并钉住连接，回环、私网、链路本地地址在建立连接前拒绝，除非该 `host:port` 在用户配置的 `allow_private_hosts` 里。经用户在 `search.toml` 配置的代理出去的请求，不在本机解析目标域名，这一道检查交给代理；代理地址和目标各过一次 `check`。

DESIGN §5 和 `CLAUDE.md` 的 RL-24 用同一段文字。

## 对红线的影响

修订 RL-24（上面）。RL-13：代理由用户配置，计入“用户配置的端点”。RL-03：代理地址不含用户信息，不涉及凭据。

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| 按地址段认出 fake-ip（`198.18.0.0/15` 等） | 否决。地址段由用户配置，写死哪一段都会漏 |
| 让 FAE 改代理配置绕开 fake-ip | 未采用。每个 FAE 各配一次，且不是所有人能改公司代理 |
| 读系统代理或 `HTTP_PROXY` | 否决。系统代理会被其他软件改写，Serux 不跟随（RL-13） |
| 经代理时仍在本机解析并检查 | 否决。fake-ip 下解析结果无意义，检查必然误判 |
| 端点和联网工具共用一个代理设置 | 本版不做，不改 `endpoints.toml` |

## 后果

**变好的：** 开着代理（含 fake-ip 模式）的 FAE 能用 `web_search` 和 `web_fetch`。

**变差的：** 经代理的 `web_fetch` 没有 DNS rebinding 防护，由代理负责解析后的地址检查。`search.toml` 写了 `proxy` 以后，v0.2.x 读这份文件会按“没有搜索服务”处理（AC-118），回到旧版本前要删掉这一行，发布说明写明。

**改动面：** `docs/DESIGN.md` §4.10.4、§4.9.14、§4.18.2、§5；`CLAUDE.md` RL-24；`serux-network`、`serux-web`、`serux-store`（`search.toml`）；`ui/` 设置页代理输入框（原型图 14）。

## 可逆性

删掉 `proxy` 键即回到直连，行为和 v0.2.1 相同。

## 验证

- AC-174：测试里起本地 HTTP CONNECT 代理，目标主机名原样交给代理，Serux 没有解析它；代理和目标各被 `check` 判定一次；回环和 `allow_private_hosts` 目标不经代理；URL 里写内网地址仍被拒绝；`disabled` 下非回环代理被拒绝；`proxy` 不合规整份回落。
- AC-175：没填代理时，域名解析到 `198.18.0.1` 或 `10.0.0.1` 返回 `PrivateResolved`。
- AC-113：没填代理时原口径不变。
- AC-176：实机，Mihomo 开 fake-ip 和 TUN，填 `http://127.0.0.1:7890` 后能读到国外文档页。
- `grep` 确认 DESIGN §5 和 `CLAUDE.md` 的 RL-24 一字不差。

## 关联

ADR-0044（修订）、RL-13、RL-24、v0.3 spec D3、D4。
