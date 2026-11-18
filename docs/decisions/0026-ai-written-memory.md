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

> 2026-11-17 修订：v1.0 只做个人记忆。团队级和设备级记忆（含 Git 同步、PR 流程）以及 `scope`、`confidence` 字段已从本 ADR 删除，将来需要时另开 ADR。

### 存储结构

- **本机用户级**：`<SERUX_HOME>/memory/`。对应 Claude Code 的 `~/.claude/memory/`。
- 每个文件一条记忆，文件名是 kebab-case slug。目录下有索引 `MEMORY.md`，每行 格式 `- Title : file.md — description`，LLM 加载时读这个入口。

### frontmatter

借用 Claude Code 的 `user` / `feedback` / `reference`，加入 `device`：

```yaml
---
name: <kebab-case-slug>
description: <一行描述，recall 时用>
type: user | feedback | device | reference
model_no: <optional，取自设备档案的 modelNo>
tags: [<客户标签 id>]    # optional
created_at: 2026-11-15
created_in_session: <session-id>
---
```

- 没有 `scope` 字段。v1.0 只有个人记忆，将来加团队记忆时用 `schema_version` 升级，不预留。
- 没有 `confidence` 字段。模型自评的置信度没有消费方，也不可信。
- 正文用两行约定：`**Evidence:**` 写支撑这条记忆的命令和输出摘要，`**Applies to:**` 写适用范围。软件版本（例如 `JetPack 7.1 / L4T 38.4.0`）写在这一行，不单列字段。
- 匹配规则：带 `model_no` 或 `tags` 的记忆，仅当当前设备匹配（`modelNo` 相同，或客户标签有交集）时进入系统提示的索引。两者都不带的记忆始终进入。

### AI 自动识别

- **触发点**：每次完整 query 结束（`stop_reason == end_turn`），参考 Claude Code 的 `handleStopHooks → extractMemories`。
- **实现**：fork 当前会话上下文（共享 prompt cache），在后台让模型按内置的抽取 prompt 列出候选记忆。
- **候选过滤**（本地规则）：含凭据的、R2 结果、失败动作、单次客户现场的一次性信息不入候选。
- **去重**：按 `MEMORY.md` 的 description 做 n-gram 相似度匹配，> 0.85 的归并到已有文件，不建新文件。v1.0+ 再评估引入 embedding。

### 用户体验

- 候选记忆以 **通知卡片** 出现在 AI 面板，不打断对话流（图 3 已示意）。按钮：
  - **保存**：写入 `<SERUX_HOME>/memory/`。
  - **改写**：原地编辑文本。
  - **忽略**：记进负反馈集，相似候选不再推。
- 自动保存模式（设置里的开关）：候选不弹卡片，静默落盘，FAE 可在"记忆库"面板批量复查。

### 加载

- 会话开始时只把 `MEMORY.md` 全文和各文件的 frontmatter 塞进系统提示。
- AI 调用 `load_memory(name)` 读某条记忆的全文。

### 技术栈

- `gray_matter` 等效 Rust crate 解析 frontmatter。
- n-gram 相似度：`strsim` crate（MIT）。
- 自反射字段：每次 AI 回复带结构化 `reflection: { facts }`，是 prompt engineering，不依赖 SDK。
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
