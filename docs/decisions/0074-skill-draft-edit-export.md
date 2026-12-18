---
id: ARC-ADR-074
title: ADR-0074 Skill 沉淀、编辑与导出（v0.3.1）：从当前对话生成草稿、保存到个人目录、导出到其他平台的 Skill 目录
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

# ADR-0074 Skill 沉淀、编辑与导出（v0.3.1）：从当前对话生成草稿、保存到个人目录、导出到其他平台的 Skill 目录

## 状态

`proposed`，2026-12-18。待维护者批准三项：设计方案、导出的目标平台清单、磁盘格式。批准前不改 `DESIGN.md` 和代码。本 ADR 在 v0.3.1 范围内取代 ADR-0016 的大部分内容（见“与 ADR-0016 的关系”）。

## 上下文

- ADR-0016（2026-11-15，`proposed`）设计了“生成 → 预览 → 保存”三步流程：从任务的 `action.*` 和 `skill.loaded` 事件收集步骤，预览抽屉里逐条保留、跳过、改为文字说明，抽取 `$NAME` 变量，保存、保存并重放验证、只存草稿（`<CONFIG_DIR>/drafts/`），每步带来源注释，同名覆盖前看 diff。`DESIGN.md` §4.9.7、F-AI-10、F-AI-11、AC-21 按它写成，一直没有实现。
- ADR-0065（2026-12-02，`accepted`）实现了 Skill 加载的第一版：只读两个目录（`<SERUX_HOME>/skills/` 和 `knowledge/skills/`），按 Agent Skills 规范解析 `SKILL.md`，frontmatter 规则、大小上限、符号链接规则都已定下并有测试。该 ADR 写明“Serux 只读，不创建、不写”。
- ADR-0016 依赖的几样东西在 v0.3.1 里没有或变了：
  - 话题机制只在 `docs/ROADMAP.md`“话题功能的分期”里，T1 排在 v0.6，`DESIGN.md` §3.1.6 只有“设备 / 话题”占位。没有话题卡、任务与尝试、手工结论，也就没有“话题级”的材料可收集。
  - 组织目录（`serux-org`）、Skill Set、`tool-adapters.yaml` 由 ADR-0017 规划，ADR-0065 已把它们推到 v0.6。v0.3.1 只有个人目录和内置目录。
  - “保存并重放验证”要在当前设备上重跑命令，重放本身是另一套东西（审批、记录、失败处理），v0.3.1 没有对应设计。
- `serux-types` 的 `EventType` 里已有 `skill_draft.generated`、`skill.saved`（0.3.0 定义，从未写入），`is_conversation_event` 不含这两个。
- T195 的验收要求：从对话总结生成 Skill 草稿；用户可编辑后保存；可导出到其他平台的 Skill 格式；草稿生成走现有脱敏路径，凭据不进 Skill（RL-03、RL-23）；Skill 里的脚本不在本地自动运行（RL-17）；每条数据流有审计事件。
- 现有可复用的路径：`serux-agent::redact::TextRedactor` 与 `serux_store::chat::holds_secret`；`chat_log::start_request`（`holds_secret` 检查 → 写 `llm.request` → 发请求）；`resume::rebuild` 与 `aside::finished_prefix`（从 `chat.jsonl` 重建已结束回合的消息）；`skills::frontmatter::parse`（校验 frontmatter）；`SkillScanner`（按目录修改时间自动重扫）；`code_save` 的保存对话框写法。

## 决策

### 范围（v0.3.1）

| 编号 | 决定 |
|---|---|
| D1 | 只从**当前对话**生成草稿，不跨对话、不跨设备、不按话题汇总。材料是当前对话里已结束的回合。话题级汇总留给 v0.6 的 T1（话题卡、对话归属话题、手工结论），到时复用本 ADR 的生成、编辑、保存路径，只换材料来源。 |
| D2 | 只产出 `SKILL.md` 一个文件。v0.3.1 不生成 `references/`、不生成脚本文件；草稿里出现的脚本按正文里的文字原样保存，不在本地运行（RL-17）。 |
| D3 | 保存只写个人目录 `<SERUX_HOME>/skills/<name>/SKILL.md`。不写组织目录（v0.3.1 没有）。写完后 `/skills` 列表和模型选择器里的 Skill 分组能看到新 Skill。 |
| D4 | 不做“保存并重放验证”、不做“只存草稿”到磁盘、不做质量评分、不做逐步骤的保留/跳过/重新生成、不做变量自动抽取表、不做来源注释和“看来源”。草稿关掉抽屉后留在内存里，重开能继续编辑；应用退出即丢。这些都不写进 v0.3.1 的 `DESIGN.md` 行为，ADR-0016 的相关条目在 v0.3.1 范围内不生效。 |

### 入口与界面

| 编号 | 决定 |
|---|---|
| D5 | 入口在 `/skills` 菜单顶部一行“从本对话生成 Skill”。当前对话没有已结束的回答时灰显，下方一句话写原因。不加 AI 面板头部的常驻按钮（头部已有 4 个动作，原型图没有这一项）。 |
| D6 | 点“从本对话生成 Skill”后，在 AI 面板右侧区域打开“存为 Skill”抽屉（占 AI 面板宽度，不弹独立窗口）：上半是纯文本编辑框，内容是完整 `SKILL.md`（frontmatter 加正文）；下方是校验结果和按钮“重新生成”“保存”“导出…”“关闭”。生成中显示“正在生成”和“停止”。编辑框是普通多行文本输入，不渲染 Markdown 或 HTML（RL-15）。 |
| D7 | 关闭抽屉时草稿留在该对话的内存里，再次点入口时直接打开已有草稿，不重新请求模型。切换终端标签再切回来草稿还在；对话被删除或应用退出后草稿消失。 |
| D8 | “重新生成”用同一份材料重新请求模型，结果替换编辑框内容，覆盖前先确认（编辑框有未保存的修改时）。生成可随时“停止”，停止后保留上一份草稿。 |

### 草稿生成

| 编号 | 决定 |
|---|---|
| D9 | 生成是一次用户触发的模型请求，不带工具（模型看不到设备，也不能读写文件）。用当前对话选中的端点和模型。请求体由两部分组成：一段固定的系统提示（要求模型输出一份符合 Agent Skills 规范的 `SKILL.md`，含 `name`、`description`，正文是可复用的排查步骤），以及一段按时间顺序写成的对话材料。模型输出是纯文本，只当草稿内容，由本地校验。 |
| D10 | 材料取自当前对话 `chat.jsonl`：用 `resume::rebuild` 重建消息，截到最后一个已结束回合（`finished_prefix` 的规则）；`feedback` 行不进材料。包含 FAE 的提问、AI 的文字回答、工具调用名和参数（命令文字）、工具结果文字。图片附件不进材料。材料上限 `<SKILL_DRAFT_INPUT_MAX>`（120 KiB，按 UTF-8 字节）；超出时从最早的回合开始丢，保留最近的回合，系统提示里说明材料被截断。 |
| D11 | 材料进请求前走现有脱敏路径：整段材料文字过 `TextRedactor::redact_with_stats`（与普通回合同一个 redactor，同一份设备凭据表），再用 `holds_secret` 复查请求体；脱敏出错或复查命中时不发送，写 `llm.error`（`category` 沿用现有取值），抽屉提示一句话（RL-08）。 |
| D12 | 发送前先写 `llm.request`（payload 增加 `purpose`，见“磁盘格式”），写不进去就不发送（RL-10）。请求经 `serux-network::check` 的 `model` 用途，与其他模型请求同一条路。模型返回后，先用 `holds_secret` 检查草稿全文，命中已知凭据时丢弃草稿并提示，不显示、不保存（RL-03）。检查通过后写 `skill_draft.generated`，写不进去就不显示草稿。 |
| D13 | 生成失败（网络错、超时、被限流、模型输出为空）时抽屉显示失败原因（§4.9.14 的错误类别），保留上一份草稿（如果有）。不自动重试。 |

### 编辑、校验与保存

| 编号 | 决定 |
|---|---|
| D14 | 编辑框里改的是最终写入的字节。校验用加载器同一套规则（§4.9.5）：首行 `---` 的 frontmatter 能被 `serde-saphyr` 解析；`name` 1–64 字符、`a-z0-9-`、不以 `-` 开头结尾、不含 `--`、等于保存时的目录名；`description` 去空白后 1–1024 字符；`metadata.version` 可省，写了就要合法（≤32 字符）；全文 ≤ `SKILL_FILE_MAX`（64 KiB）；合法 UTF-8。`risk_hint`、`allowed-tools` 等其他键保留原样写入，加载时照旧忽略（RL-17）。 |
| D15 | 保存前另过 `holds_secret`（全文，对当前已知的设备凭据）：命中时拒绝保存，提示一句话，不写文件（RL-03、RL-23）。校验或凭据检查不过时“保存”不可用，下方列出未通过的项。 |
| D16 | 保存写 `<SERUX_HOME>/skills/<name>/SKILL.md`，`name` 取校验后的 frontmatter `name`，目录不存在就创建，目录名不合法就拒绝（不新建任意名字的目录）。写临时文件到同一目录再改名替换。`skills/` 目录、`<name>` 目录或 `SKILL.md` 是符号链接或重解析点时拒绝（沿用 §4.9.5 的符号链接规则）。 |
| D17 | 同名已存在时先确认，不静默覆盖：个人目录已有 `<name>/SKILL.md` 时提示“将覆盖已有的 Skill <name>”；只有内置目录有同名时提示“将覆盖内置 Skill 的显示”（个人目录优先于内置，是 §4.9.5 的既有规则）。确认后才写。不做 diff 视图。 |
| D18 | 写文件前先写 `skill.saved`，写不进去就不写文件（与 `feedback.set` 相同的做法）。写文件失败时提示一句话，草稿留在编辑框里。写成功后 Skill 扫描器按目录修改时间自动重扫，前端收到保存结果后刷新 `/skills` 列表。 |
| D19 | 保存后抽屉不关闭，按钮变为“导出…”可用。保存成功时抽屉顶部提示一句话，附 Skill 名称。 |

### 导出

| 编号 | 决定 |
|---|---|
| D20 | 导出把个人目录里已保存的 Skill 目录复制到目标位置：目标目录下建 `<name>/`，复制该 Skill 目录内所有普通文件（不含符号链接，层级不超过 §4.9.5 的读取范围）。文件内容逐字节不变，不转换格式：各平台用的都是 Agent Skills 的 `SKILL.md`。导出只写文件，不调用任何外部程序，不运行脚本（RL-17）。 |
| D21 | 导出入口两处：保存后的抽屉里点“导出…”；`/skills` 列表里个人来源的 Skill 行有“导出…”动作。内置 Skill 不能导出（只读，复制它没有意义）。草稿未保存时“导出…”不可用，先保存。 |
| D22 | 目标平台清单（需要批准）：Claude Code `~/.claude/skills/<name>/`；Codex `~/.agents/skills/<name>/`（ADR-0017 的便携目录，也是 Codex 的新目录）；Cursor `~/.cursor/agents/skills/<name>/`（ADR-0017 所列）；以及“选择文件夹…”：用系统的文件夹选择对话框选一个目录，写 `<所选目录>/<name>/`。这些目录都在用户主目录下，由用户在界面里逐个点击导出，不是常驻扫描或自动同步；Serux 自己的加载仍只读 `<SERUX_HOME>/skills/` 和 `knowledge/skills/`（ADR-0065 不变）。 |
| D23 | 目标位置已有 `<name>/SKILL.md` 时先确认覆盖，提示目标平台名和将被覆盖的文件名；用户取消则不写。目标平台目录不存在时创建。导出前先写 `skill.exported`，写不进去就不导出。导出失败（无权限、磁盘满）时提示一句话，已复制的部分文件不回滚，再次导出会覆盖。 |
| D24 | 导出路径只由固定的平台根目录（用户主目录下的固定子路径）加校验过的 `name` 拼成，不接受前端传入任意路径；“选择文件夹…”的路径来自系统对话框返回值，只用于这一次导出。没有 AI 工具能触发导出或写这些目录。 |

### 与 ADR-0016 的关系（v0.3.1 范围内）

| ADR-0016 内容 | v0.3.1 | 说明 |
|---|---|---|
| 用户先点“生成”再预览、编辑、保存的三步流程 | 保留 | 入口改到 `/skills` 菜单（D5），没有独立“预览”步，直接进可编辑的草稿 |
| 从任务事件自动挑选步骤、逐条保留/跳过/重新生成 | 不做（D4） | 材料改为对话全文交给模型；步骤取舍由 FAE 在编辑框里改 |
| 变量抽取 `$NAME` | 不做（D4） | 模型可以自己在正文里写变量，Serux 不识别、不管理 |
| 质量评分、AI 起草底色、来源注释和“看来源” | 不做（D4） | |
| 保存并重放验证、`status: draft/published` | 不做（D4） | 加载器不认 `status` 字段，写了也按普通正文处理 |
| 只存草稿到 `<CONFIG_DIR>/drafts/` | 不做（D4） | 草稿只在内存（D7） |
| 保存到默认来源目录（组织目录优先） | 改（D3） | v0.3.1 只有个人目录 |
| 同名覆盖前看 diff | 改为确认（D17） | |
| 校验规则（name、description、正文大小） | 保留并沿用加载器规则（D14） | |
| 审计 `skill_draft.generated`、`skill.saved` | 保留并定义 payload | 另加 `skill.exported` |

## 磁盘格式（需要批准）

### 文件

| 项 | 写法 | 为空或不存在时 |
|---|---|---|
| 个人 Skill `<SERUX_HOME>/skills/<name>/SKILL.md` | v0.3.1 起由“保存”写入，内容是编辑框里的字节（UTF-8）。目录 `<name>` 按需创建，目录里 v0.3.1 只写 `SKILL.md` 一个文件。`DESIGN.md` §4.13.4 的“只读，v0.3.1 不创建、不写”改为“默认只读；只有 FAE 点‘保存’时写入（ADR-0074），AI 工具不写”。 | 目录不存在等于没有这个 Skill |
| 草稿 | 不落盘，只在内存（D7）。`<CONFIG_DIR>/drafts/` 在 v0.3.1 不创建、不使用。 | 不适用 |
| 导出 `<目标根>/<name>/…` | 复制个人 Skill 目录里的普通文件，逐字节不变。目标根见 D22。不写 `SERUX_HOME`。 | 不适用 |

### 审计事件

以下事件都写进当前对话目录的 `events.jsonl`，`actor` 为 `user`，`connection_id` 省略，写入层照统一做法加 `device: null` 和 `conversation_id`。`is_conversation_event` 加 `SkillDraftGenerated`、`SkillSaved`、`SkillExported`。payload 不含正文、文件名、路径和凭据。

| 事件 | 何时写 | payload | 为空时 |
|---|---|---|---|
| `llm.request`（改） | 草稿生成请求发送前。普通回合加 `"purpose": "turn"`，草稿生成加 `"purpose": "skill_draft"`，此时 `turn` 为 `null` | 原有键不变：`{ "endpoint_id", "model", "bytes", "redaction_hits", "turn", "purpose" }`。读取方不认识 `purpose` 时按 `turn` 处理；旧记录没有这个键按 `turn` 处理 | 都写出 |
| `llm.error`（改） | 草稿生成失败时，payload 加 `"purpose": "skill_draft"`；普通回合加 `"purpose": "turn"` | 原有键加 `purpose` | 都写出 |
| `skill_draft.generated` | 模型返回且 `holds_secret` 通过后，显示草稿之前 | `{ "conversation_id", "source": "conversation", "name": <从草稿 frontmatter 解析出的 name，解析不出为 null>, "turns": <纳入材料的已结束回合数> }` | `name` 解析不出时为 `null`，其余键都写出 |
| `skill.saved` | 写 `SKILL.md` 之前 | `{ "conversation_id", "name", "version": <`metadata.version` 或 null>, "bytes": <写入字节数>, "sha256": <文件字节的小写十六进制>, "replaced": "none" 或 "personal" 或 "builtin" }` | `version` 没写时为 `null` |
| `skill.exported`（新事件类型） | 复制文件之前 | `{ "conversation_id", "name", "version": <或 null>, "target": "claude-code" 或 "codex" 或 "cursor" 或 "folder", "files": <复制的文件数>, "bytes": <复制的总字节数>, "replaced": <true 或 false> }`。不记目标路径；“选择文件夹…”也只记 `"folder"` | `version` 没写时为 `null` |

每条信息流对应的记录：草稿生成 = `llm.request`（`purpose: "skill_draft"`）+ `skill_draft.generated`（失败时 `llm.error`）；保存 = `skill.saved` + 写入 `SKILL.md`；导出 = `skill.exported` + 写入目标目录；之后 AI 加载新 Skill 时照常写 `skill.loaded`。

## 不做

- 不做话题级、多对话、跨设备汇总（v0.6 T1 之后）。
- 不做组织目录、Skill Set、从其他平台的目录导入（v0.6，ADR-0017）。
- 不做草稿落盘、草稿列表、只存草稿。
- 不做保存并重放验证、重放记录、`status: draft/published`。
- 不做步骤清单、变量抽取、质量评分、diff 视图、来源注释。
- 不做自动导出或同步到其他平台目录，不在启动时扫描其他平台目录。
- 不做脚本文件生成、脚本运行、Skill 安装。
- 不做内置 Skill 的编辑或删除。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 按 ADR-0016 原样做（步骤清单、变量、重放验证、草稿目录） | 功能完整 | 依赖的话题、组织目录、Skill Set 都没有；重放验证是另一套审批与记录设计；v0.3.1 规模放不下 | 未采用，v0.3.1 做子集（D1 到 D4） |
| 只给模型看 AI 的回答，不给工具调用和输出 | 材料小，泄露面小 | 最有复用价值的是命令、顺序和输出，丢了就只剩文字总结 | 未采用 |
| 材料先本地过滤（只留成功的 R0/R1 动作）再给模型 | 少些噪声 | 过滤要读 `action.*` 事件和回退折叠，规则复杂；对话里失败与试错本身就是排查经验的一部分 | 未采用，整段已结束回合都交给模型，FAE 在编辑框里删 |
| 生成走 `generate_skill_draft` 工具（§4.9.2 工具表） | 复用工具通道 | 工具通道是给 AI 在回合内用的，要进模型上下文并受工具循环管理；草稿生成是用户触发的独立请求，不需要工具 | 未采用，改为独立的用户触发请求；§4.9.2 该行在批准后改为“不适用” |
| 草稿落盘到 `<CONFIG_DIR>/drafts/` | 退出后还能找回 | 多一个目录格式和清理规则；v0.3.1 草稿由一次生成就能得到，丢了可以再生成 | 未采用，草稿只在内存 |
| 导出写成单个 `SKILL.md` 文件由用户自己放 | 不碰主目录外的路径 | 用户要自己建目录，且其他平台的目录约定容易放错 | 未采用，按平台固定根目录复制（D22） |
| 导出到 `.agents/skills/` 作为唯一便携目标 | 一个目录多个工具能读 | 不是所有工具都认；用户明确要“导出到其他平台的 Skill 格式” | 未采用，列平台清单加“选择文件夹” |
| 启动时扫描并显示其他平台目录里的 Skill | 方便对照 | 超出 v0.3.1 只读两个目录的范围（ADR-0065），改动加载范围 | 未采用 |

## 失败情况

- 脱敏出错、`holds_secret` 命中、`llm.request` 或 `skill_draft.generated` 写不进去：不发送或不显示，抽屉里一句话，草稿保持上一份。
- 模型输出不是合法 `SKILL.md`（没有 frontmatter、name 不合法）：照常显示在编辑框里，校验结果列出未通过项，FAE 改到通过才能保存。
- 设备输出里写了诱导文字，模型把它写进 Skill 正文或 `risk_hint`：Skill 正文按不可信内容处理（ADR-0065 D8），加载时照常显示，其中的命令经 Serux 工具发送并按当前风险分类判定，`risk_hint` 和 `allowed-tools` 不生效（RL-17）。导出到其他平台后由其他平台自己的规则约束，Serux 不负责。
- 保存时目标目录是符号链接、没有写权限、磁盘满：拒绝或失败，一句话提示，草稿留在编辑框。
- 导出时目标平台目录不存在：创建；没有权限或磁盘满：提示失败，部分文件可能已写入，再次导出会覆盖。
- 对话在生成中被删除或应用退出：请求随之中断，不产生草稿。

## 对红线的影响

不新增、不放宽任何 RL。RL-03：材料先脱敏再进模型，草稿和保存内容过 `holds_secret`；审计 payload 不含正文和路径。RL-08：走同一个 redactor，脱敏出错不发送。RL-10：`llm.request`、`skill_draft.generated`、`skill.saved`、`skill.exported` 都先写事件再做对应动作。RL-13：不新增网络目标，草稿生成走用户配置的模型端点（`model` 用途）。RL-15：编辑框是纯文本，不渲染 HTML。RL-17：不运行脚本，不写 Skill 里的脚本文件，校验沿用加载器规则，`risk_hint` 不生效。RL-19：新界面文字走 `t()`，颜色用 `--srx-*`。RL-23：草稿和保存都不产生记忆候选。

## 可逆性

生成、校验、保存、导出都在 `serux-agent`（生成、校验）和 `src-tauri` 的命令层（保存、导出）；前端只编辑文本和调命令。撤回本 ADR 只需去掉入口和命令，已保存的 `SKILL.md` 是规范格式，加载器继续能读。`skill.exported` 事件和 `purpose` 键是追加，旧记录照常读。

## 验证（实现阶段）

- 单元：材料收集只取已结束回合、跳过 `feedback` 行、超限从最早的回合丢；校验规则表驱动覆盖 name、description、version、大小、BOM 各边界，与加载器共用同一组用例；`holds_secret` 命中时拒绝保存和丢弃草稿。
- 模拟：`MockProvider` 返回正常草稿、非法 frontmatter、含已知凭据的草稿三种情况；脱敏器出错时不发请求；`llm.request` 的 `purpose`、`skill_draft.generated`、`skill.saved`、`skill.exported` 的 payload 键和“写不进去就不动作”各有用例；保存后扫描器能看到新 Skill，同名覆盖内置和个人目录各一例；导出复制到临时目录，内容逐字节一致，符号链接不复制，目标已存在时未确认不写。
- 前端：`npm test` 覆盖入口灰显、抽屉打开/关闭/保留草稿、校验失败禁用保存、同名确认、导出确认。
- 实机：Thor 上做一次以太网排查，走“生成 → 编辑 → 保存 → `/skills` 看到 → 导出到 Claude Code 目录 → 在 Claude Code 里能看到该 Skill”全流程（AC-21、AC-22 按本 ADR 改写）。
- `GATE`：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`npm run lint`、`npm run typecheck`、`npm test`、`npm run check:i18n`、`npm run check:contrast`。

## 待维护者批准

1. **设计方案**：D1 到 D19。要点：只从当前对话生成；生成是一次不带工具的用户触发模型请求，材料是已结束回合，走现有脱敏路径；草稿在纯文本编辑框里改，按加载器规则校验，`holds_secret` 拦截凭据；保存到 `<SERUX_HOME>/skills/<name>/SKILL.md`，同名先确认；不做话题汇总、重放验证、草稿落盘、变量抽取、来源注释（v0.6 再议）。
2. **导出的目标平台清单**：D22。Claude Code `~/.claude/skills/`、Codex `~/.agents/skills/`、Cursor `~/.cursor/agents/skills/`、“选择文件夹…”。都是复制 `SKILL.md` 等普通文件，不转换格式。
3. **磁盘格式**：`<SERUX_HOME>/skills/<name>/SKILL.md` 由只读改为可由“保存”写入；草稿不落盘；`llm.request`、`llm.error` 加 `purpose` 键；定义 `skill_draft.generated`、`skill.saved` 的 payload；新增 `skill.exported` 事件类型；`is_conversation_event` 加这三个。

## 关联

DESIGN.md §3.6、§4.9.2、§4.9.5、§4.9.7、§4.13.4、F-AI-10、F-AI-11、AC-21、AC-22。ADR-0016、ADR-0017、ADR-0065。`docs/ROADMAP.md`“话题功能的分期”T1。
