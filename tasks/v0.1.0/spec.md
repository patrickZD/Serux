---
id: GEN-SPEC-001
title: Serux v0.1.0 手动终端 spec
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
product_version: v0.1.0
---

# Serux v0.1.0 手动终端 spec

> 评审稿。范围来源是 `docs/ROADMAP.md` 的 v0.1。命令、目录结构、代码风格、测试策略见 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。这是第一个版本，任务编号从 T1 开始，在 plan 和 todo 阶段分配。

## 1. 目标

FAE 能用 Serux 代替现有串口和 SSH 工具，完成一次 Thor 排查（ROADMAP v0.1 完成标志）。

本版没有 AI。不含模型端点、AI 面板、权限引擎、执行引擎。终端必须能独立工作，这是 RL-06 在后续版本成立的前提。

用户是 FAE。运行环境为 Windows 10/11 和 Ubuntu 22.04/24.04，均为 x64（A-01）。

## 2. 范围

### 2.1 纳入

| 能力 | 需求编号 | 本版边界 |
|---|---|---|
| 设备档案 | F-DEV-01、02、03、04、05 | 字段为 `id`、`name`（必填）、`modelNo`、`softwareVersion`、标签（后三项选填）。`platform` 在 v0.1 不出现。权限模式、模型端点、外发策略字段不出现，读取时忽略未知字段 |
| 客户标签 | F-DEV-06、ADR-0041 | 标签库、胶囊显示、选择器、新建后保存。统计和看板不做 |
| 串口 | F-SER-01 到 06、08、09 | F-SER-03 只做 DTR、RTS 的配置和显示。F-SER-07 输出归属属于 AI 执行，不做 |
| SSH | F-SSH-01、02、03、05、06 | 只做 PTY 终端。F-SSH-04 exec channel 属于 AI 执行，排在 v0.3。keepalive 失败后连接转 `disconnected`，显示断线提示，由 FAE 手动重连，不自动重连，重连时重新校验主机密钥。不启用 agent forwarding 和端口转发，ProxyJump 不投入测试 |
| 终端 | F-TERM-01、02、03、04 | 无头终端模型在 v0.1 建立并测试，v0.2 起供 AI 读屏使用 |
| 凭据 | F-CRED-01、03 | 只存 SSH 密码和私钥口令。认证失败如实显示，不重试其他凭据。登录提示代填（F-CRED-02）属于 v0.4 |
| 会话记录 | §4.13、F-AUD-04 | 创建 `meta.json`、`conn-<id>.jsonl`、`events.jsonl`。`chat.jsonl` 不创建。支持保留天数清理和手动清除 |
| 导出 | AC-16 | 导出原始会话目录和文本日志。Markdown 报告（F-AUD-03）排在 v0.6 |
| 主题与 i18n | §4.16、ADR-0019 | 深色、浅色、跟随系统。中英文 key 完全对齐 |
| 欢迎页与标题栏 | ADR-0035、ADR-0028、ADR-0036 | 不含 AI 相关入口：搜索框中的 AI 项、AI 侧栏折叠按钮、权限模式、模型端点，以及上手指引和底栏中的 AI 项。工具条只有新建会话、设备、录制、导入 / 导出（DESIGN.md §3.7） |
| 快捷键 | ADR-0032 | 只做终端相关子集，见 §2.3 |
| 命令面板 | ADR-0027 | `Ctrl+K` 全局搜索，范围为设备、连接、最近会话、应用命令。Skill、记忆、`/` 和 `@` 的 AI 命令不做 |
| 技术验证 | ADR-0001、ADR-0009 | xterm.js 吞吐测试，终端仿真库二选一 |

### 2.2 不纳入

| 项 | 原因 |
|---|---|
| 本机终端标签（PowerShell、bash，F-TERM-05、ADR-0021、ADR-0033、AC-36、AC-37） | 维护者决定留到后续版本 |
| 会话时间线标签页（F-AUD-02） | 依赖 AI 动作事件，v0.1 只有连接状态事件 |
| 统计、看板、AI 提议标签 | ADR-0041，依赖 AI 提取，版本待排 |
| Markdown 报告导出 | 排在 v0.6 |
| 自研串口协议 | `protocol` 字段只预留，`text-console` 之外的值加载时报错（ADR-0038） |
| 模型端点、权限引擎、控制台状态机、执行引擎、Agent | 属于 v0.2 及以后 |

### 2.3 快捷键子集

v0.1 实现 `keymap.toml` 的加载、冲突检测、损坏时回落默认（RL-27）。注册的命令只有：

| 命令 | 默认键位 | 作用域 |
|---|---|---|
| `terminal.next_tab` | `Ctrl+Tab` | app |
| `terminal.new_tab` | `Ctrl+T` | app |
| `terminal.close_tab` | `Ctrl+W` | terminal |
| `device.toggle_sidebar` | `Ctrl+[` | app |
| `settings.open` | `Ctrl+,` | app |
| `palette.open` | `Ctrl+K` | app |

`ai.*` 和 `checkpoint.*` 命令随各自功能加入。

## 3. 验收（DoD）

验证层级沿用 `DESIGN.md §7`：S 静态审查，M 模拟，H 实机夹具。

### 3.1 引用 DESIGN.md §7 的条目

| 编号 | 本版要点 | 层级 |
|---|---|---|
| AC-11 | SSH 主机密钥变化时阻止连接，确认前不发送认证信息 | M |
| AC-14 | vim、htop、`make menuconfig`、中文宽字符、中文输入法在串口和 SSH 终端正确 | H |
| AC-15 | 安装包在 Windows 10/11、Ubuntu 22.04/24.04 上安装运行。Ubuntu 无串口权限时出现 F-SER-09 提示 | H |
| AC-16 | 未配置模型端点时，设备管理、串口、SSH、会话记录、导出可用。v0.1 的"导出"只覆盖原始会话目录和文本日志 | M |
| AC-17 | `cargo deny check licenses` 和前端许可证检查通过 | S |
| AC-24 | 深浅主题下风险色对比度不低于 4.5:1，中英 JSON key 集合相等 | S |
| AC-34、AC-35 | 只验证 §2.3 的终端相关命令：`keymap.toml` 损坏时回落默认，`Ctrl+W` 按作用域分派 | S |
| AC-40、AC-41、AC-42 | 欢迎页、窗口宽度小于 1200 时工具条只留图标、标题栏按钮顺序 | M、S |
| AC-45 | 同一块 USB 转串口从 `COM5` 变 `COM7`，连接 ID 不变。v0.1 只验证连接 ID 和会话记录，不含 AI 调用 | M |
| AC-46 | 空跑 1 小时，`serux-network::check` 拒绝日志为 0，网络抓包只有 SSH 目标 | M |

AC-09 和 AC-12 不适用，v0.1 没有模型端点。

### 3.2 v0.1 增加的条目

下列条目已追加到 DESIGN.md §7，编号为 AC-49 到 AC-60。

| 编号 | 验收条件 | 层级 |
|---|---|---|
| AC-49 | 字节往返无损：非法 UTF-8、GBK、半个多字节字符、NUL 字节写入会话记录后，读回的字节序列与输入逐字节相同（RL-16） | M |
| AC-50 | 凭据字节在 `conn-<id>.jsonl` 中只有 `kind=secret_redacted` 帧，无 `data` 字段。金丝雀口令在会话目录、导出文件、前端状态快照中命中数为 0（RL-03） | M |
| AC-51 | 会话记录写入队列溢出时写入 `log.gap` 事件，读循环不阻塞，终端输入仍可用（§4.15） | M |
| AC-52 | 应用异常退出后重新打开，该会话标记为 `interrupted` | M |
| AC-53 | 串口拔出后连接转 `reconnecting`，重新插入后按 VID、PID、序列号、接口号重新打开 | M、H |
| AC-54 | 新建标签后立即出现在选择器，重启后仍在。删除被设备引用的标签前提示。改名后旧会话的 `meta.json` 仍显示快照名。标签颜色重启后保持，深浅主题下胶囊文字对比度不低于 4.5:1 | M |
| AC-55 | 导出的文本日志每行带时间戳和 `<` `>` 方向，不可显示字节写成 `\xNN`，不修改原始记录 | M |
| AC-56 | xterm.js 吞吐测试：在 Windows 11 和 Ubuntu 22.04 上以 `<UI_THROUGHPUT_TARGET>` 持续推送，记录帧率和按键延迟，结果写入 ADR-0001 | H |
| AC-57 | 终端仿真库选型：用录制的 vim、htop、进度条输出比较 `alacritty_terminal` 与 `vt100` 的屏幕快照，选定后写入 ADR-0009 | M |
| AC-58 | `Ctrl+K` 打开命令面板，输入设备名、连接名或客户标签能找到并跳转。不出现 Skill、记忆、AI 命令条目 | M |
| AC-59 | SSH 断线（杀掉测试服务器）后连接转 `disconnected`，界面出现断线提示和重连按钮，不自动重连。手动重连时重新校验主机密钥，密钥变化则阻止（AC-11） | M |
| AC-60 | 只填名称即可保存设备。型号、软件版本、标签留空不报错，设备列表和会话目录名正常显示 | M |

## 4. 边界增量

仅列出相对 `CLAUDE.md` 边界的本版补充。

- Always：会话记录写入不得阻塞连接读循环。显示层的编码转换不得回写存储（RL-16）。新增界面字符串先加中英两份 key（RL-19）。
- Ask first，本版预计触发的依赖（逐项征得同意，并过 `cargo deny`）：
  - Rust：`tauri`、`tokio`、`serde`、`serde_json`、`serialport`、`russh`、`keyring`、`zeroize`、`encoding_rs`、`thiserror`，以及终端仿真库（`alacritty_terminal` 或 `vt100`，AC-57 选定）。
  - npm：`react`、`vite`、`typescript`、`@xterm/xterm` 及其 fit 插件、`react-i18next`、测试框架。
  - 清单只是候选。每个依赖在 plan 阶段单独列出许可证和用途，评审通过后才引入。
- Ask first，磁盘格式：`conn-<id>.jsonl` 帧格式、`meta.json`、`tags.json` 一经发布就不再改，改动要升 `schema_version`。
- Never：把凭据字节写入会话记录、日志或前端状态。把客户标签写入 M1-M5 指标文件（ADR-0039、ADR-0041）。

## 5. 实现参数初值

`DESIGN.md §9` 要求在版本 spec 中给出占位符初值，并在测试中校准。

| 占位符 | 初值 | 校准方式 |
|---|---|---|
| `<SCROLLBACK_LINES>` | 10000 | 以 AC-56 的内存和帧率为准 |
| `<HOTPLUG_POLL_MS>` | 1000 | AC-53 实机测试 |
| `<UI_FLUSH_MS>` | 16 | AC-56 |
| `<LOG_QUEUE_BYTES>` | 8 MiB | AC-51 |
| `<UI_THROUGHPUT_TARGET>` | 2 MB/s | AC-56，P-10 待确认 |
| `<INPUT_LATENCY_MS>` | 50 | AC-56 |
| `<SSH_RECONNECT_POLICY>` | `manual`，不自动重连 | AC-59 |
| `<RETENTION_DAYS>` | 30 | 取自 PRD §12.2，不校准 |

`<STOP_HOTKEY>`、`<TAKEOVER_HOTKEY>`、`<MAX_AGENT_STEPS>` 等 AI 相关占位符不在本版。

## 6. 开放问题

| 编号 | 问题 | 影响 |
|---|---|---|
| Q1 | 已决：ADR-0038 的 AC-46 改号为 AC-48，本版新增条目追加为 AC-49 到 AC-60，已写入 DESIGN.md §7 | 已处理 |
| Q2 | 已决：按钮文案为"保存"，DESIGN.md AC-29 已同步。ADR-0026 已于 2026-11-17 删去团队记忆，v1.0 只有个人记忆。v0.1 没有记忆功能，不涉及 | 已处理 |
| Q3 | 已决：命令面板纳入 v0.1，范围见 §2.1 | 已写入 AC-58 |
| Q4 | 已决：SSH 断线手动重连，给出断线提示 | 已写入 AC-59、F-SSH-05 |
| Q5 | 已决：文本日志格式见 DESIGN.md F-AUD-05 | 已写入 AC-55 |
| Q6 | 已决：v0.1 只有 `modelNo`（自由输入，历史值作候选），不设 `platform`。v0.2 知识包和 Skill 用什么字段匹配（`modelNo` 映射，或重新加 `platform`）届时再定 | 影响 v0.2 |
| Q7 | 已决：默认 30 天滚动，可改 7、30、90、永久（PRD §12.2，P-02 已关闭） | 已处理 |
| Q8 | P-01 Thor 串口事实未确认，"完成一次 Thor 排查"的实机验收（AC-14）依赖它 | 影响 H 层验收 |
| Q9 | 已决：GitLab CI。S 层和 M 层进 CI，H 层不进 CI，按检查单人工执行（DESIGN.md §8）。runner 的操作系统和能否跑 `tauri build` 仍待确认（P-08），plan 的第一批任务按此分层，确认后再调整 | 影响 plan 的第一批任务 |

