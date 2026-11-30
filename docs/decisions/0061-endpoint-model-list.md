---
id: ARC-ADR-061
title: ADR-0061 端点下挂多个模型：获取模型列表、勾选放行、/model 按模型切换（endpoints.toml 升到 schema 2）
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

# ADR-0061 端点下挂多个模型

## 状态

`accepted`，2026-11-29（同日提出，同日评审通过，结论见文末“评审结论”）。依据维护者 2026-11-29 的反馈：同一个 OpenAI 兼容地址下能接很多模型，每加一个模型都要新建一个端点、把地址和密钥再填一遍，不合理；应该在端点下点“刷新”看到模型列表，勾选放行，然后在 AI 对话框里用 `/model` 选。ROADMAP“待排期”里 2026-11-23 的“端点的模型列表”一条是同一件事，本 ADR 取代那条的两步拆分，一次做完。

## 上下文

- `endpoints.toml`（schema 1，DESIGN §4.10.3）里一个 `[[endpoint]]` 只有一个 `model`。`effort`（仅 `anthropic`）、`context_tokens`（仅 `openai`）、`tools`（`openai` 由“测试连接”探测）都挂在端点上，实际上是模型的属性。
- 维护者本机现状：两个端点，`Claude`（`anthropic`，`https://api.aicodewith.com`，`claude-haiku-5-5`）和 `GPT`（`openai`，`https://api.aicodewith.ai/chatgpt/v1`，`gpt-6.2-sol`）。要用同一地址下的第二个 GPT 模型，只能再建一个端点。
- 模型选择器（T59）列的是端点，显示“模型 · 端点名”，选中发 `SwitchEndpoint`。
- 两种协议都有列模型的接口：OpenAI 兼容是 `GET {base_url}/models`（Serux 的 `openai` 端点 `base_url` 已含 `/v1`），返回 `data[].id`；Anthropic 是 `GET {base_url}/v1/models`，带 `x-api-key` 和 `anthropic-version`，返回 `data[].id`，分页字段 `has_more`、`last_id`。网关不一定开放这个接口。两者都不可靠地返回上下文长度。
- 同协议换端点复用历史（DESIGN §4.9.10 不变量 6），跨协议从 ADR-0060 起也保留上下文。同一端点内换模型必然同协议。

## 决策

| 编号 | 决定 |
|---|---|
| M1 | **端点只描述连接，模型拆成列表。** `[[endpoint]]` 保留 `id`、`name`、`protocol`、`base_url`、`location`、`key_ref`、`proxy`；去掉 `model`、`effort`、`context_tokens`、`tools`，改为 `[[endpoint.model]]` 列表，每项：`id`（发给端点的模型名，必填）、`effort`（仅 `anthropic`）、`context_tokens`（仅 `openai`）、`tools`（`unknown`、`yes`、`no`，规则同 schema 1）。每个端点至少一个模型，同一端点内 `id` 不重复 |
| M2 | **默认值。** 顶层 `default` 仍是端点 id，新增 `default_model`（该端点列表里的模型 `id`，可空，空时用列表第一个）。不把两者拼成一个字符串，因为模型名里可能有 `/`（如 `vendor/model`） |
| M3 | **获取模型列表只在点按钮时发。** 编辑页模型区有“获取模型列表”按钮（图标为刷新），后端按协议请求 M4 的地址，经同一个 `HttpTransport`、同一次 `Egress::verdict(Purpose::Model)`、同一个 `proxy` 和 key，不跟随重定向。不在后台定时刷新，不在打开设置页时自动请求 |
| M4 | **请求与解析。** `openai`：`GET {base_url}/models`。`anthropic`：`GET {base_url}/v1/models?limit=1000`，`anthropic-version` 与消息请求相同；`has_more` 为真时只取第一页并在界面说明“列表不完整”。响应体上限 1 MiB，超出按协议错误处理。只读 `data[].id`：去掉控制字符，长度 1 到 128，去重，按字母排序；其他字段不读不存。响应体不写日志（同 §4.10.3 出口规则）。实现前按 DESIGN P-12 对照官方文档复核 Anthropic 的路径、参数和 header |
| M5 | **列表只用于勾选，不落盘。** 获取到的名单只在编辑页显示，带搜索框；勾选的模型写进 `[[endpoint.model]]`。网关不开放接口或返回错误时，显示错误类别（沿用端点测试的 `endpoints.errors.*`），手动输入模型名的框始终保留 |
| M6 | **`/model` 按模型列。** 模型选择器按端点分组，列出每个端点下已勾选的模型，显示“模型 · 端点名”。选中后发新操作 `SwitchModel { endpoint_id, model }`（取代 `SwitchEndpoint`，旧操作保留为“该端点的默认模型”）。同端点换模型复用历史；跨协议按 ADR-0060 |
| M7 | **工具支持按模型记。** `anthropic` 模型保存时记 `yes`。`openai` 新勾选的模型记 `unknown`；行上的“测试”对该端点下每个 `unknown` 的模型各发一次现有的探测请求，结果写回 `tools`。界面只给 `no` 的模型标“仅分析”，`yes` 不显示文字（维护者 2026-11-29） |
| M8 | **设备档案和对话记录多记模型。** 设备档案的 AI 设置在 `endpoint` 之外加可空的 `model`；对话 `meta.json` 在 `last_endpoint_id` 之外加可空的 `last_model`。缺失或已不在列表里时用该端点的默认模型（M2），不报错。`chat.jsonl` 的 `out` 行已有 `model`，不改 |
| M9 | **schema 1 自动迁移。** 读到 schema 1 时，每个端点的 `model`、`effort`、`context_tokens`、`tools` 变成只有一项的模型列表，`default_model` 为空。第一次保存时写成 schema 2，写之前把原文件复制为 `endpoints.toml.v1.bak`（已存在则不覆盖）。schema 2 的其他读取规则（整份拒绝的条件、未知键忽略）沿用 schema 1，新增的拒绝条件：模型列表为空、同端点模型 `id` 重复、`default_model` 不在 `default` 端点的列表里、`effort` 写在 `openai` 端点的模型上、`context_tokens` 写在 `anthropic` 端点的模型上 |
| M10 | **不做的事。** 一个端点只有一种协议，同一家代理的 Claude 和 GPT 仍是两个端点（两者地址通常不同，维护者本机就是 `aicodewith.com` 和 `aicodewith.ai/chatgpt/v1`）。不在端点之间共享密钥：凭据存储按端点存（`cred://endpoint/<id>`），共享要改凭据处理，属于“先问”范围，另议 |
| M11 | **选择器里的搜索框。** 所有端点已勾选的模型合计超过 10 个时，`/model` 选择器顶部出现搜索框，按模型名和端点名过滤；10 个及以下不显示（维护者 2026-11-29） |

## schema 2 示例

```toml
schema_version = 2
default = "gpt"
default_model = "gpt-6.2-sol"

[[endpoint]]
id = "gpt"
name = "GPT"
protocol = "openai"
base_url = "https://api.example.test/v1"
location = "cloud"
key_ref = "cred://endpoint/gpt"

[[endpoint.model]]
id = "gpt-6.2-sol"
tools = "yes"

[[endpoint.model]]
id = "gpt-6.2-mini"
context_tokens = 128000
tools = "unknown"
```

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| ROADMAP 原方案第一步：只加“获取模型列表”，`model` 变下拉，不改磁盘格式 | 不采用。仍是一端点一模型，`/model` 里看不到同地址的其他模型，维护者的需求没有解决 |
| 不建模型列表，`/model` 每次实时向端点要名单 | 不采用。打开选择器就发请求，违反“只在用户操作时联网”的口径（AC-120 的延伸），而且名单很长时没有筛选 |
| 名单里的模型全部放行，不要勾选 | 不采用。网关名单常有几十上百个，大部分 FAE 用不到；也有嵌入模型、图像模型这类不能对话的 |
| 端点支持两种协议、共用一把密钥 | 不采用，见 M10 |

## 兼容

- v0.3.0 读到 schema 2 会按“`schema_version` 更新”整份视为没有端点，不改原文件（§4.10.3 现有规则）。降级的人可以把 `endpoints.toml.v1.bak` 改回原名。
- 旧设备档案没有 `model`，旧对话 `meta.json` 没有 `last_model`，都按 M8 回落到默认模型。

## 对红线的影响

- RL-13、RL-24：新增的请求只发往用户配置的端点地址，用途仍是 `model`，经 `check`，只在点按钮时发。
- RL-03：key 的取用不变（每次请求前经 `KeyProvider`，请求后清零），模型名单不含凭据。
- RL-28：获取名单放在 `serux-llm` 的适配器里，只做协议转换和解析，不碰执行器、审计、脱敏。
- 改磁盘格式：`endpoints.toml`（schema 2）、设备档案 AI 设置加 `model`、对话 `meta.json` 加 `last_model`。维护者 2026-11-29 已批准。不新增依赖。

## 评审结论

维护者 2026-11-29 评审，四个待确认项都按提议执行，同时批准本 ADR 的磁盘格式变更：

1. M2：默认模型用单独的 `default_model` 键。
2. M7：OpenAI 兼容模型新勾选时记 `unknown`，点“测试”后才写 `yes` 或 `no`；不采用“默认算支持，被拒再标 `no`”。
3. M9：首次写 schema 2 前备份为 `endpoints.toml.v1.bak`。
4. 选择器搜索框按 M11。

## 验证

- `serux-store`：schema 1 读成单模型列表；schema 2 往返不变；M9 的每个拒绝条件一条用例；备份文件已存在时不覆盖。
- `serux-llm`：两种协议的名单请求对本机回环的测试服务器发出，路径、header、`limit` 正确；`data[].id` 的清洗、去重、排序；超过 1 MiB 断开；3xx 当错误；`Egress` 拒绝时不连接。
- `serux-agent`：`SwitchModel` 同端点复用历史；跨协议按 ADR-0060；设备档案和 `meta.json` 缺 `model` 时回落默认模型。
- 前端：获取名单、搜索、勾选、手动添加、删除、失败提示；`/model` 按端点分组；没有设置页操作时不发名单请求。

## 关联

DESIGN §4.10.1、§4.10.3、§4.9.9、§4.9.13、§3.6。ROADMAP“待排期”中 2026-11-23 的“端点的模型列表”。ADR-0043、ADR-0060。
