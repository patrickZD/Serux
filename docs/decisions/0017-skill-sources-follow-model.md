---
id: ARC-ADR-017
title: ADR-0017 Skill 和 Agent 来源跟随选中模型自动检索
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

# ADR-0017 Skill 和 Agent 来源跟随选中模型自动检索

## 状态

`proposed`，2026-11-15。维护者评审意见：AI 对话框里本来就要选模型，Skill 和 Agent 的检索目录应该跟模型绑定，而不是单独一个抽屉。本 ADR 落实这一点。

2026-12-02 注：v0.3.1 实现 Skill 加载的第一版，ADR-0065 在该版本范围内取代本 ADR 的三处：来源范围（不读 Claude Code、Codex、Cursor 目录）、模型选择器的来源徽章和来源开关（改为“模型名 · N Skills”加 Skill 列表，没有开关和 Skill Set 侧面板）、`list_skills` 限定在 Skill Set 范围内（本版没有 Skill Set，也不提供 `list_skills`）。Skill Set 数据模型、`ToolAdapter`、`profiles/tool-adapters.yaml`、内置三套 Skill Set、设备档案覆盖仍为 `proposed`，随 v0.6。

## 上下文与驱动因素

- 本机已安装多种 Agent 工具，各有默认目录：Claude Code `~/.claude/skills/`、Codex `~/.agents/skills/`、Cursor `~/.cursor/agents/skills/`。社区在收敛到跨工具的 `.agents/skills/` 便携格式（见 [跨 Agent SKILL.md 实践](https://dev.to/tjsingh007/one-skillmd-every-agent-how-to-build-a-single-agent-skill-that-works-in-claude-code-codex-990)）。
- 一个单独的"Skill 库"抽屉让 FAE 多一层操作，而且与"选哪个模型"是独立选项。两者独立容易出现"选了内部 qwen 模型，但启用了面向 Claude 的 Skill"这种不自洽的配置。
- AgentMix 用 `ToolAdapter` 结构描述每种工具的目录和运行时行为，通过 `tool-adapters.json` 随版本发布（AgentMix DESIGN §1.4）。这套数据结构可以直接复用。

## 决策

把 Skill 和 Agent 来源做成模型端点的一个附属配置，取名 **Skill Set**。

### 数据模型

```text
ModelEndpoint {
  id: "private/qwen2.5-32b-serverA"
  provider: "openai-compat"
  base_url: "https://..."
  model: "qwen2.5-32b"
  auth: cred://...
  skill_set_id: "claude-plus-portable"   // 新增
}

SkillSet {
  id: "claude-plus-portable"
  name: "Claude Code + 跨 Agent 便携"
  sources: [
    { adapter_id: "claude-code", scope: "user" },       // ~/.claude/skills/
    { adapter_id: "portable", scope: "user" },          // ~/.agents/skills/
    { adapter_id: "serux-builtin", scope: "builtin" },  // knowledge/skills/
    { adapter_id: "serux-org", scope: "org", path: "\\\\fileserver\\fae\\skills" },
  ]
  filters: { tags: ["troubleshoot"], platforms_match_device: true }
}

ToolAdapter {   // 复用 AgentMix 的结构
  id, display_name,
  default_paths: { user, project, builtin, org },   // 平台变量展开
  file_layout: "skill-md-dir",   // 枚举：skill-md-dir / rules-mdc / other
  purpose_hint: "troubleshoot" | "coding" | "mixed",
}
```

内置 `ToolAdapter` 清单以 YAML 文件形式随 Serux 发版，参考 AgentMix 的 `tool-adapters.json`。首批收录 Claude Code、Codex 新旧目录、Cursor、便携 `.agents/skills/`、Serux 内置、组织目录。Cursor 的 `.mdc` Rules 不在首批（见下节）。

### 交互

- 对话框顶部的模型选择器显示：模型名 + 来源徽章（例如 `qwen2.5-32b · 内部 · Skills: Claude+便携 · 24`）。
- 点徽章展开 Skill Set 侧面板：左边是本 Skill Set 的所有来源目录（检测到数量、启用状态），右边是过滤后的可用 Skill 列表。
- 默认来源按模型供应商推导，不需要 FAE 配置：

  | 模型供应商 | 自动加入的来源 |
  |---|---|
  | Anthropic（Claude） | Claude Code 全局和项目目录 |
  | OpenAI（GPT、Codex） | `~/.agents/skills/`、`~/.codex/skills/` 及对应项目目录 |
  | OpenAI 兼容、私有端点 | 便携目录 `~/.agents/skills/` |
  | 所有模型 | Serux 内置、组织目录、Serux 用户目录 |

  Cursor 不是模型供应商，它的目录不会被自动映射，FAE 需要时手动加入。
- 只按供应商绑定会出问题：SKILL.md 是纯文本，和模型无关。FAE 平时在 Claude Code 里写的 Skill，到了只能用内部模型的客户现场也要能用。所以模型选择器下方提供来源开关，一键加入其他来源，选择按设备记住。
- Skill Set 可在"设置 → Skill Set"里创建、克隆、改名。首次启动内置三套：
  - "全部排查类"（所有 troubleshoot 标签的 Skill，默认启用）
  - "仅 Serux 内置和组织目录"（给数据严格的客户用）
  - "空"（不加载外部 Skill）
- 设备档案可以覆盖 Skill Set。切模型时若新模型的 Skill Set 不同，状态栏横条提示："切换到 `<新 Set>`，已启用 `<n>` 个 Skill"。
- 对话里 AI 调用 `list_skills` 只看到当前 Skill Set 范围内的 Skill。

### 和 Cursor Rules 的边界

Cursor 的 Rules（`.mdc`）是写给 Cursor 内 agent 的编码约束，不是排查流程，首批不导入。以后需要时可以为 Rules 增加独立的 `file_layout: rules-mdc` 适配器，和 Skill 清单并列显示但分区。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| Skill Set 绑定模型（本决策） | 选模型自带来源配置，避免配置漂移。界面少一层 | 要维护 Skill Set 这层抽象 | 采用 |
| 独立的 Skill 库抽屉 | 简单直接 | 和模型选择不耦合，容易不自洽 | 未采用 |
| 把来源写进模型端点本身 | 最省一层 | 多个端点共享同一套来源时要重复配 | 未采用 |
| 按设备配，不跟随模型 | 设备维度直观 | 同一设备切模型时还要重设 | 未采用，保留"设备档案可覆盖"为逃生门 |

## 后果

- 新增工程项见 DESIGN.md F-LLM-08、F-AI-12、F-AI-13。
- 本 ADR 否决的是“用独立抽屉配置哪些来源生效”。欢迎页的“排障手册”（DESIGN.md §3.9）只浏览已有 Skill，不配置来源，不改变 Skill Set，与本决策不冲突（2026-11-19）。
- 内置适配器清单维护在 `profiles/tool-adapters.yaml`，是 Serux 自有数据文件，随版本发布，变更走代码评审。
- 首次启动时如果检测到本机有 Claude Code 全局目录，默认使用"全部排查类" Skill Set，并弹出一次性引导："在 Serux 启用这些 Skill 前，确认它们适用于在客户设备上排查。"

## 可逆性

Skill Set 只是来源配置的组合。要退回"单独抽屉"方案，只需给 Skill Set 管理面板增加一个与模型解耦的入口。

## 验证

- 单元：ToolAdapter YAML 解析，路径展开（Windows `%USERPROFILE%`、Ubuntu `~`）。
- UI：切换模型时 Skill 列表更新。徽章显示数量正确。
- 实机：在装有 Claude Code 的 Windows 机器上首次启动，确认默认 Skill Set 包含 `~/.claude/skills/` 且命中设备平台的 Skill 可见。
- 检查状态：待验证。

## 关联

DESIGN.md §3.6、§4.9.5、§4.10、F-LLM-08、F-AI-12、F-AI-13。ADR-0004、ADR-0015、ADR-0016。AgentMix DESIGN §1.4、§1.10。

## 消息来源

- [Codex Agent Skills](https://developers.openai.com/codex/skills/create-skill)
- [Codex CLI Skills 使用指南](https://itecsonline.com/post/codex-cli-agent-skills-guide-install-usage-cross-platform-resources-2026)
- [跨 Agent 的单 SKILL.md 实践](https://dev.to/tjsingh007/one-skillmd-every-agent-how-to-build-a-single-agent-skill-that-works-in-claude-code-codex-990)
- [Cursor Rules](https://cursor.com/docs/rules)
- [Cursor Skills](https://cursor.com/docs/skills)
