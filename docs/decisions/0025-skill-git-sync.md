---
id: ARC-ADR-025
title: ADR-0025 Skill 的 Git 同步（默认 PR）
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

# ADR-0025 Skill 的 Git 同步（默认 PR）

## 状态

`proposed`，2026-11-15。维护者确认 Skill 要作为 SSOT 跟 GitHub 同步，默认走 PR。

## 上下文

- Skill 是团队资产。个人目录能积累，但共享必须有一个 SSOT。
- Git 是团队已有的协作工具，走 PR 能让 Skill 变更经过 review。

## 决策

### 组织目录绑定 Git

- `<ORG_SKILLS_DIR>` 可以是本地目录，也可以是 Git URL + 分支（默认 `main`）。
- 首次启动 clone 到 `<CONFIG_DIR>/org-skills/<repo-slug>/`，`skills/` 和 `memory/` 是同一仓库的两个子目录。v1.0 只同步 `skills/`，`memory/` 的同步随团队记忆功能一起启用（ADR-0026 2026-11-17 修订）。
- 拉取：按设置周期（默认 1 小时）或手动。本地干净时 fast-forward。有未提交改动时暂停自动拉取，状态栏标红点。

### 保存走 PR

- FAE 在 Serux 里保存 Skill（§4.9.7） → 在本地 `skill/<slug>-<timestamp>` 分支上 commit → 弹"创建 PR"对话框。
- PR 对话框显示：标题（可改）、描述（AI 从 Skill 描述和会话摘要生成）、文件 diff、目标仓库和分支。
- 点"创建 PR"调用 `gh pr create` / `glab mr create`，走系统凭据存的 token（§4.12）。
- PR 合并后本地分支自动清理。

### 冲突

- 拉取时同名 Skill 冲突：UI 显示两份内容的 diff，FAE 选"用远端"、"用本地"、"手动合并"。
- 同一 Skill 的本地 WIP 和远端更新冲突，默认阻止拉取，提示 FAE 先处理 WIP。

### 个人目录

- 个人目录（`<CONFIG_DIR>/skills/`）不自动推。"提升到组织目录"按钮触发 cherry-pick + PR。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 默认 PR（本决策） | 变更经过 review，合规清楚 | 多一步 | 采用 |
| 默认直接 push | 快 | 组织仓库里积累脏内容 | 未采用 |
| 让 FAE 手动用 git | 零实现 | 失败率高，使用门槛高 | 未采用 |
| 云端私有 Skill 市场 | 跨组织分享 | 需独立服务 | v1.0+ 再评估 |

## 后果

- 新增工程项：DESIGN.md §4.9.11、F-SKILL-01、AC-29。
- 实现用 `git2` crate（libgit2 的 Rust 绑定，LGPL 有例外条款，许可证走 ADR-0003 复核）。gh/glab CLI 依赖通过 PATH 检测，不随 Serux 分发。
- 网络访问走 ADR-0029 的 `limited` 白名单：仅允许配置的 Git 远端 host。

## 可逆性

组织目录可以仍是纯本地目录。Git 绑定是额外能力，去掉只影响同步面板。

## 验证

- 单元：PR 对话框的字段生成、冲突 diff、WIP 阻止拉取。
- 实机：本机起一个小 GitHub 仓库，完整走一次 Skill → PR → 合并 → 另一台拉取流程。
- AC-29。

## 关联

DESIGN.md §4.9.11、F-SKILL-01。ADR-0003、ADR-0015、ADR-0016、ADR-0029。
