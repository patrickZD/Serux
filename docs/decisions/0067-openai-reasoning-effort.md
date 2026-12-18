---
id: ARC-ADR-067
title: ADR-0067 OpenAI 兼容适配器支持思考力度与推理内容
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

日期：2026-12-06

# ADR-0067: OpenAI 兼容适配器支持思考力度与推理内容

## 上下文

- 端点配置的 `effort` 字段此前仅对 `anthropic` 协议有效（DESIGN §4.10.3）。`openai` 端点设了 `effort` 会被整份拒绝。
- OpenAI API 和兼容代理（DeepSeek R1、QwQ、vLLM）支持 `reasoning_effort`（`low`/`medium`/`high`）控制推理深度。
- DeepSeek R1 等模型在流式响应的 `delta.reasoning_content` 字段输出推理链，Serux 此前忽略该字段。

## 决定

| 编号 | 决定 |
|---|---|
| E1 | **`effort` 两种协议都接受。** 移除"effort 仅限 anthropic"的校验。设置窗口在 `openai` 端点上也显示思考力度选择器 |
| E2 | **OpenAI 端点的 effort 映射。** `low` → `"low"`，`medium` → `"medium"`，`high`/`xhigh`/`max` → `"high"`。请求体字段名为 `reasoning_effort`。不配置 effort 时不发此字段 |
| E3 | **设置窗口列出 `low`/`medium`/`high`。** 对任何非空模型名，`endpoint_efforts` 在 `openai` 协议下返回三档；`xhigh`/`max` 是 Anthropic 专有，不列出 |
| E4 | **解析 `reasoning_content`。** 流中 `delta.reasoning_content` 非空时映射到 `ThinkingDelta`，与 Anthropic 适配器的思考事件相同。空字符串或缺失时不发事件 |
| E5 | **不发 DeepSeek `thinking` 参数。** DeepSeek 的 `thinking: {"type":"enabled"}` 是 DeepSeek 专有扩展，其他 OpenAI 兼容端点不认识。`reasoning_effort` 是 OpenAI 标准且 DeepSeek 也接受，统一用它 |
| E6 | **脱敏和日志处理沿用 Anthropic 路径。** `ThinkingDelta` 的脱敏和审计规则不因来源不同而改变 |
