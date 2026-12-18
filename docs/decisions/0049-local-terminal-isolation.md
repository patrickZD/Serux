---
id: ARC-ADR-049
title: ADR-0049 本机终端的隔离、审计口径与独立标识（修订 ADR-0021、ADR-0033、ADR-0034、ADR-0038）
diataxis: explanation
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
adr_status: accepted
supersedes: null
superseded_by: null
---

# ADR-0049 本机终端的隔离、审计口径与独立标识（修订 ADR-0021、ADR-0033、ADR-0034、ADR-0038）

## 状态

`accepted`，2026-11-24。维护者评审 v0.2.5 spec 时选定 D1 到 D4、Q1、Q2，Q3 按倾向执行。本文统一已有文档在“本机终端是否审计”上的矛盾，并在 RL-18 加一句限定。RL-20 和 RL-26 只改措辞，不放宽它们对 AI 的约束。

## 上下文

已有文档对本机终端的说法互相矛盾：

| 来源 | 说法 |
|---|---|
| ADR-0021、DESIGN §4.17、RL-20 | 不进脱敏管线，不进会话记录，不参与审计 |
| ADR-0033、RL-26、AC-37 | 审计 `source=human-pty`，审计里的字节按 §4.11 脱敏 |
| ADR-0021 | 标签“显示在当前设备工作区里” |
| ADR-0038 | `pty` 是 `ConnectionKind` 的一种，连接 ID 写作 `pty:<slug>` |
| DESIGN §4.17 | 本机终端不是 `Connection` |
| RL-18 | 不新增任意本机 shell 执行入口 |
| DESIGN §4.9.9、`ui/src/ai/references.ts` 文件头 | 后端不信任窗口传来的文字，引用内容由后端从会话记录取 |

v0.2.5 要实现本机终端，实现前必须只剩一种说法。

## 决策

| 编号 | 决定 |
|---|---|
| D1 | 本机终端的键入和输出不写盘、不审计、不进脱敏管线，只在窗口里有回滚缓冲，后端有给窗口重载用的回放缓冲（内存）。FAE 显式发送的选区是用户消息的一部分：按 RL-08 脱敏后发出，随请求正文记进对话的 `chat.jsonl`，提示词里的来源标 `human-pty` |
| D2 | 用 `portable-pty` 实现 PTY：Windows 用 ConPTY，Linux 用 `openpty`。Serux 自己的代码不写 `unsafe`。新依赖只加在新 crate `serux-pty`。许可证和传递依赖在实现第一步用 `cargo deny check licenses` 和 `python -I tools/check-deps.py` 核实 |
| D3 | `Send.refs` 增加一种文字引用：窗口传选中的文字和标签名，后端把它当作用户在输入框里打的字处理（去控制字符、大小上限、脱敏）。来源由后端固定为 `human-pty`，窗口不能指定。数字引用的规则不变 |
| D4 | 本机终端标签不属于任何设备。设备栏单列“本机”一组。选中本机终端标签时，AI 面板按没有设备处理，该标签不计入“已打开的设备连接” |
| Q1 | 发送带文字引用的消息时，脱敏器额外装入所有设备档案里保存的凭据值，只用于比对，命中替换为占位符，只在后端内存中使用，用完即弃，不进提示词、不写日志、不访问任何设备。不带文字引用的消息不读这些凭据 |
| Q2 | Windows 上 Git for Windows 默认安装路径下存在 `bash.exe` 时，列出“Local Git Bash”。不改磁盘格式，`local_shell.custom_programs` 本版不做 |
| Q3 | 本机终端用独立的 `LocalShellId`（字面量 `pty:<slug>`）。AI 读取路径的参数类型是 `ConnectionId`，它拒绝 `pty:`，所以本机终端的 id 在类型上传不进 AI 读取路径 |

## 被修订的条目

| 条目 | 原文 | 修订后 |
|---|---|---|
| RL-26 | “审计 `source=human-pty`” | 指对话记录里的来源标记，本机终端自己没有审计事件 |
| AC-37 | 审计里的字节按脱敏规则处理 | 关闭标签后在 `SERUX_HOME` 下全文搜索命中 0；选中发送时请求正文里的文字已脱敏 |
| ADR-0033 | “审计：`source=human-pty`，字节内容按 §4.11 脱敏” | 该条作废，以 D1 为准。头部状态条和 `OSC 133` 本版不做 |
| ADR-0034 | 本机终端选区“审计 `source=human-pty`” | 来源写进提示词的不可信数据块，记在 `chat.jsonl`；“问 AI”在 v0.2.5 把卡片放进侧栏输入框，选中行下方的内联对话仍在 v0.3 |
| ADR-0021 | “显示在当前设备工作区里” | 以 D4 为准，不属于任何设备 |
| ADR-0021 | `local_shell.enabled`、`local_shell.custom_programs` | 本版不实现，也不新增磁盘字段。`enabled` 的使用方是组织策略，目前没有这个机制 |
| ADR-0038 | `pty` 是 `ConnectionKind` 的一种 | `ConnectionKind` 只有 `com`、`ssh`。`pty:<slug>` 是 `LocalShellId` |
| DESIGN §4.9.9 `Send` 行、`references.ts` 文件头 | 后端不信任窗口传来的文字 | 只对文字引用放宽，数字引用不变 |

## 对红线的修改

**RL-18** 在末尾加一句：“本条约束 AI 读取本机环境的路径。FAE 自己驱动的本机终端（§4.17）不在其内，AI 看不到它，也不能向它写入。”不放宽对 AI 的约束。

**RL-20** 改为：本机终端 MUST NOT 作为 AI 工具、`<serux_context>`、Hook、MCP 的对象暴露。本机终端的键入和输出 MUST NOT 写入 `SERUX_HOME`，也 MUST NOT 进入审计、会话记录、导出报告。只有 FAE 显式发送的选区，作为用户消息的一部分，脱敏后发出。

**RL-26** 改为：本机 PTY 的键入不进 AI 上下文。输出仅在 FAE 选中并点“问 AI”或“发送到对话”后，作为文字引用进入用户消息，来源标 `human-pty`，先经 RL-08 脱敏。

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| 按 ADR-0033 审计本机终端（`source=human-pty`） | 未采用。FAE 在本机输入的内容不是客户设备输出，写盘会把个人操作和密码留在审计里，与 RL-20 的初衷相反 |
| 本机终端作为 `Connection`，复用 `ConnectionId` | 未采用。AI 读取工具的参数类型会接受本机终端，隔离只剩运行时检查 |
| 选区仍由后端从会话记录回读 | 未采用。本机终端没有会话记录，回读无从谈起 |
| 自研 PTY，直接调 ConPTY 和 `openpty` | 未采用。要写 `unsafe`，且 Windows 进程清理容易出错 |

## 后果

**变好的：** 文档只剩一种说法；隔离靠类型（`LocalShellId` 与 `ConnectionId`）和依赖方向（只有 `serux-app` 能依赖 `serux-pty`）保证，不靠运行时约定。

**变差的：** 文字引用是 `Send` 里第一个窗口提供内容的引用，后端无法核对它是否真的来自某个终端。缓解：来源由后端固定，内容按用户输入的规则处理，设有 200 行、64 KiB 上限，发送前有预览。Q1 让带文字引用的消息读取各设备已存的凭据，凭据库读取失败时整条不发（RL-08）。

**改动面：**

| 位置 | 改动 |
|---|---|
| `docs/DESIGN.md` | §4.17 下新增 §4.17.1 到 §4.17.4；§4.2 加 `serux-pty`；§3.1.15、§3.1.16、§3.1.17、§3.1.18、§3.7 加本机终端；§4.9.9 `Send` 行；§5 RL-18、RL-20、RL-26；§7 改 AC-37、AC-38、AC-84、AC-85，新增 AC-145 到 AC-153；变更记录加一行 |
| `CLAUDE.md` | 目录结构加 `serux-pty`；RL-18、RL-20、RL-26 同步 |
| `docs/mockups/serux-design.html` | 图 10 画三张卡片 |
| `crates/serux-pty`（新）、`tools/check-deps.py` | 见 v0.2.5 plan T96、T98、T100 |
| 磁盘格式 | 不改。不新增文件、字段和事件类型 |

## 不做什么

- 不让 AI 工具、`<serux_context>`、Hook、MCP 拿到本机终端的 id 或内容。
- 不给 shell 注入环境变量、启动脚本或 shell integration 代码。
- 不以管理员权限启动 shell。
- 不放宽 RL-18 对 AI 的约束，不新增 AI 驱动的本机执行（ADR-0022 的 `host_shell` 不在本版）。

## 验证

AC-37、AC-38、AC-84、AC-85、AC-145 到 AC-153，见 DESIGN §7 和 `tasks/v0.2.5/spec.md` §4。
