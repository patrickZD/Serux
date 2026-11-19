---
id: GEN-PLAN-002
title: Serux v0.1.0 T35 拆分方案
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.1.0/todo.md
product_version: v0.1.0
---

# Serux v0.1.0 T35 拆分方案

> 评审稿。T35 并入了 C5、C6 两轮评审的欠账，规模超过 5 个文件（`todo.md` T35 已写明"开工前先拆分"）。本文给出拆法、顺序和每步的验证方式。通过后，`todo.md` 里的 T35 改为 T35a 到 T35e。T36 到 T40 对 T35 的依赖不变，等 T35e 完成。

## 1. 现状

没有任何地方能从界面打开真实的串口或 SSH 连接。

| 位置 | 现状 |
|---|---|
| `src-tauri/src/terminal.rs` | 会话表只注册演示用的 `MemLink`（`register("com:demo")`），命令是 `terminal_open`、`terminal_input`、`terminal_resize`、`terminal_set_view`、`terminal_close` |
| `src-tauri/src/serial.rs` | 只有 `serial_list_ports`、`serial_permission_hint` |
| `src-tauri/src/lib.rs` | 没有 SSH 命令，没有"打开串口""连接 SSH"命令 |
| `ui/src/App.tsx` | 写死 `<TerminalPanel connectionId="com:demo" />`，设备列表是一个按钮加弹出面板 |
| 会话记录 | `serux-store` 的 `FrameWriter`、`EventWriter`、`meta.json` 写入器都在，但没有任何调用方在会话开始时创建会话目录 |
| 已有但未接线 | `Supervisor`（串口热插拔）、`send_break`、`send_paced`、`HostKeys`、`CredentialVault`、`SshLink::status` |

所以 T35 的工作量分成两半：先建会话层让真实链路能开、能关、能记录，再建界面。

## 2. 拆分

按依赖从下到上，每步单独可测、可提交。

| 编号 | 内容 | 主要文件 | 验证 |
|---|---|---|---|
| T35a | 会话层（后端）：`Sessions` 从演示链路改为持有真实的 `ByteLink`；新增 `session_open_serial`；创建会话目录，写 `meta.json`、`conn-<id>.jsonl`；写 `session.started`、`session.ended`、`connection.state`；拒绝同一设备第二个已连接的串口（F-SER-10） | `src-tauri/src/{terminal,session}.rs`、`lib.rs` | 用内存链路的集成测试：开、关、重复开被拒、会话目录里有 meta 和事件，事件哈希链校验通过 |
| T35b | 串口接线：`Supervisor` 由定时器每 `HOTPLUG_POLL` 驱动并上报状态；发送 Break 命令；多行粘贴确认后走 `send_paced` | `src-tauri/src/serial_session.rs`、`ui/src/terminal/PasteGuard.tsx`（改） | 假端口测试：拔出转 `reconnecting`、插回恢复；Break 发出；10 行粘贴按行间延时发出 |
| T35c | SSH 接线（后端）：`session_open_ssh`；主机密钥询问和凭据读取走事件通道，等前端回答；`DisconnectBanner` 所需的断线事件与"重连"命令 | `src-tauri/src/ssh_session.rs` | 测试 SSH 服务器：未知主机询问后记录；密钥变化被阻止；断线后重连；凭据库不可持久时请求输入 |
| T35d | SSH 界面：`NewSshDialog`、`HostKeyPrompt`、`SecureInput`、`DisconnectBanner` | `ui/src/ssh/*.tsx`、`ui/src/i18n/*.json` | `npm test`：各自的渲染和交互；`check:i18n` |
| T35e | 主界面外壳：左栏设备列表加连接状态点和胶囊标签、中栏标签页（新建、关闭、切换）、底部状态栏、左栏折叠；`App.tsx` 去掉 `com:demo` | `ui/src/shell/{Shell,DeviceList,TabBar,StatusBar}.tsx`、`App.tsx` | `npm test`；`npm run tauri dev` 手动：建设备、开串口、开 SSH、切换标签、关闭 |

T35a 到 T35c 是后端，T35d、T35e 是界面。T35a 之后的 b、c 互不依赖，可以交换顺序。T35d 依赖 T35c 的事件通道约定，T35e 依赖 T35a 到 T35d。

## 3. 每步的边界

- **T35a 不做**：SSH。只让串口能真实打开，SSH 在 T35c。`connection.state` 先写串口的状态变化。
- **T35b 不做**：热插拔的"关闭自动重开"开关界面，它属于设置面板（T38）。
- **T35c 不做**：任何界面。事件通道的消息格式在本步写进 `DESIGN.md §4.14`，T35d 按它实现。
- **T35d 不做**：设备档案里保存 SSH 连接参数。v0.1 的 SSH 连接参数每次填写，能否保存见 §5 的问题 1。
- **T35e 不做**：权限模式、模型端点、写入权（`todo.md` T35 已写明状态栏不出现这三项），也不做 AI 面板。

## 4. 设计变更

按 CLAUDE.md，改行为前先改 `DESIGN.md`，章节号只追加。

| 位置 | 变更 | 触发的步骤 |
|---|---|---|
| §4.14 前后端通信 | 新增会话命令清单（`session_open_serial`、`session_open_ssh`、`session_close`、`session_reconnect`）和询问事件的格式（主机密钥、凭据输入） | T35a、T35c |
| §4.13 本地存储 | 写明会话目录何时创建、何时写 `session.started` 和 `session.ended` | T35a |
| §3.1 | 状态点颜色与五种状态的对应 | T35e |

不改磁盘格式：会话目录、`meta.json`、`events.jsonl` 都沿用 C3 冻结的版本，不触发"修改磁盘格式需先问你"。

## 5. 需要你决定的问题

1. **SSH 连接参数是否保存到设备档案？** F-DEV-02 说一个设备可以关联 0..n 个 SSH 连接，但 `devices.json` 目前不含连接。选项：(a) v0.1 每次填写，不保存，T35d 最小；(b) 保存主机、端口、用户名和认证方式（不含凭据），下次一键连接，需要扩展 `devices.json`，属于"修改配置文件磁盘格式"，要你先批准。我建议 (a)，把 (b) 记为 v0.1 之后的候选，理由是 v0.1 的目标是手动终端可用，不是连接管理。
2. **串口参数是否保存？** 同上，现状是 `NewSerialDialog` 每次填写。建议与问题 1 同样处理。
3. **T35a 的会话目录何时创建？** 建议在第一次成功打开连接时创建，一个设备工作区对应一个会话，之后加入的连接写进同一个会话目录。关闭最后一个连接时写 `session.ended`。

## 6. 风险

| 风险 | 缓解 |
|---|---|
| 会话层是新代码，同时碰串口、记录、事件三块，T35a 容易变大 | T35a 只接串口。如果超过 5 个文件，先把"会话目录与事件写入"独立成一步 |
| 询问事件（主机密钥、凭据）要求前端回答，后端挂起等待，用户关窗口时会泄漏任务 | T35c 的询问带取消：窗口关闭、会话关闭都回答"拒绝"，测试覆盖 |
| 前端 `xterm.js` 终端不进 React state（CLAUDE.md），标签页切换时终端实例要保活 | T35e 沿用 `App.tsx` 现有的"隐藏而不卸载"做法，每个标签一个挂载的 `TerminalPanel` |
| 界面这一块 Linux 上没验证 | 登记到 T46，已在 C6 评审中记录 |

## 7. 验收

T35a 到 T35e 全部完成，并满足：

- `GATE` 全绿，`cargo test --workspace`、`npm test`、`npm run lint`、`npm run typecheck`、`npm run check:i18n`、`npm run check:contrast`。
- 手动：新建设备，打开串口，拔插转接板，发送 Break，粘贴多行；新建 SSH 会话，首次确认指纹，杀掉测试服务器看到断线提示，点重连。
- 完成后勾选 T30、T31、T32、T33、T35，并回填 C6 评审记录里"界面部分未验证"的缺口。
