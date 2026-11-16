---
id: ARC-ADR-016
title: ADR-0016 从对话生成 Skill 采用"用户先点生成"的两阶段流程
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

# ADR-0016 从对话生成 Skill 采用"用户先点生成"的两阶段流程

## 状态

`proposed`，2026-11-15。维护者评审意见：对话结束后应由用户先点"生成 Skill"，再进入预览、编辑、保存。本 ADR 落实这个流程，并参考 AgentMix 的 Dry-run 预览（AgentMix DESIGN §1.12）、脚手架向导（§1.13）和 AI 强制 diff（AgentMix ADR-0018）的做法。

## 上下文与驱动因素

- 排查对话里包含大量试错、FAE 接管、具体客户值。直接把时间线导出成 Skill 会把噪声和客户敏感值一并带进去。
- 需要让 FAE 对"哪些步骤成为 Skill 一部分"有明确的控制。隐式自动保存不符合"AI 是 augmentation，不是 autopilot"的原则（见 AgentMix ADR-0018）。
- 预览和保存要能分别做：有时 FAE 排查完还要先导出报告、再整理 Skill。

## 决策

分三步，每步由用户动作触发，没有隐式写磁盘。

1. **生成（Generate）**。FAE 在 AI 面板点"生成 Skill"。Serux 收集本任务的 `action.*` 和 `skill.loaded` 事件，产出一份内存里的草稿（`SkillDraft`），包括候选步骤清单、frontmatter 初稿、建议抽取的变量。此步不写磁盘。
2. **预览（Preview）与编辑**。弹出"存为 Skill"抽屉（DESIGN.md §3.6 扩展）。左列候选步骤，每条有"保留 / 改为说明 / 跳过"。右列是 SKILL.md 预览，变量以 `$NAME` 形式标出。frontmatter 的 `name`、`description`、`platforms`、`console_states`、`risk_hint` 由对话内容推断，全可编辑。FAE 关闭抽屉时草稿保留在本设备工作区内存中，重新打开可继续。
3. **保存（Save）**。预览抽屉底部三个动作：保存、保存并重放验证、只存草稿。
   - 保存：按 §4.9.5 的来源优先级写到默认目录（未配置时为用户目录），返回新 Skill 的路径。
   - 保存并重放验证：先把草稿保存为"未发布"文件（扩展名或 frontmatter 标 `status: draft`），在当前设备上按 Skill 走一遍，每步仍走正常审批。全部通过后把状态改为 `published`。失败的步骤在抽屉里标出，FAE 修改后再发布。
   - 只存草稿：写入本地草稿目录（`<CONFIG_DIR>/drafts/`），不加入 Skill 库。后续从"草稿"入口继续编辑。

### 自动挑选规则

- 默认选中：成功的 R0、R1 动作。AI 用于支撑结论的 `read_terminal` 调用。FAE 显式"有用"标记过的回答。
- 默认跳过：失败的动作、FAE 直接接管改过的动作、权限被拒的动作、R2 动作、任何含凭据值的动作。
- 允许手动加入 R2，但预览抽屉上显著提示："该步会把 R2 动作写进 Skill。调用时仍按 R2 审批，但 Skill 自身的存在会让后续 FAE 更容易触发高风险操作。"

### 变量抽取

- 自动识别：IP、端口、路径、CAN 接口名、服务名、设备号这些高频被参数化的值。识别方式是在本次对话里出现次数少、且符合已知格式的字串。
- 预览给出替换建议：原值 → 建议变量名，FAE 可改名或拒绝。
- 不自动抽取：命令中的开关（例如 `-c 3`）、错误码、固定常量。

### 借鉴 AgentMix 的做法

- 写入前先预览（AgentMix DESIGN §1.12 Dry-run）：保存前列出将创建或覆盖的文件路径和大小。同名 Skill 已存在时显示新旧内容的 diff，FAE 选择覆盖、另存为新名或取消（AgentMix ADR-0018 强制 diff）。
- AI 写的内容单独标色（AgentMix DESIGN §1.3）：预览里由 AI 起草的 `description`、步骤说明用不同底色显示，FAE 改过的部分去掉底色。
- 生成前校验（AgentMix DESIGN §1.13 向导原则）：`name` 只允许小写字母、数字、连字符，不超过 64 字符。`description` 用"当……时使用"的写法说明触发场景。正文控制在 5000 token 以内，长资料放 `references/`。校验结果在预览底部列成清单，未通过的项阻止保存。

### 来源溯源

每个保留的步骤在生成的 SKILL.md 里注释原事件 ID 和会话 ID。保存 Skill 时在 `SkillDraft` 里也写回这些信息，从 Skill 库点"看来源"能跳回当时会话（如果会话还在本机）。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 三步"生成 → 预览 → 保存"（本决策） | 用户手动触发，噪声可见可去，保留草稿 | 多一步操作 | 采用 |
| 一键自动生成并保存 | 最少操作 | 把试错也写进 Skill，复用价值差。不符合 RL-04 的保守原则 | 未采用 |
| 只给 AI 的回答做总结，不收命令 | 最简单 | 最有价值的部分（命令、顺序、结果）会丢 | 未采用 |
| 每次动作后让 FAE 标"这步有用" | 逐步确认，噪声少 | 频繁打扰 FAE | 未采用，保留"有用"标记作为辅助 |

## 后果

- 新增工具、事件、工程项见 DESIGN.md §4.9.7、F-AI-10、F-AI-11、AC-21、AC-22。
- `<CONFIG_DIR>/drafts/` 是新的本地路径，草稿的生成和保存写入审计（`skill_draft.generated`、`skill.saved`）。
- 存成 Skill 默认位置的策略：有组织目录就存组织目录，否则存用户目录。这利于团队积累，个人微调时可以手动改。
- 重放验证会在 FAE 当前的设备上重新跑命令，耗时取决于步骤数。界面标明"将在当前设备执行 N 条命令"。

## 可逆性

生成、预览、保存都在 `serux-agent` 内。调整自动挑选规则或变量抽取算法不改外部接口。

## 验证

- 单元：时间线事件流 → `SkillDraft` 的转换按分类规则产出正确的选中集。
- 回放：三段录制好的会话（含失败动作、含变量、含 R2 动作），输出 Skill 与手写样例对齐。
- 实机：在 Thor 上做一次以太网排查，走"生成 → 预览 → 保存并重放验证"全流程，观察每步的审批提示与结果（AC-21、AC-22）。
- 检查状态：待验证。

## 关联

DESIGN.md §3.6、§4.9.5、§4.9.7、F-AI-10、F-AI-11、AC-21、AC-22。ADR-0015、ADR-0017。AgentMix DESIGN §1.12、§1.13。AgentMix ADR-0018。
