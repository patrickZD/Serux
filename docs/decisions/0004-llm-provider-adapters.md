---
id: ARC-ADR-004
title: ADR-0004 模型接入采用 Anthropic 与 OpenAI 兼容双适配器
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

# ADR-0004 模型接入采用 Anthropic 与 OpenAI 兼容双适配器

## 状态

`accepted`，2026-11-09。维护者确认"云端和私有端点都支持"。适配器的实现方式由本 ADR 提出。

## 上下文与驱动因素

- 客户日志可能敏感，有的客户不允许数据出网。现场电脑也可能没有公网。需要能接公司内网或本机部署的模型。
- 需要能接国内云模型。
- Claude 在多步工具调用上能力强，且 Anthropic API 提供 adaptive thinking、提示词缓存、拒答原因 `stop_details`、服务端 fallback 和 compaction。
- Anthropic 没有官方 Rust SDK。

## 决策

`serux-llm` 内实现两个适配器，共用一套与供应商无关的内部消息模型：

- Anthropic 适配器：直接 HTTPS 调用 Messages API，用 `reqwest` 发请求，自行解析 SSE。Claude 模型只走这个适配器。
- OpenAI 兼容适配器：调用 Chat Completions API，用于国内云模型和私有部署（vLLM、Ollama 等）。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 两个原生适配器 | 两类端点都能用。Claude 的专有能力都能用 | 维护两套流式解析和工具调用映射 | 采用 |
| 只接 Anthropic | 实现最少 | 无法满足私有和离线需求 | 未采用 |
| 只接 OpenAI 兼容协议，Claude 也经兼容网关 | 一套代码 | 失去 thinking、缓存控制、拒答原因、fallback、compaction | 未采用 |
| 第三方多供应商 Rust 库 | 接入快 | 新增依赖。跟进 API 变化滞后。难以审计实际发送内容 | 未采用 |

## 后果

- 适配器暴露能力标志（是否支持工具调用、并行工具调用、上下文长度）。不支持工具调用的端点只能用于 `observe` 模式。
- 两个适配器各有一套录制的 SSE 夹具用于测试，CI 不调用真实 API。
- 风险：Anthropic API 变化。触发信号：夹具与线上行为不一致。缓解：变化隔离在适配器内，实现前按官方文档复核（DESIGN.md P-12）。

## 可逆性

增加新协议只需新增适配器。Agent 循环只依赖内部消息模型。

## 验证

用 `MockProvider` 和录制夹具做模拟测试，用真实端点做人工冒烟测试（需要维护者提供测试 key）。检查状态：待验证。

## 关联

DESIGN.md §2.10、§4.10。ADR-0003。
