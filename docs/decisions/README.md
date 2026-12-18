---
id: ARC-ADRINDEX-001
title: Serux 决策记录索引
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
---

# Serux 决策记录索引

一个文件记录一个决策，文件名为 `NNNN-slug.md`。已有 ADR 的理由不改写，范围变化时新增 ADR 替代旧 ADR，并在双方的 `supersedes`、`superseded_by` 中互相引用。

状态含义：`accepted` 已由维护者确认，`proposed` 待评审。

| 编号 | 决策 | 状态 | 日期 |
|---|---|---|---|
| [ADR-0001](0001-tech-stack-rust-tauri.md) | 技术栈采用 Rust + Tauri 2 + TypeScript | accepted | 2026-11-09 |
| [ADR-0002](0002-host-platforms.md) | FAE 电脑平台为 Windows 与 Ubuntu x64 | accepted | 2026-11-09 |
| [ADR-0003](0003-dependency-license-policy.md) | 依赖许可证准入清单 | accepted | 2026-11-09 |
| [ADR-0004](0004-llm-provider-adapters.md) | 模型接入采用 Anthropic 与 OpenAI 兼容双适配器 | accepted | 2026-11-09 |
| [ADR-0005](0005-layered-permission-model.md) | 权限模型采用模式、风险等级、分层规则三层结构 | proposed | 2026-11-09 |
| [ADR-0006](0006-console-profiles.md) | 多控制台支持由控制台配置文件数据驱动 | proposed | 2026-11-09 |
| [ADR-0007](0007-serial-sentinel-completion.md) | 串口 Linux shell 用起止哨兵界定命令输出 | proposed | 2026-11-09 |
| [ADR-0008](0008-ssh-russh-exec-channel.md) | SSH 使用 russh，AI 命令走独立 exec channel | proposed | 2026-11-09 |
| [ADR-0009](0009-headless-terminal-model.md) | 后端维护无头终端模型供 AI 读屏 | accepted | 2026-11-18 |
| [ADR-0010](0010-credential-fill-by-reference.md) | 凭据由 Serux 代填，AI 只持有凭据引用 | proposed | 2026-11-09 |
| [ADR-0011](0011-writer-lease-and-takeover.md) | 每条连接单一写入者，FAE 可随时接管 | proposed | 2026-11-09 |
| [ADR-0012](0012-append-only-audit-log.md) | 审计记录采用本地追加写 JSONL 与哈希链 | proposed | 2026-11-09 |
| [ADR-0013](0013-frontend-react-vite.md) | 前端采用 React + Vite | proposed | 2026-11-09 |
| [ADR-0014](0014-redaction-scope-secrets-only.md) | 脱敏只覆盖凭据与密钥，网络标识和设备标识原样发送 | accepted | 2026-11-10 |
| [ADR-0015](0015-local-skills-and-sidebar.md) | 本地排查 Skill 作为 AI 可加载过程，Serux 面板实时展示执行过程 | proposed | 2026-11-11 |
| [ADR-0016](0016-save-as-skill-flow.md) | 从对话生成 Skill 采用"用户先点生成"的两阶段流程 | proposed | 2026-11-15 |
| [ADR-0017](0017-skill-sources-follow-model.md) | Skill 和 Agent 来源跟随选中模型自动检索 | proposed | 2026-11-15 |
| [ADR-0018](0018-host-probe-tool.md) | 本机环境读取用 host_probe 工具统一入口 | proposed | 2026-11-15 |
| [ADR-0019](0019-theme-and-i18n.md) | 主题与 i18n：默认深色，支持浅色和自适应，中英双语 | proposed | 2026-11-15 |
| [ADR-0020](0020-agent-sdk-parity.md) | 不内嵌 Agent SDK，但功能对标 Claude Agent SDK | proposed | 2026-11-15 |
| [ADR-0021](0021-host-terminal-tab.md) | 内嵌本机原生终端作为设备工作区的一类标签 | proposed | 2026-11-15 |
| [ADR-0022](0022-host-shell-exec.md) | 本机执行通道 host_shell 与 host_write | proposed | 2026-11-15 |
| [ADR-0023](0023-hooks.md) | Hook 扩展点（五个事件，可阻止或升级） | proposed | 2026-11-15 |
| [ADR-0024](0024-mcp-client.md) | MCP 客户端支持 | proposed | 2026-11-15 |
| [ADR-0025](0025-skill-git-sync.md) | Skill 的 Git 同步（默认 PR） | proposed | 2026-11-15 |
| [ADR-0026](0026-ai-written-memory.md) | AI 自写记忆系统（参考 Claude Code memdir） | proposed | 2026-11-15 |
| [ADR-0027](0027-risk-ui-and-command-palette.md) | 风险等级 UI 内部化 + 命令面板 | proposed | 2026-11-15 |
| [ADR-0028](0028-title-bar-and-window-chrome.md) | 自绘标题栏与窗口外壳 | proposed | 2026-11-15 |
| [ADR-0029](0029-network-capability.md) | 联网能力分层与未来扩展口子 | proposed | 2026-11-15 |
| [ADR-0030](0030-checkpoint-rollback.md) | 对话 Checkpoint 与回退（三级作用域；`conv` 作用域 accepted，`local`、`full` 仍 proposed） | accepted | 2026-11-26 |
| [ADR-0031](0031-concurrent-sidebar-chats.md) | 同一终端标签下的多个 AI 对话（侧栏页签）：存储沿用 `conversations/`，写入权按动作持有，键位和开关按 v0.3.1 修订（取代原稿的接管方案） | accepted | 2026-11-16 |
| [ADR-0032](0032-keyboard-shortcuts.md) | 快捷键机制（命令注册表 + 作用域分派） | proposed | 2026-11-16 |
| [ADR-0033](0033-pwsh-native-embed.md) | PowerShell 本机终端走原生 PTY，不自制输入 | proposed | 2026-11-16 |
| [ADR-0034](0034-selection-ask-ai-scope.md) | 选中即问 AI 的作用范围（终端输出类区域，非输入框；v0.3 内联对话口径） | accepted | 2026-11-26 |
| [ADR-0035](0035-welcome-and-session-hub.md) | 首次启动欢迎屏与会话工具条 | proposed | 2026-11-16 |
| [ADR-0036](0036-titlebar-button-order.md) | 标题栏按钮顺序与设置入口位置（修订 ADR-0028） | proposed | 2026-11-16 |
| [ADR-0037](0037-ai-end-to-end-automation.md) | AI 端到端自动化操作串口和 SSH（否决建议级） | proposed | 2026-11-16 |
| [ADR-0038](0038-connection-naming.md) | 连接与串口命名规则 | proposed | 2026-11-16 |
| [ADR-0039](0039-no-telemetry.md) | 遥测立场：零外发 | proposed | 2026-11-16 |
| [ADR-0040](0040-sandbox-independent-of-model-provider.md) | 使用第三方 API 不等于把沙盒也外包 | proposed | 2026-11-16 |
| [ADR-0041](0041-customer-tags-and-local-stats.md) | 客户标签与本地月度统计（6 色色板由 ADR-0053 修订） | proposed | 2026-11-17 |
| [ADR-0042](0042-observe-execute-button.md) | 只读模式下建议命令的"执行"按钮 | accepted | 2026-11-26 |
| [ADR-0043](0043-ai-backend-architecture.md) | AI 后端架构：操作与事件协议、只读工具的类型保证、受类型约束的出口 | proposed | 2026-11-21 |
| [ADR-0044](0044-ai-web-tools.md) | AI 联网搜索与网页读取：客户端工具与外发约束（`web_fetch` 直连一条由 ADR-0052 修订） | accepted | 2026-11-22 |
| [ADR-0045](0045-plugin-and-workflow-extension.md) | 插件与工作流扩展体系：声明式插件包、封闭步骤类型的工作流、经权限引擎的设备动作 | proposed | 2026-11-22 |
| [ADR-0046](0046-conversation-history-and-resume.md) | 对话历史与恢复：对话不绑连接，独立目录，从 chat.jsonl 重建 | proposed | 2026-11-22 |
| [ADR-0047](0047-open-links-in-system-browser.md) | 在系统浏览器里打开链接：窄命令、双端校验、陌生域名先确认 | accepted | 2026-11-22 |
| [ADR-0048](0048-drop-first-send-consent.md) | 去掉向 cloud 端点首次外发的确认框，脱敏、预览和审计保留（修订 RL-08） | accepted | 2026-11-23 |
| [ADR-0049](0049-local-terminal-isolation.md) | 本机终端的隔离、审计口径与独立标识（修订 ADR-0021、ADR-0033、ADR-0034、ADR-0038） | accepted | 2026-11-24 |
| [ADR-0050](0050-save-ssh-password.md) | SSH 登录成功后询问是否保存密码，并作为本机终端文字引用的脱敏比对来源 | accepted | 2026-11-25 |
| [ADR-0051](0051-serial-login-password.md) | 串口 login 的密码来源与保存 | proposed | 2026-11-26 |
| [ADR-0052](0052-web-tools-via-proxy.md) | 联网工具经用户配置的 HTTP 代理，修订 RL-24 | proposed | 2026-11-26 |
| [ADR-0053](0053-tag-hue-palette.md) | 客户标签改用 24 色相色盘，磁盘存色相编号（修订 ADR-0041） | proposed | 2026-11-26 |
| [ADR-0054](0054-tag-custom-hue.md) | 客户标签色相改为 0 到 359 度，色盘保留为快捷选择，加滑块（修订 ADR-0053） | accepted | 2026-11-29 |
| [ADR-0055](0055-feishu-integration.md) | 接入飞书：应用机器人身份，Rust 直接调用开放平台 HTTPS，AI 可自行发送（修订 RL-13、RL-24，新增 RL-31） | proposed | 2026-11-28 |
| [ADR-0056](0056-multi-agent.md) | 代理运行：主代理按计划把任务派给专家代理并行执行，共享代理看板，按交付物验收；排查测试先行，代理按职能划分，案例库（新增 RL-32） | proposed | 2026-11-28 |
| [ADR-0057](0057-team-knowledge-ssot.md) | 团队数据以 GitLab 上的一个仓库为唯一来源（知识、产品目录、客户清单），问题状态以飞书缺陷表为准，个人数据只在本机（修订 RL-13、RL-24、DESIGN §4.9.4） | proposed | 2026-11-28 |
| [ADR-0058](0058-sudo-grant.md) | sudo 一次授权：本对话内对只读命令自动放行并代填密码，串口和 SSH 都做（补 RL-03、RL-02 的落实） | proposed | 2026-11-29 |
| [ADR-0059](0059-custom-instructions.md) | 自定义指令：内置系统提示词之外，团队、个人、设备三层补充文字，对话内字节固定 | proposed | 2026-11-29 |
| [ADR-0060](0060-cross-protocol-switch-keeps-context.md) | 跨协议换端点保留对话上下文：从本对话记录按新协议重建，失败才开新对话（修订 DESIGN §4.9.10 不变量 6） | accepted | 2026-11-29 |
| [ADR-0061](0061-endpoint-model-list.md) | 端点下挂多个模型：获取模型列表、勾选放行、`/model` 按模型切换（`endpoints.toml` 升到 schema 2） | accepted | 2026-11-29 |
| [ADR-0062](0062-conversation-bound-to-a-terminal-tab.md) | AI 对话绑定一个终端标签：AI 只读写这一个连接，切换标签侧栏跟着换，没有标签或本机终端用通用对话（修订 DESIGN §3.6 方案 A） | proposed | 2026-11-30 |
| [ADR-0063](0063-images-in-ai-chat.md) | AI 对话里的图片：0.3.0 收 PNG、JPEG、WebP、GIF，发送前按消息弹确认框列出每张图，端点声明 `vision`，像素不落盘（RL-08 措辞已限定） | accepted | 2026-12-01 |
| [ADR-0064](0064-attachment-file-access.md) | 附件文件的访问规则：Rust 持有文件、窗口只拿令牌，大文件按需读（128 MiB 上限，消息里只放开头 40 行） | proposed | 2026-11-30 |
| [ADR-0065](0065-skill-loading-first-version.md) | Skill 加载第一版：个人和内置两个目录、`/<name>`、`load_skill`、列表进 `<serux_context>`、不读 `risk_hint`（部分取代 ADR-0015、ADR-0017） | accepted | 2026-12-02 |
| [ADR-0066](0066-field-feedback-additions.md) | 实测反馈追加项：内联 R0、切模式放行卡片、排队、任务清单、/aside、上下文自动读取 | accepted | 2026-12-03 |
| [ADR-0067](0067-openai-reasoning-effort.md) | OpenAI 兼容适配器支持思考力度（`reasoning_effort`）与推理内容（`reasoning_content`） | accepted | 2026-12-06 |
| [ADR-0068](0068-inline-login-credentials.md) | login 工具接受内联凭据：可选 username + password 参数，密码执行后脱敏（放松 RL-03） | proposed | 2026-12-06 |
| [ADR-0069](0069-link-another-device-conversation-with-at.md) | 用 `@` 把另一个终端标签（含其他设备）关联进当前对话，AI 可同时操作两边，权限和审批按目标设备判定（扩展 ADR-0062 B2、B6） | accepted | 2026-12-18 |
| [ADR-0070](0070-read-pdf-tool.md) | `read_pdf` 工具：用 pdfium-render 读 PDF 文字与版面、渲染页面图片供视觉模型，不做 §4.11 类别替换但剥离凭据，页面图片逐张确认（对 RL-08 的例外） | accepted | 2026-12-10 |
| [ADR-0071](0071-local-terminal-bottom-dock.md) | 本机终端放进底部面板，作为“AI”之外的第二页（修订 ADR-0021 的呈现方式） | proposed | 2026-12-10 |
| [ADR-0072](0072-external-agent-interop.md) | Serux 与外部 Agent（Codex、Claude Code 等）的打通：委派与被调用；2026-12-13 修订为“外部 Agent 用自己的 Harness，设备工具经 Serux 的 MCP，设备权限仍由 Serux 控制” | proposed | 2026-12-13 |
| [ADR-0073](0073-auto-update-check.md) | 启动后检查更新：GitHub Releases 的 `latest.json`，签名校验，修订 RL-13、RL-24（新增 `Purpose::Update`） | accepted | 2026-12-17 |
| [ADR-0074](0074-skill-draft-edit-export.md) | Skill 沉淀、编辑与导出（v0.3.1）：从当前对话生成草稿、纯文本编辑并校验、保存到个人目录、导出到 Claude Code / Codex / Cursor 目录（v0.3.1 子集，取代 ADR-0016 大部分内容） | proposed | 2026-12-18 |
