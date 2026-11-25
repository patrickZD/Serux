---
id: GEN-PLAN-004
title: Serux v0.2.5 本机终端 plan
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.2.5/spec.md
product_version: v0.2.5
---

# Serux v0.2.5 本机终端 plan

> 评审稿。范围以 `spec.md` 为准，任务清单、验收和 verify 见 `todo.md`。命令、目录结构、代码风格、测试策略沿用 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。任务编号接 v0.2.1 的 T94，为 T95 到 T111（T109 是 P4 补加的，依赖 T95；T110、T111 是 ADR-0050 补加的，T105 依赖 T110）。

## 1. 概述

v0.2.5 拆为 17 个任务（T95 到 T111），分 6 个阶段，每个阶段结束设一个检查点。合计约 9 到 12 个工作日（单人，含评审返工）。尺寸：S 约半天，M 约一天。没有 L 任务，超过 5 个文件的已拆开。

| 阶段 | 任务 | 阶段结束时能做什么 |
|---|---|---|
| 0 设计闸门 | T95、T109 | ADR-0049、DESIGN、红线、原型已提交并评审；设备连接的会话记录补写 TX（T109） |
| 1 PTY 底座 | T96 到 T98 | `serux-pty` 能起 shell、读写、改尺寸、关闭时清理进程；启动项探测给出列表 |
| 2 接入应用 | T99、T100 | 后端命令能打开、输入、改尺寸、关闭、窗口重载后找回本机终端；隔离测试通过 |
| 3 界面 | T101 到 T104 | 窗口里能从各入口打开本机终端，标签、设备栏、状态栏、关闭确认、结束提示块都可用 |
| 4 选区引用 | T105、T106 | 选中本机终端输出能“问 AI”“发送到对话”，内容脱敏后发出 |
| 5 收尾 | T107、T108 | 端到端与安全测试，版本号、发布说明、轮播、实机检查单 |

排序原则：

- **风险最高的先做。** Windows 上关闭标签后清理子进程（T97）是唯一可能要写 `unsafe` 的地方，放在第二个任务，做不到就停下问，不拖到界面做完之后。
- **隔离先于入口。** 隔离测试（T100）在界面入口（T103）之前：窗口里能打开本机终端时，AI 已经被证明看不到它。
- **纵切。** 阶段 2 起每个任务都从后端到窗口可验证一条路径；阶段 1 是底座，用 crate 内的真实 PTY 测试验证。
- **选区引用的后端不依赖 PTY。** T105 依赖 T95 和 T110（凭据来源，ADR-0050），不依赖阶段 1 到 3。

## 2. 前提

| 项 | 状态 |
|---|---|
| 依赖的已有能力 | `ByteLink`（`serux-transport/src/link.rs`）；`Sessions::attach`、`stream_to_ui`、`session_reattach` 和后端回放缓冲（`src-tauri/src/terminal.rs`、`screen_stream.rs`）；选区浮条与 `useQuoteActions`；`Send.refs`；`build_redactor` 与 `load_secrets` |
| 新依赖 | `portable-pty`，维护者已批准（spec D2）。版本在 T96 开工时取最新稳定版并用 `=` 钉住。`windows-registry =0.6.1` 已在工作区，`serux-pty` 复用同一版本读 WSL 注册表，`Cargo.lock` 不因此新增条目 |
| 磁盘格式 | 不改（spec §5） |
| CI | Linux runner 用 `/bin/sh`、Windows runner 用 `cmd.exe` 跑真实 PTY 的 M 层测试（spec §4）。pwsh、WSL、Git Bash 只在实机检查单里测 |

## 3. 设计闸门（T95）

spec §2 的四项取舍和 §7 的 Q1 到 Q4 要先写进设计文档，才能写代码（`CLAUDE.md`：改行为前先改 DESIGN；改 RL 先新增 ADR）。

| 项 | 位置 |
|---|---|
| D1 到 D4、Q1、Q3 的决定，RL-18 的限定句，被修订的 ADR-0021、ADR-0033、ADR-0038 条目 | 新 ADR-0049，索引 `docs/decisions/README.md` |
| RL-20、RL-26 的措辞 | DESIGN §5、`CLAUDE.md` |
| 启动项、生命周期、隔离、文字引用 | DESIGN §4.17 下新增 §4.17.1 到 §4.17.4，§4.17 原文保留 |
| `serux-pty` 及其依赖方向 | DESIGN §4.2、`CLAUDE.md` 目录结构 |
| “新建会话”第三张卡片、欢迎页和主页入口、菜单、命令面板 | DESIGN §3.1.17、§3.7 |
| 本机终端标签的状态栏、关闭确认、结束提示块 | DESIGN §3.1.15、§3.1.16、§3.1.18 |
| `Send.refs` 的文字引用 | DESIGN §4.9.9 的 `Send` 一行 |
| AC-37、AC-38、AC-84、AC-85 的新口径，AC-145 到 AC-153 | DESIGN §7 |
| “新建会话”三张卡片 | 原型图 10 |

## 4. 依赖图

| 任务 | 依赖 |
|---|---|
| T95 | 无 |
| T96、T98、T109、T110 | T95 |
| T111 | T110 |
| T105 | T95、T110 |
| T97 | T96 |
| T99 | T97、T98 |
| T100、T101 | T99 |
| T102、T103、T104 | T101（T104 另依赖 T97 的退出码） |
| T106 | T101、T105 |
| T107 | T100、T102、T103、T104、T106 |
| T108 | T107 |

```text
T95 ─┬─ T96 ─ T97 ─┐
     ├─ T98 ───────┴─ T99 ─┬─ T100 ──────────────────────┐
     │                     └─ T101 ─┬─ T102 ─────────────┤
     │                              ├─ T103 ─────────────┤
     │                              ├─ T104 ─────────────┼─ T107 ─ T108
     └─ T105 ───────────────────────┴─ T106 ─────────────┘
```

可以并行的：T98 与 T96、T97；T105 与阶段 1 到 3；T102、T103、T104 在 T101 之后。

## 5. 检查点

| 检查点 | 位置 | 通过条件 |
|---|---|---|
| C0 | T95 之后 | ADR-0049、DESIGN、`CLAUDE.md`、原型的改动已提交，你评审通过 |
| C1 | T98 之后 | `GATE` 全绿；Linux 与 Windows runner 上真实 PTY 的读写、尺寸、退出码、关闭清理用例通过；`cargo deny`、`check-deps.py` 对 `portable-pty` 通过 |
| C2 | T100 之后 | `GATE` 全绿；AC-148 的后端部分、AC-37 的“`SERUX_HOME` 命中 0”、AC-152 的后端部分通过 |
| C3 | T104 之后 | `GATE` 全绿；你在真实窗口里从三个入口各打开一次本机终端，跑 `ping`、`exit 3`、关标签 |
| C4 | T106 之后 | `GATE` 全绿；AC-38、AC-39、AC-149、AC-150 通过 |
| C5 | T108 之后 | `GATE` 全绿；AC-145 到 AC-153 的 M 层全部通过；发布说明、检查单已写好，检查单由你执行 |

## 6. 设计决定

| 编号 | 决定 | 理由 |
|---|---|---|
| PD1 | `serux-pty` 依赖 `serux-types` 和 `serux-transport`（实现其中的 `ByteLink`），只有 `serux-app` 依赖它 | 复用现有的字节流、回放和窗口通道，不另建一套；`check-deps.py` 里没有别的 crate 把它列为允许的依赖，规则自动成立 |
| PD2 | 本机终端用独立的 `LocalShellId`（`pty:<slug>`），`ConnectionId` 继续拒绝 `pty:` | spec Q3：AI 读取路径的参数类型是 `ConnectionId`，本机终端的 id 在类型上传不进去；`ids.rs` 里两个拒绝 `pty:` 的测试保留 |
| PD3 | 打开本机终端只接 `Sessions::attach` 和 `stream_to_ui`，不经过 `DeviceSessions`、`recording_pump`、`start_term_model` | spec D1：这三处分别负责会话目录、写盘和 AI 可读的屏幕模型，不接就既不写盘，AI 也读不到 |
| PD4 | 关闭时靠关闭 PTY 结束进程：Windows 关 ConPTY（附着的控制台进程收到关闭事件），Linux 关主端（会话收到 SIGHUP），超时 2 秒再强制结束 shell | 不需要 Job Object 和 `unsafe`。`nohup`、`start` 出去的进程不在终端上，不算“附着在该终端上的进程”（AC-146）。T97 先用测试证明够用，不够再停下问 |
| PD5 | 文字引用是 `Send.refs` 里一个带标签的新变体，来源由后端固定为 `human-pty` | spec D3：窗口只给文字和标签名，不能指定来源；数字引用的规则一字不改 |
| PD6 | 只有消息里带文字引用时，脱敏器才额外装入所有设备已存的凭据值 | spec Q1：比对范围只在需要时扩大，普通消息的凭据读取次数不变 |
| PD7 | 窗口里标签的类型从 `"serial" \| "ssh"` 扩为加上 `"local"`，靠 `tsc` 的穷尽检查找出所有要改的地方 | 这个联合类型在 7 处各写了一遍（`api.ts`、`recent.ts`、`Welcome.tsx` 等），手工找容易漏 |
| PD8 | 快捷键沿用 `focus:terminal`，不新增作用域 | spec Q4 |

## 7. 风险与缓解

| 风险 | 影响 | 缓解 |
|---|---|---|
| `portable-pty` 的传递依赖里有许可证不在白名单上的 crate，或有网络类 crate（`mio`、`socket2`） | 高 | T96 的第一步就是加依赖后跑 `cargo deny check licenses` 和 `check-deps.py`，不通过就停下问，不写其他代码 |
| Windows 上关闭标签后子进程没退出 | 高 | T97 用 `ping -t 127.0.0.1` 测试；关闭 ConPTY 不够时，替代做法是 Job Object，要写 `unsafe` 和 ADR，先问 |
| 中文 Windows 上程序输出 GBK，显示乱码 | 中 | ConPTY 输出的是 UTF-8 的 VT 序列，按 UTF-8 送窗口即可；实机检查单里在中文系统上跑 `ping`、`ipconfig` 确认 |
| PTY 读取阻塞拖慢别的终端 | 中 | 每个本机终端的读取在自己的线程里，经现有的 `Batcher` 送窗口；AC-153 用大量输出测按键延迟 |
| Q1 要的“所有设备已存的凭据”没有现成的枚举入口：`secret_refs` 只读当前设备当前会话的 `meta.json` | 中 | **已核实（2026-11-25）**：v0.2.5 之前没有任何设备凭据被保存。维护者参照 MobaXterm 决定加 SSH 口令保存（ADR-0050），来源是设备档案的 `ssh_passwords`，见 T110、T111 |
| `"serial" \| "ssh"` 联合类型改动面大，`App.tsx`、`TerminalPanel.tsx` 本来就超过 50 行 | 中 | PD7 靠编译器找改动点；新代码放进新文件和新 hook，不往大函数里加分支 |
| ConPTY 初始会清屏、改尺寸时重排，和 xterm 的显示对不上 | 低 | xterm 能处理这些序列；实机检查单对照 Windows Terminal 看一遍 |

## 8. 待你确认

| 编号 | 事项 | 默认处理 |
|---|---|---|
| P1 | `portable-pty` 取哪个版本 | T96 开工时取最新稳定版并钉住，版本号和许可证结果写进 T96 的进度 |
| P2 | T97 证明关闭 ConPTY 不够时，是否同意用 Job Object（Windows 的进程分组机制，关闭时把它启动的所有子进程一起结束；要写 `unsafe`，另写 ADR） | 先停下问你 |
| P3 | 本机终端标签改名（ADR-0021 写了“FAE 可改”） | spec 没有纳入，本版不做 |
| P4 | 会话记录在正式运行时只写 RX，不写 TX（`recording_pump.rs`，违反 RL-16，v0.2.1 之前就有），v0.2.1 检查单 H-121-01 用 `dir=tx` 帧数做对比，因此量不出东西 | **已定（维护者 2026-11-24）**：加任务 T109，依赖 T95 |
