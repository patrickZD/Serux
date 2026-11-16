---
id: ARC-ADR-026
title: ADR-0026 AI 自写记忆系统（参考 Claude Code memdir）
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

# ADR-0026 AI 自写记忆系统（参考 Claude Code memdir）

## 状态

`proposed`，2026-11-15。维护者评审意见：记忆系统应该是 Agent 自动识别、选择性保存，不要全靠人工触发。本 ADR 替代之前 §4.9.8 的手动版本，参考 Claude Code 的 memdir。

## 上下文

- 排查经验是团队资产。只靠 FAE 手动 "存为记忆"，大部分会错过。
- Claude Code 的 memdir 已经验证了 "自写 + 渐进加载 + 人工确认" 的可行性（`E:\AI\Claude Code\claude-code/src/memdir/`、`src/services/extractMemories/`）。

## 决策

### 存储结构

- **本机用户级**：`<CONFIG_DIR>/memory/`（Windows `%APPDATA%\Serux\memory\`，Ubuntu `~/.config/serux/memory/`）。对应 Claude Code 的 `~/.claude/memory/`。
- **设备级（项目级）**：`<CONFIG_DIR>/devices/<device-id>/memory/`。
- **团队级**：`<ORG_SKILLS_DIR>/memory/`，走 Git 同步（ADR-0025）。
- 每个文件一条记忆，文件名是 kebab-case slug。目录下有索引 `MEMORY.md`，每行 格式 `- Title : file.md — description`，LLM 加载时读这个入口。

### frontmatter

借用 Claude Code 的 `user` / `feedback` / `reference`，加入 `device` / `platform`：

```yaml
---
name: <kebab-case-slug>
description: <一行描述，recall 时用>
scope: team | private
type: user | feedback | device | platform | reference
device_id: <optional>
platform: <optional>
confidence: high | medium | low
created_at: 2026-11-15
created_in_session: <session-id>
---
```

默认 scope：
- `device`、`platform` → `team`（整个 FAE 团队都会碰到同一批设备）
- `user`、`feedback` → `private`
- `reference` → AI 按内容判断，不确定时 `private`

### AI 自动识别

- **触发点**：每次完整 query 结束（`stop_reason == end_turn`），参考 Claude Code 的 `handleStopHooks → extractMemories`。
- **实现**：fork 当前会话上下文（共享 prompt cache），在后台让模型按内置的抽取 prompt 列出候选记忆。
- **候选过滤**（本地规则）：含凭据的、R2 结果、失败动作、单次客户现场的一次性信息不入候选。
- **去重**：按 `MEMORY.md` 的 description 做 n-gram 相似度匹配，> 0.85 的归并到已有文件，不建新文件。v1.0+ 再评估引入 embedding。

### 用户体验

- 候选记忆以 **通知卡片** 出现在 AI 面板，不打断对话流（图 1 已示意）。按钮：
  - **保存**：进入对应 memory 文件。如果 `scope: team`，触发 ADR-0025 的 PR 流程。
  - **改写**：原地编辑文本。
  - **忽略**：记进负反馈集，相似候选不再推。
- 自动保存模式（设置里的开关）：候选不弹卡片，静默落盘到 `scope: private`，FAE 可在"记忆库"面板批量复查。team 记忆永远需要人工确认。

### 加载

- 会话开始时只把 `MEMORY.md` 全文和各文件的 frontmatter 塞进系统提示。
- AI 调用 `load_memory(name)` 读某条记忆的全文。
- 设备级记忆只在该设备工作区加载。

### 技术栈

- `gray_matter` 等效 Rust crate 解析 frontmatter。
- n-gram 相似度：`strsim` crate（MIT）。
- 自反射字段：每次 AI 回复带结构化 `reflection: { facts, confidence }`，是 prompt engineering，不依赖 SDK。
- 不接 Anthropic Agent SDK 的 Memory 工具（ADR-0020 已定）。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| AI 自写 + 人工确认（本决策） | 积累快，不污染库 | 实现复杂 | 采用 |
| 完全手动 | 实现最简 | 覆盖率低 | 未采用，设置里保留"仅手动"选项 |
| 静默自动落盘 | 零打扰 | 积累脏内容 | 仅作为自动模式对 private 开放 |
| 用 Anthropic Memory 工具 | 省工 | 绑定供应商，不适合多端点 | 未采用（ADR-0020） |

## 后果

- 新增工程项：DESIGN.md §4.9.8 重写、F-AI-17、RL-23、AC-30。
- RL-23：记忆内容不得包含凭据。R2 结果、失败动作、FAE 直接接管的动作不入候选。

## 可逆性

记忆库是 Markdown 文件集，格式转换成本低。换抽取算法只改 `extract_memories.rs`。

## 验证

- 单元：候选过滤、frontmatter 解析、n-gram 相似度。
- 回放：三段会话 → 候选集，与手写样例对齐。
- 隐私：构造含凭据的会话，确认候选中无凭据。
- AC-30。

## 关联

DESIGN.md §4.9.8、F-AI-17、RL-23。Claude Code `src/memdir/`、`src/services/extractMemories/`。ADR-0015、ADR-0017、ADR-0020、ADR-0025。
