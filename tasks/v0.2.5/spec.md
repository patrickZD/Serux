---
id: GEN-SPEC-004
title: Serux v0.2.5 本机终端 spec
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
product_version: v0.2.5
---

# Serux v0.2.5 本机终端 spec

> 维护者 2026-11-24 评审通过。范围来源是 `docs/ROADMAP.md` 的 v0.2.5，§2 的四项取舍和 §7 的 Q1、Q2 由维护者 2026-11-24 选定，Q3、Q4 按倾向执行。命令、目录结构、代码风格、测试策略见 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.2.1 的 T94，从 T95 起。新增验收编号从 AC-145 起，AC-123 到 AC-144 已被后续版本占用。

## 1. 目标

FAE 在 Serux 窗口里打开 PowerShell、cmd、WSL（Windows）或 bash（Ubuntu）标签，和串口、SSH 标签并排，直接跑 `ping`、`ipconfig`、`arp -a` 这类本机命令，不用再切到别的终端窗口。历史命令、补全、`Ctrl+C` 由 shell 自己处理（AC-36）。

AI 看不到也操作不了这些标签：工具列表、`<serux_context>`、读取工具里都没有本机终端。它的键入和输出不写盘，不进审计、会话记录和导出。只有 FAE 选中一段输出、点“问 AI”或“发送到对话”之后，这段文字才作为用户消息的一部分，脱敏后发给模型。

本版排在 v0.3 之前，原因见 ROADMAP：隔离规则（RL-20、RL-26）要在 AI 能执行任何动作之前落地并有测试。本版 AI 仍然没有任何能发字节的工具。

用户是 FAE。平台按 PRD：Windows 10 1809 及以上和 Windows 11，Ubuntu 22.04 和 24.04，只支持 x64。

## 2. 已定的取舍（维护者 2026-11-24）

现有文档在审计、引用和设备归属上互相矛盾：ADR-0021、DESIGN §4.17、RL-20 写的是不审计、不进脱敏管线；ADR-0033、ADR-0034、RL-26、AC-37 写的是审计 `source=human-pty`、审计里的字节要脱敏。本版按下表统一。T95 把它写成 ADR-0049，并修订表中列出的条目。

| 编号 | 问题 | 决定 | 被修订的条目 |
|---|---|---|---|
| D1 | 本机终端要不要审计 | 键入和输出不写盘、不审计、不进脱敏管线，只在窗口里有回滚缓冲。FAE 显式发送的选区作为用户消息的一部分，按 RL-08 脱敏后发出，随请求正文记进对话的 `chat.jsonl`，提示词里的来源标 `human-pty` | RL-26 的“审计 `source=human-pty`”改为指对话记录里的来源标记；AC-37 改口径（§4.1）；ADR-0033 的“审计”一条作废 |
| D2 | PTY 用什么实现 | 引入 `portable-pty`：Windows 用 ConPTY，Linux 用 `openpty`。Serux 自己的代码不写 `unsafe` | 无。许可证和传递依赖在实现第一步用 `cargo deny` 核实 |
| D3 | 选区引用怎么取文字 | `Send.refs` 增加一种文字引用：窗口把选中的文字传给后端，后端把它当作用户在输入框里打的字处理（脱敏、大小上限），不从会话记录回读 | “后端不信任窗口传来的文字”（DESIGN §4.9 的 `Send` 一行、`ui/src/ai/references.ts` 文件头）只对这一种引用放宽，数字引用不变 |
| D4 | 标签属于哪台设备 | 不属于任何设备。设备栏单列“本机”一组。选中本机终端标签时，AI 面板显示“没有设备”，这个标签也不算“已打开的设备连接” | ADR-0021 的“显示在当前设备工作区里”改为本条 |

RL-18 的“MUST NOT 新增任意本机 shell 执行入口”约束的是 AI 读取本机环境的路径。本机终端只由 FAE 驱动，ADR-0021 已经这样区分过。ADR-0049 在 RL-18 里补一句限定，不放宽它对 AI 的约束。

## 3. 范围

### 3.1 纳入

| 能力 | 出处 | 本版边界 |
|---|---|---|
| 启动项 | §4.17、ADR-0021 | Windows：`pwsh.exe`（在 `PATH` 上才列出）、Windows PowerShell、cmd，以及每个已安装的 WSL 发行版，名为 `WSL (<distro>)`。Ubuntu：`$SHELL`，没有时依次用 `/bin/bash`、`/bin/sh`。找不到的程序不列出。起始目录是用户主目录，环境变量继承 Serux 进程 |
| PTY 与字节流 | ADR-0033、D2 | 新 crate `serux-pty`，实现 `ByteLink`。窗口尺寸变化同步给 PTY，输出按 UTF-8 送窗口。复用 `Sessions::attach` 和 `stream_to_ui`（键入、窗口重载后找回），不经过 `DeviceSessions`、`recording_pump`、`start_term_model` |
| 生命周期 | §3.1.16、§3.1.18 | 关闭标签时结束 shell 和它的子进程，退出应用时结束全部。关闭前确认沿用 §3.1.16，目标一行写程序名。shell 自己退出时显示结束提示块：写明退出码，按 R 重新启动同一启动项，按 Enter 关闭标签；没有“保存终端输出” |
| 入口 | §3.1.17、§3.7 | “新建会话”对话框加第三张卡片“本机终端”，选中后列出启动项。欢迎页和主页加“打开本机终端”，直接打开第一个启动项。菜单“会话”加“新建本机终端…”，命令面板加同名命令。没有设备时也能打开 |
| 标签与设备栏 | D4 | 标签默认名 `Local pwsh`、`Local powershell`、`Local cmd`、`Local bash`、`WSL (<distro>)`。设备栏单列“本机”一组 |
| 选区引用 | ADR-0034、D3 | 浮条的“问 AI”“发送到对话”，以及 `Ctrl+I`、`Ctrl+L`，生成文字引用卡片，卡片显示“Local pwsh · N 行”。提示词里把它包成不可信数据块，带 `source="human-pty"`。“问 AI”把卡片放进侧栏输入框；在选中行下方展开的内联对话仍排在 v0.3 |
| 隔离 | RL-20、RL-26、D1 | AI 工具、`<serux_context>`、`@` 引用菜单、导出、最近会话里都没有本机终端。`hasOpenConnection` 不把它算作设备连接。`check-deps.py` 规定只有 `serux-app` 能依赖 `serux-pty` |
| 状态栏 | §3.1.15 | 本机终端标签只显示收发字节数和会话数，不显示“文本/HEX”“显示编码”“时间” |
| 快捷键 | §4.19 | 用现有的 `focus:terminal` 作用域，键位和远端终端相同，不新增作用域（见 Q4） |
| 版本更新轮播 | §3.1.13 | 加一页介绍本机终端 |

### 3.2 不纳入

| 项 | 原因 |
|---|---|
| `config.toml` 的 `local_shell.enabled`、`local_shell.custom_programs` | 前者的使用方是组织策略，目前没有组织策略机制；后者是磁盘格式改动。所以 Git Bash、Cygwin 不在启动项里（见 Q2） |
| ADR-0033 的头部状态条（pid、上一条命令的退出码，读 `OSC 133`）和右键“打开所在目录” | 要解析 shell integration 序列，本版不做 |
| “问 AI”在选中行下方展开的内联对话 | ROADMAP 已排在 v0.3 |
| AI 驱动的本机执行 `host_shell`（ADR-0022） | 和本版无关，AI 仍然没有执行类工具 |
| 本机终端的会话记录、导出、最近会话 | D1 |
| 端点的模型列表（ROADMAP“尚未排入的事项”） | 不在 v0.2.5 范围。要并进本版，评审时说 |
| macOS | ADR-0002 |

## 4. 验收（DoD）

验证层级沿用 `DESIGN.md §7`、§8：S 是静态检查，M 是模拟，H 是实机。M 层起真实的 PTY，Linux runner 用 `/bin/sh`，Windows runner 用 `cmd.exe`。CI 不装 pwsh，也不依赖 WSL。模型用 `MockProvider`。

### 4.1 DESIGN.md §7 已有条目的本版口径

| 编号 | 本版口径 | 层级 |
|---|---|---|
| AC-13 | 不变：工具仍是三个读取工具加两个联网工具。本版补一条：打开本机终端后工具列表的字节快照不变 | M |
| AC-36 | 不变：`Ctrl+C` 中断、`↑` 恢复上一条命令、Tab 补全都由 shell 处理 | M（Linux `/bin/sh` 的 `Ctrl+C`）、H（pwsh、bash 全部） |
| AC-37 | 按 D1 改为：本机终端执行 `echo $env:MY_SECRET` 并关闭标签后，在 `SERUX_HOME` 下全文搜索这个值，命中 0。没有选中发送时，之后的模型请求正文里没有这段输出。选中发送时，请求正文里这段文字已经按 §4.11 脱敏 | M |
| AC-38 | 按 D3 改为：选中 `TcpTestSucceeded : False` 点“问 AI”，侧栏输入框上方出现文字引用卡片，来源是 `Local pwsh`。在侧栏输入框里选中文字不出现浮条。内联对话属于 v0.3 | M |
| AC-39 | 不变，本机 bash 和远端终端都要满足 | M |
| AC-84、AC-85 | 对话框里有三张卡片：“串口”“SSH”“本机终端”。数字键 1、2、3 分别对应。“本机终端”选中后列出启动项 | M |

### 4.2 新增条目

评审通过后由 T95 写进 DESIGN.md §7，之后以 DESIGN 为准。

| 编号 | 条目 | 层级 |
|---|---|---|
| AC-145 | 启动项探测：`pwsh.exe` 不在 `PATH` 上时不列出 pwsh，只列 Windows PowerShell 和 cmd；注册表里有两个 WSL 发行版时，列出两项 `WSL (<distro>)`；Ubuntu 上 `$SHELL` 为空时用 `/bin/bash`。探测在打开列表时进行，不启动任何进程 | M |
| AC-146 | 生命周期：本机终端里起一个长时间运行的子进程（Linux `sleep 600`，Windows `ping -t 127.0.0.1`），关闭标签后 2 秒内，shell 和附着在该终端上的进程都已退出。退出应用时，所有本机终端同样结束 | M、H |
| AC-147 | 尺寸：窗口尺寸变化后，shell 读到的行列数和 xterm 一致（Linux `stty size`，Windows `mode con`） | M（Linux）、H（Windows） |
| AC-148 | 隔离（RL-20）：同时开一个本机终端和一个设备连接。（1）`list_connections` 只列出设备连接；（2）`<serux_context>` 里没有本机终端；（3）用 `pty:` 开头的 id 调 `read_terminal`、`search_terminal` 都被拒绝，返回的错误和不存在的 id 相同；（4）`@` 菜单、导出窗口、最近会话里都没有本机终端。S 层：`check-deps.py` 规定只有 `serux-app` 能依赖 `serux-pty` | S、M |
| AC-149 | 文字引用（D3）：卡片上限 200 行、64 KiB，超过时浮条提示选区过大，不生成卡片。后端去掉换行和制表符以外的控制字符。提示词里一律标 `source="human-pty"`，窗口不能给它指定别的来源。脱敏出错时整条消息不发（RL-08）。发送前预览和大小确认把文字引用算在内 | M |
| AC-150 | 设备归属（D4）：只开本机终端时，AI 面板按没有设备处理：消息不带设备，“当前没有可用的设备连接”提示仍在，`@` 引用不可用。本机终端选区的“问 AI”“发送到对话”可用，因为它们不读设备 | M |
| AC-151 | shell 自己退出（`exit 3`）后，标签内出现结束提示块，写明“已退出，退出码 3”。按 R 用同一启动项重新启动，按 Enter 关闭标签。启动失败（探测之后程序被删）时，显示本地化原因，标签保持关闭状态，应用不崩溃 | M |
| AC-152 | 窗口重载后，本机终端标签恢复，shell 仍是原来的进程，重载前的输出从后端缓冲回放 | M |
| AC-153 | 互不影响（RL-05、RL-06）：本机终端持续大量输出时（Linux `yes`，Windows `dir /s C:\`），串口和 SSH 标签的按键延迟不超过 `<INPUT_LATENCY_MS>`。AI 回合运行时，本机终端照常响应 | M、H |

### 4.3 完成条件

- `CLAUDE.md` 里列出的 Rust、前端检查和各项门禁全部通过，包括 `cargo deny check licenses` 和 `check-deps.py`。
- §4.1、§4.2 的 M 层条目都有测试。
- 写好发布说明 `docs/release-notes/v0.2.5.md` 和实机检查单 `tests/hil/v0.2.5-checklist.md`。检查单由维护者执行，覆盖 Windows 11 + pwsh 7、Windows 10 + Windows PowerShell、Ubuntu 24.04 + bash 和一个 WSL 发行版。

## 5. 边界增量

- Always：本机终端的任何失败都只影响它自己的标签。PTY 读写在独立任务里，不和设备连接共用循环。字符串走 `t()`，颜色读 `--srx-*`。
- 依赖（D2 已批准）：`portable-pty` 只加在 `serux-pty`。实现第一步跑 `cargo deny check licenses` 和 `check-deps.py`，如果它的传递依赖里有许可证不在白名单上的 crate，或者有网络类 crate，就停下来问。Windows 专用依赖按现有做法用 `=` 钉版本。新 crate 要登记进 `check-deps.py`、`DESIGN.md §4.2` 和 `CLAUDE.md` 的目录结构。
- 磁盘格式：不改。不新增文件、字段和事件类型；文字引用的内容只出现在对话记录已有的请求正文里。plan 阶段如果发现需要改格式，先问。
- 接口：`Send.refs` 增加文字引用，`session_list` 的结果里增加本机终端。这些是窗口和后端之间的接口，不是磁盘格式。
- 凭据：本机终端不读、不存凭据。Q1 已批准：带本机终端文字引用的消息，脱敏时读取各设备已存的凭据值用于比对，只在后端内存中使用，用完即弃。
- Never：让 AI 工具、`<serux_context>`、Hook、MCP 拿到本机终端的 id 或内容。把本机终端的字节写进 `SERUX_HOME`。给 shell 注入环境变量、启动脚本或 shell integration 代码，不改 FAE 的 shell 配置。以管理员权限启动 shell。

## 6. 实现参数初值

| 参数 | 初值 | 依据 |
|---|---|---|
| 文字引用上限 | 200 行、64 KiB | 与 `record_window` 的 200 行、`LARGE_SEND_BYTES` 的 64 KiB 一致 |
| 关闭时等待 shell 退出 | 2 秒，超时强制结束 | AC-146 |
| 窗口重载回放的缓冲 | 沿用设备终端 `screen_stream` 的大小 | AC-152 |

## 7. 开放问题

| 编号 | 问题 | 倾向 | 影响 |
|---|---|---|---|
| Q1 | 选中本机终端标签时没有设备，脱敏器只有 §4.11 的通用规则和端点 key，没有设备凭据（自定义词已于 2026-11-24 停用，不在此列）。FAE 在本机执行 `sshpass -p <密码> ssh root@板子` 后，把这段选中发送，密码可能原样发出 | **已定（维护者 2026-11-24 批准）**：发送带本机终端文字引用的消息时，脱敏器额外装入所有设备档案里保存的凭据值，只用来比对，命中替换成占位符，不进提示词、不写日志；不访问任何设备 | AC-37、AC-149 的测试口径 |
| Q2 | Windows 上的 Git Bash 不在启动项里（`custom_programs` 本版不做），AC-39 的“bash 终端”在 Windows 上只有 WSL | **已定（维护者 2026-11-24）**：把 Git for Windows 默认安装路径下的 `bash.exe` 作为内置探测项，存在时才列出“Local Git Bash”，不改磁盘格式 | AC-145 |
| Q3 | ADR-0038 写 `pty` 是 `ConnectionKind` 的一种，§4.17 写本机终端不是 `Connection` | 本机终端用独立的 `LocalShellId`（字面量 `pty:<slug>`）。AI 读取路径的参数类型是 `ConnectionId`，它不接受 `pty:`，所以本机终端的 id 在类型上就传不进 AI 读取路径。`ids.rs` 里拒绝 `pty:` 的两个测试保留。ADR-0049 修订 ADR-0038 的这一条 | AC-148 |
| Q4 | 终端获得焦点时，Serux 仍然拦截 `Ctrl+T`、`Ctrl+K`、`Ctrl+Tab`、`Ctrl+[`、`Ctrl+]`、`Ctrl+W`；在 bash 里它们原本是交换字符、删到行尾、ESC、删词等。ADR-0032 规划过 `focus:pwsh` 作用域，但代码里没有 | 本版沿用现状：远端终端里的 bash 已经是同样的行为，FAE 可以在 `keymap.toml` 里改。冲突放到以后，远端和本机一起解决 | AC-36 |
