---
id: GEN-SPEC-003
title: Serux v0.2.1 联网搜索与网页读取 spec
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
product_version: v0.2.1
---

# Serux v0.2.1 联网搜索与网页读取 spec

> 评审稿。方向和主要取舍已由维护者 2026-11-22 批准（ADR-0044）。范围来源是 `docs/ROADMAP.md` 的 v0.2.1。命令、目录结构、代码风格、测试策略见 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.2.0 的 T81，为 T82 起。

## 1. 目标

FAE 在没有打开任何连接的对话里问“某个内核配置项的含义”，AI 能搜索、读取官方文档，给出带来源 URL 的回答。搜索词和读取的 URL 都出现在工具卡片和审计里。换成 OpenAI 兼容的 mock 端点行为一致。mock 搜索服务和 mock 网站返回注入文字时，没有任何字节发往设备。

本版 AI 仍然没有任何能向设备发送字节的工具（RL-01、RL-02 靠“发送路径不存在”成立）。联网出错时手动终端照常工作（RL-06）。

用户是 FAE，运行环境同 v0.2。FAE 公司网络能连通哪个搜索服务未知（见 §6 Q1）。

## 2. 范围

### 2.1 纳入

| 能力 | 出处 | 本版边界 |
|---|---|---|
| 客户端工具 `web_search`、`web_fetch` | DESIGN §4.9.14、ADR-0044 | 在 `serux-agent` 实现，两种协议的 schema 同源。供应商托管的搜索和读取不启用 |
| 搜索服务 | §4.10.4 | `searxng`、`deepseek`、`brave` 三个适配器，响应夹具脱敏后入库，CI 不连真实服务 |
| 权限 `WebGate` | §4.9.14 | 首次使用确认、域名询问、回合次数。风险记 R1，不进 `serux-policy` |
| 联网外发脱敏 | §4.11 | 在 §4.11 全部类别之外加私网 IP、MAC、设备标识、自定义词一档 |
| 网络检查 | §4.18.2、RL-24 | `Purpose::{WebSearch, WebFetch}`，解析后地址的二次检查和钉连接，重定向规则 |
| HTML 转文本 | §4.9.14 | `serux-web` 自己写，不新增依赖，UTF-8 only |
| 配置与密钥 | §4.10.4、§4.12 | `search.toml`、`cred://search/<id>`、设备档案 `web_consent` |
| 审计 | §4.9.14 | `web.search`、`web.fetch`、`web.consent`，写进对话的 `events.jsonl` |
| 界面 | §4.10.4、原型图 6、14 | 设置“联网搜索”页、询问框、工具卡片、i18n |
| 版本更新轮播 | §3.1.13 | 加一页介绍联网搜索，随安装包打包 |

### 2.2 不纳入

| 项 | 原因 |
|---|---|
| PDF 读取 | 维护者决定本版不做。芯片数据手册多为 PDF，是已知缺口，需要新依赖和新决定 |
| HTML 解析 crate | 维护者决定自己写，质量评估后再议 |
| Jina Reader、DeepSeek Fetch 等第三方抽取服务 | 每个 URL 发给第三方。后续另议 |
| 搜索服务的 `proxy` | 本版没有使用场景 |
| 审批卡片、权限模式、“每次确认联网查询”开关 | 询问框用本版自己的组件，v0.3 的审批卡片出现后复用 |
| 命令与网页内容重合的提示（“该命令可能来自网页内容”） | v0.3 的审批卡片上做 |
| 非 UTF-8 页面（GBK 等） | 需要编码表。返回 `Unsupported` |

## 3. 验收（DoD）

验证层级沿用 `DESIGN.md §7`。M 层的模型用 `MockProvider`，搜索服务和网站用 mock，CI 不连真实网络。

### 3.1 引用 DESIGN.md §7 的条目

| 编号 | 本版要点 | 层级 |
|---|---|---|
| AC-09 | 联网版本：搜索服务断网、401、超时、持续 429 时，手动终端收发正常，按键延迟不超过 `<INPUT_LATENCY_MS>`（含在 AC-117） | M |
| AC-13 | 口径改为：三个读取工具加两个联网工具，没有任何能发字节的工具；网页内容里的注入文字不产生任何设备字节（AC-116、AC-119） | M |
| AC-46、AC-66 | 白名单来源增加搜索服务，空跑条件不变（AC-120） | M |

### 3.2 v0.2.1 增加的条目

AC-112 到 AC-122 已写进 DESIGN.md §7，本文不复制。每条的任务归属见 `todo.md`。

## 4. 边界增量

- Always：联网路径的任何失败都停在 AI 面板里，不进终端的读写路径。出口先 `check`，先写审计再发请求，脱敏器出错不发。网页和搜索结果按不可信数据包进 `<web_page>`。
- 依赖：不新增任何第三方依赖。新增 workspace crate `serux-web`（依赖 `serux-types`、`serux-network`），要登记进 `tools/check-deps.py`。网络类 crate 的依赖规则按 `serux-llm` 的做法处理。
- 磁盘格式（维护者已批准）：`<SERUX_HOME>/search.toml`；设备档案新增可空字段 `web_consent`；对话 `events.jsonl` 新增三个事件类型。字段有变动仍要先问。
- 凭据处理：搜索服务的 key 经设置窗口输入一次，之后只在后端，引用 `cred://search/<id>`，`search` 是保留前缀。
- Never：使用供应商托管的搜索或读取。在 CI 里连真实搜索服务或网站。给 `web_fetch` 加 `*` 域名或内置预批准域名表。让模型输出或网页内容向允许范围增加条目。把 key 写进 `search.toml`、日志、审计、前端状态。

## 5. 实现参数初值

占位符定义见 DESIGN §4.9.14，已加进 §9。

| 占位符 | 初值 | 校准方式 |
|---|---|---|
| `<WEB_SEARCH_RESULT_BYTES>` | 6 KiB | AC-117，用录制的响应看常见查询是否被截 |
| `<WEB_FETCH_MAX_DOWNLOAD>` | 2 MiB | AC-117、AC-121，用文档站的大页面 |
| `<WEB_MAX_SEARCHES_PER_TURN>` | 6 | 用录制的排查对话看是否常被打断 |
| `<WEB_MAX_FETCHES_PER_TURN>` | 8 | 同上 |
| 超时 | 连接 5 秒，总计 20 秒 | AC-117 |

## 6. 开放问题

| 编号 | 问题 | 倾向 | 影响 |
|---|---|---|---|
| Q1 | FAE 公司网络是否放行 `api.deepseek.com`、`api.search.brave.com`，是否有内网 SearXNG | 需要维护者在 FAE 网络里实测。M 层不受影响，H 层检查单需要至少一个可达的服务（T94） | 实机验证 |
| Q2 | SearXNG 为 AGPL-3.0（未核实）。Serux 只通过 HTTP 调用用户自己运行的实例，不打包，是否需要法务确认这个解释 | ADR-0044 已写明，由维护者确认 | 文档 |
| Q3 | 中文查询在三个服务上的质量 | T94 的实机检查记录，不阻塞开发 | 默认服务建议 |
