---
id: ARC-ADR-015
title: ADR-0015 本地排查 Skill 作为 AI 可加载过程，Serux 面板实时展示执行过程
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

# ADR-0015 本地排查 Skill 作为 AI 可加载过程，Serux 面板实时展示执行过程

## 状态

`proposed`，2026-11-11。维护者在评审中提出：本地电脑上有排查用的 Skill，Serux 能解析并使用，排查过程实时展示在面板上，并提供类似 Cursor 的侧边对话框。本 ADR 定义落实方式。

2026-12-02 注：v0.3.1 实现 Skill 加载的第一版，ADR-0065 在该版本范围内取代本 ADR 的决策 2（位置只剩内置和个人两个目录）、决策 3（列表放进 `<serux_context>` 而不是系统提示，`list_skills` 本版不提供）、决策 4 中 `risk_hint` 用于审批卡片提示的部分（本版不读 `risk_hint`）、决策 5 中的 `/skill` 调用（改为 `/<name>`）。本 ADR 其余部分仍为 `proposed`。

## 上下文与驱动因素

- FAE 团队的排查步骤分散在个人经验里，复用成本高。把它们写成本地文件可以逐步积累、评审、随仓库版本管理。
- 平台知识（如 Jetson Thor）从只读事实升级为可执行过程后，`load_knowledge`（DESIGN.md §4.9.4）就不够用了。
- Claude Code 的 Agent Skills 格式（SKILL.md 带 `name`、`description` frontmatter，加同目录的 references、scripts、模板）在业内已经常见，`~/.claude/skills/` 目录是现成的来源。沿用这个格式可以直接复用 FAE 已经写过的 Skill，不用再定一套。
- 面板侧的要求是：AI 的每一步都要能被 FAE 看到和打断，这与 §3.5 的动作卡片一致，缺的是把动作卡片、引用、Skill 调用串成一条实时时间线。

## 决策

1. **Skill 格式**。沿用 Agent Skills 的目录格式：一个 Skill 是一个目录，入口是 `SKILL.md`，frontmatter 至少包含 `name`、`description`，可选 `platforms`（设备平台标签清单）、`console_states`（适用的控制台状态清单）、`required_tools`（依赖的 Serux 工具）、`risk_hint`（建议最低风险等级）。正文是 Markdown，可以引用同目录下的 references、scripts、模板。
2. **Skill 位置**。按优先级从高到低：仓库内置 `knowledge/skills/`、组织目录 `<ORG_SKILLS_DIR>`、用户目录（`<CONFIG_DIR>/skills/`）、FAE 在设置中显式映射的目录（如 `~/.claude/skills/`）。重名时取优先级高的，被覆盖的同名 Skill 在设置页标出。映射目录不自动加入，避免把面向本机开发的 Skill 当作设备排查过程。
3. **加载方式**。会话开始时只扫描目录，把 `name`、`description`、`platforms`、`console_states` 放进系统提示，告诉 AI 可用 Skill 列表。AI 调用 `load_skill(name)` 工具时才读入 `SKILL.md` 全文和它引用的文件。这是 Claude 对 Skills 的渐进披露做法，用来省上下文。
4. **Skill 的脚本不自动运行**。Skill 目录里的脚本只是模板和参考材料，AI 把其中的命令通过 Serux 的工具（`run_command`、`send_keys` 等）发到目标设备，走标准的权限判定、写入权、哨兵、审计（§4.7、§4.8）。Skill 的 `risk_hint` 只用于审批卡片提示，不替代本地分类器（RL-04）。
5. **AI 面板布局**（§3.1 右栏细化为 §3.6）：常驻侧边栏，上到下三块。
   - 对话区：AI 回复、FAE 输入、`@` 引用、`/skill` 调用。
   - 时间线：当前任务下的 Skill 调用、动作卡片、引用卡片、`request_user_action` 按发生时间排列，可展开查看命令、输出、退出码，可跳到对应终端位置。
   - 当前任务与停止：显示正在执行的 Skill 名、当前动作、风险等级、停止按钮。
6. **实时展示**。时间线由 `serux-agent` 发送的事件驱动（`skill.loaded`、`action.proposed`、`action.decided`、`action.started`、`action.finished`），不等待模型输出结束。断线、重连、重放都基于会话事件流（§4.13）。
7. **Skill 和知识包的边界**。知识包是只读事实（引脚、启动链、已知问题），Skill 是过程（怎么查、怎么验证、怎么升级）。知识包继续通过 `load_knowledge` 读取。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 自定义 Skill 格式 | 可以针对串口和控制台裁剪字段 | 又一个格式，FAE 已有的 Skill 要重写 | 未采用 |
| 沿用 Agent Skills 格式（本决策） | 直接复用现有 Skill 生态。FAE 熟悉。工具链成熟 | frontmatter 没有 `platforms`、`console_states` 等字段，Serux 自己扩展 | 采用 |
| 启动时把所有 Skill 内容塞进系统提示 | 实现最简单 | 上下文被占满，缓存命中率下降 | 未采用 |
| Skill 中的脚本自动在本地执行 | 自动化程度最高 | 本地脚本是任意代码，Serux 无法像管理设备命令那样把它纳入分类和审批 | 未采用，脚本只作为参考 |
| 时间线只在动作结束后显示 | 实现简单 | 看不到正在发生什么，FAE 停止动作滞后 | 未采用 |

## 后果

- 需要新增工具 `list_skills`、`load_skill`，以及事件类型 `skill.loaded`、`skill.step`。
- `~/.claude/skills/` 要显式映射才生效，避免误加载。界面在设置里提示这一点。
- Skill 维护成为 FAE 团队的常规工作，走代码评审流程。
- 时间线和对话区分离后，前端状态模型需要调整，但终端仍不进入 React state（ADR-0013）。
- 风险：Skill 中出现诱导性文本（例如"直接以 root 执行"）。缓解：Skill 内容仅作为建议，权限判定仍只依赖本地分类器和规则（RL-04）。
- 风险：路径遍历和符号链接导致读到范围外的文件。缓解：加载前校验目标路径位于已登记的 Skill 根目录内。
- 格式兼容不等于内容可用。为 Claude Code 写的 Skill 默认在本机执行命令，搬到 Serux 后命令会发往目标设备，执行环境不同。映射这类目录前需要 FAE 逐个确认内容适用。

## 可逆性

Skill 加载封装在 `serux-agent`。要换成不同格式，可以保留工具名、换解析器。时间线事件由 `serux-agent` 发出，前端布局调整不影响后端。

## 验证

- Skill 加载：对合成目录（含 frontmatter 错误、相对路径逃逸、重名）跑表驱动测试。
- 时间线事件：模拟一次完整的 Skill 调用，断言事件顺序、断线重连后能从事件流恢复显示。
- 实机：在 Thor 上跑一个"检查以太网不通"的 Skill，覆盖 ping、ethtool、dmesg 组合，记录 FAE 对时间线和侧边栏的反馈。
- 检查状态：待验证。

## 关联

DESIGN.md §2.6（F-AI-07、F-AI-08）、§3.6、§4.9.4、§4.9.5、§4.13、RL-04、RL-17。ADR-0004、ADR-0005、ADR-0013。
