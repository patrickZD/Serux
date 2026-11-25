---
id: GEN-TODO-004
title: Serux v0.2.5 本机终端 todo
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.2.5/plan.md
product_version: v0.2.5
---

# Serux v0.2.5 本机终端 todo

> 评审稿。任务编号 T95 到 T111，接 v0.2.1 的 T94，下一版本从 T112 起。T109 是 plan P4 补加的，依赖 T95，排在 C0 之后。T110、T111 是 ADR-0050（SSH 口令保存，维护者 2026-11-25 决定）补加的，T105 依赖 T110。依据 `spec.md` 和 `plan.md`。每个任务先写失败的测试再实现（`CLAUDE.md` 测试策略），完成时贴出 verify 的输出。
>
> 通用 verify 记作 `GATE`，同 v0.2.1：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`cargo deny check licenses`、`python -I tools/check-deps.py`，涉及前端时加 `npm run lint`、`npm run typecheck`、`npm test`、`npm run check:i18n`、`npm run check:contrast`、`npm run check:licenses`。M 层的 PTY 是真实的：Linux 用 `/bin/sh`，Windows 用 `cmd.exe`；模型用 `MockProvider`。

## 阶段 0 设计闸门

- [x] **T95 把本机终端的设计写进 DESIGN.md 和 ADR-0049**
  - 验收：plan §3 表中每一项都写进对应位置；ADR-0049 写明 spec D1 到 D4、Q1、Q3 的决定，以及对 ADR-0021、ADR-0033、ADR-0038 被修订条目的说明；RL-18 加限定句（约束 AI 读取本机环境的路径，不约束 FAE 自己驱动的本机终端），RL-20、RL-26 的措辞在 DESIGN §5 和 `CLAUDE.md` 同步；AC-145 到 AC-153 写进 §7，AC-37、AC-38、AC-84、AC-85 改为 spec §4.1 的口径，编号不变；原型图 10 画出三张卡片。
  - Verify：文档检查三件套 0 错误；`grep` 确认 AC-145 到 AC-153 各出现一次；人工对照 plan §3 逐项勾。
  - 依赖：无。文件：`docs/DESIGN.md`、`docs/decisions/0049-local-terminal-isolation.md`、`docs/decisions/README.md`、`docs/mockups/serux-design.html`、`CLAUDE.md`。规模：M（全是文档）。

### 检查点 C0（T95 之后）

- [ ] ADR-0049、DESIGN、`CLAUDE.md`、原型的改动已提交，你评审通过。

- [x] **T109 会话记录写入 TX 方向（RL-16）**
  - 背景：`recording_pump.rs` 只记 `Direction::Rx`，`terminal_input` 等发送路径没有调用 `DeviceSessions::record`，正式运行时会话记录里没有 `tx` 帧。v0.1 起如此。v0.2.1 检查单 H-121-01 用 `dir=tx` 的帧数做对比，因此量不出结果。
  - 验收：先写复现测试（`MemLink` 上经 `terminal_input` 发 `root
`，会话记录里没有 `tx` 帧，确认失败），再修；FAE 键入和粘贴的字节原样记为 `tx`，凭据字节只记 `secret_redacted` 标记，不记内容和长度（`WriteBytes::secret`，§4.3）；AI 动作的发送路径不在本任务内，RL-10 的审计不变；本机终端不记（RL-20）；磁盘格式不改，`tx` 帧是已有的帧方向；H-121-01 的检查单说明同步。
  - Verify：`cargo test -p serux-app tx_is_recorded`（键入、粘贴、凭据三种；本机终端不产生记录）；`cargo test -p serux-store`；金丝雀测试 AC-04 仍通过；`GATE`。
  - 依赖：T95。文件：`src-tauri/src/terminal.rs`、`src-tauri/src/open_serial.rs`、`tests/hil/v0.2.1-checklist.md`、测试。规模：S 到 M，开工时先确认所有发送路径。

## 阶段 1 PTY 底座

- [x] **T96 `serux-pty`：加依赖，起 shell，读写和尺寸**
  - 验收：第一步加 `portable-pty`（钉版本），跑 `cargo deny check licenses` 和 `check-deps.py`，不通过就停下问。新 crate `serux-pty`（依赖 `serux-types`、`serux-transport`），登记进 `tools/check-deps.py`，没有别的 crate 能依赖它；`PtyLink` 实现 `ByteLink`：按给定程序、参数、起始目录（用户主目录）起进程，环境继承 Serux 进程，不注入任何变量或脚本；读取在独立线程，经 `Batcher` 送出；`resize(cols, rows)`；错误枚举 `PtyError`，文字不含路径以外的环境信息。
  - Verify：`cargo test -p serux-pty`（Linux `/bin/sh`、Windows `cmd.exe`：写入 `echo` 收到回显；`resize` 后 Linux `stty size` 读到新值；程序不存在时返回 `PtyError`，不 panic）；`python -I tools/check-deps.py` 及其测试；`GATE`。
  - 依赖：T95。文件：`Cargo.toml`、`crates/serux-pty/`、`tools/check-deps.py`、`tools/test_check_deps.py`。规模：M。

- [x] **T97 `serux-pty`：退出码与关闭清理（AC-146，AC-151 的后端部分）**
  - 验收：shell 自己退出时，链路进入 `Closed` 并给出退出码（取不到时是“未知”，不当作 0，RL-09）；`close()` 先关 PTY，2 秒内 shell 没退出再强制结束；按 plan PD4 不写 `unsafe`。关闭 ConPTY 不足以结束附着的进程时停下问（plan P2）。
  - Verify：`cargo test -p serux-pty`（`exit 3` 得到 3；Linux 起 `sleep 600`、Windows 起 `ping -t 127.0.0.1` 后关闭，2 秒内 shell 和该进程都不在系统进程表里；关闭两次不出错）；`GATE`。
  - 依赖：T96。文件：`crates/serux-pty/src/`、测试。规模：M。

- [x] **T98 启动项探测（AC-145）**
  - 验收：纯函数 `launch_items(env)`，`env` 是可替换的 trait（`PATH` 查找、文件是否存在、WSL 发行版列表、`$SHELL`）；Windows 依次为 pwsh（在 `PATH` 上才有）、Windows PowerShell、cmd、Git Bash（`Program Files\Git\bin\bash.exe` 存在才有，spec Q2）、每个 WSL 发行版 `WSL (<distro>)`（读注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`，复用 `windows-registry =0.6.1`，不起进程）；Ubuntu 为 `$SHELL`，为空时依次 `/bin/bash`、`/bin/sh`；找不到的不列出；每项有稳定 id 和默认标签名（`Local pwsh` 等）。
  - Verify：`cargo test -p serux-pty launch`（表驱动：没有 pwsh、两个 WSL 发行版、有和没有 Git Bash、`$SHELL` 为空、`$SHELL` 指向不存在的文件）；`GATE`。
  - 依赖：T95。文件：`crates/serux-pty/src/launch.rs`、测试。规模：S。

### 检查点 C1（T98 之后）

- [ ] `GATE` 全绿；Linux 与 Windows runner 上真实 PTY 的读写、尺寸、退出码、关闭清理用例通过；`cargo deny`、`check-deps.py` 对 `portable-pty` 通过。

## 阶段 2 接入应用

- [x] **T99 后端命令：列出、打开、输入、尺寸、关闭、找回（AC-151、AC-152 的后端部分）**
  - 验收：`serux-types` 新增 `LocalShellId`（`pty:<slug>`），`ConnectionId` 仍拒绝 `pty:`；命令 `local_shell_items`（T98 的列表）、`local_shell_open(item, cols, rows, channel)`；打开只接 `Sessions::attach` 和 `stream_to_ui`（plan PD3）；`terminal_input`、`terminal_resize`、`session_close` 认识本机终端；`session_list` 返回本机终端（`kind` 为 `local`，没有 `deviceId`），`session_reattach` 从后端缓冲回放；shell 退出时发 `connection-state`，带退出码；应用退出时关闭全部本机终端。
  - Verify：`cargo test -p serux-app local_shell`（打开 `/bin/sh` 或 `cmd.exe` 后输入得到回显；改尺寸转给 PTY；关闭后不在 `session_list` 里；重新 attach 能拿到之前的输出；`exit 3` 产生带 3 的状态事件；用不存在的 item 打开返回固定错误）；`ids.rs` 的 `pty:` 拒绝用例仍通过；`GATE`。
  - 依赖：T97、T98。文件：`crates/serux-types/src/ids.rs`、`src-tauri/src/local_shell.rs`（新）、`src-tauri/src/terminal.rs`、`src-tauri/src/serial_commands.rs`（`session_close` 一处分支）、`src-tauri/src/session_list.rs`、`src-tauri/src/lib.rs`。规模：M（后三个文件各加一个分支）。

- [x] **T100 隔离测试（AC-148 的后端部分、AC-13、AC-37 的不写盘部分，RL-20、RL-26）**
  - 验收：同时开一个本机终端和一个设备连接（`MemLink`）时：`list_connections` 只列设备连接；`<serux_context>` 没有本机终端；`read_terminal`、`search_terminal` 收到 `pty:` 开头的 id 时，返回的错误和不存在的 id 一样；`record_tail`、`record_range`、`export_list`、`session_recent` 里都没有本机终端；两种协议的工具列表字节快照不变。本机终端里 `echo` 一个金丝雀值并关闭后，在 `SERUX_HOME` 下全文搜索命中 0。`check-deps.py` 的测试断言没有别的 crate 依赖 `serux-pty`。
  - Verify：`cargo test -p serux-app local_shell_isolation`；`cargo test -p serux-agent the_tool_set_is_exactly`；`python -I tools/test_check_deps.py`；`GATE`。
  - 依赖：T99。文件：`src-tauri/src/local_shell_isolation_tests.rs`（新）、`src-tauri/src/ai_reader_tests.rs`、`tools/test_check_deps.py`。规模：M。

### 检查点 C2（T100 之后）

- [ ] `GATE` 全绿；AC-148 的后端部分、AC-37 的“`SERUX_HOME` 命中 0”、AC-152 的后端部分通过。

## 阶段 3 界面

- [x] **T101 窗口：本机终端标签、状态栏、AI 面板按没有设备处理（AC-150 的面板部分，AC-152 的窗口部分）**
  - 验收：标签类型加 `"local"`（plan PD7），`tsc` 报出的每处都处理；本机终端标签用现有 `TerminalPanel` 显示，键入、粘贴、`Ctrl+C`、尺寸照常；状态栏只显示收发字节数和会话数（§3.1.15）；`hasOpenConnection` 不把本机终端算进去；选中本机终端标签时 AI 面板按没有设备处理，`@` 引用不可用；窗口重载后本机终端标签恢复，输出回放。
  - Verify：`npm test -- shell terminal`（标签渲染、状态栏只有两项、`hasOpenConnection`、选中本机终端时 `ai_send` 不带设备、重载恢复）；`npm run typecheck`；`GATE`。
  - 依赖：T99。文件：`ui/src/shell/api.ts`、`ui/src/shell/sessions.ts`、`ui/src/shell/StatusBar.tsx`、`ui/src/App.tsx`、`ui/src/terminal/TerminalPanel.tsx`，以及 `tsc` 报出的类型联合。规模：M。

- [x] **T102 设备栏“本机”一组与关闭确认（§3.1.16）**
  - 验收：设备栏在设备列表之外单列“本机”一组，列出打开的本机终端，点击切到该标签；没有本机终端时这一组不显示；关闭运行中的本机终端前按 §3.1.16 询问，目标一行写程序名；退出窗口的询问也列出本机终端。文字走 `t()`，颜色读 `--srx-*`。
  - Verify：`npm test -- DeviceBar CloseConfirm`；`npm run check:i18n`、`npm run check:contrast`；`GATE`。
  - 依赖：T101。文件：`ui/src/shell/DeviceBar.tsx`、`ui/src/shell/CloseConfirm.tsx`、`ui/src/i18n/{zh,en}.json`、测试。规模：S。

- [x] **T103 入口：新建会话对话框、欢迎页、主页、菜单、命令面板（AC-84、AC-85 新口径）**
  - 验收：“新建会话”对话框有三张卡片，数字 1、2、3 分别选中；“本机终端”选中后列出启动项，选一项即打开；欢迎页和主页的“打开本机终端”直接打开第一个启动项；菜单“会话”有“新建本机终端…”，命令面板有同名命令；没有设备时也能打开；没有任何启动项时入口禁用并说明原因。原来断言“没有本机终端入口”的测试改为新口径。
  - Verify：`npm test -- NewSessionDialog Welcome Home MenuBar CommandPalette`；`npm run check:i18n`；`GATE`。
  - 依赖：T101（命令来自 T99）。文件：`ui/src/shell/NewSessionDialog.tsx`、`ui/src/shell/Welcome.tsx`、`ui/src/shell/Home.tsx`、`ui/src/shell/MenuBar.tsx`、`ui/src/palette/CommandPalette.tsx`，以及 i18n 和测试。规模：M。

- [x] **T104 本机终端结束提示块（AC-151 的窗口部分，§3.1.18）**
  - 验收：shell 退出后标签里出现提示块，写“已退出，退出码 N”（退出码未知时只写“已退出”）；R 用同一启动项重新启动，Enter 关闭标签，没有“保存终端输出”；启动失败（探测之后程序被删）时显示本地化原因，标签保持关闭状态。
  - Verify：`npm test -- SessionEnded`（退出码 3、退出码未知、R 重启只调一次、Enter 关闭、启动失败的文字）；`GATE`。
  - 依赖：T101、T97。文件：`ui/src/shell/SessionEnded.tsx`、`ui/src/shell/ended.ts`、i18n、测试。规模：S。

### 检查点 C3（T104 之后）

- [ ] `GATE` 全绿；你在真实窗口里从三个入口各打开一次本机终端，跑 `ping`、`exit 3`、关标签。

## 已知问题

- [ ] **K1 `App.test.tsx` 的 “records the version when it is closed with the close button or Escape” 在整套 `npm test` 里偶发失败**（2026-11-25 记录）
  - 现象：整套运行 7 次里红 2 次，单独跑该测试和单独跑整个 `App.test.tsx` 都没红过。失败那次它耗时约 4.3 秒，单跑约 80 毫秒，`waitFor` 默认上限是 1 秒。
  - 已知：不是 T101 到 T104 新增的测试，也不涉及本机终端。第一次红出现在 T101 提交时，T101 之前整套运行没红过，所以不能排除新增测试让这个文件变慢、把它推过了超时线。
  - 未知：根因。没有抓到失败时的错误信息。推测是整套并行时机器负载造成的超时，没有验证。
  - 下一步：下次它变红时保留完整输出；或把这条测试的等待上限加大做对照；或把 v0.2.5 新增的 App 测试分批去掉，看哪一批让它变红。
  - 影响：`GATE` 的“整套 `npm test` 全绿”在这条上不稳定。每次提交前整套重跑，把结果如实写出，不当作通过。
  - 2026-11-25 T107 时的对照（没有解决，不改配置）：现象不限于这一条，整套里每次红的用例不同（`AiPanel`、`TerminalPanel`、`App`、`Markdown` 都出现过），单文件跑都通过。把 `@testing-library` 的 `asyncUtilTimeout` 从 1 秒提到 5 秒，三次整套里两次仍红，失败用例等满 5 到 6.5 秒才超时，已还原。`--maxWorkers=8` 三次里一次红，正是本条的 `App.test.tsx` 用例。结论：不是 1 秒上限太紧，也不是只靠减少并行就能消除；用例在整套里被饿住很久，原因未知。机器 22 个逻辑核，空闲 CPU 占用约 21%。

- [ ] **K2 `Markdown.test.tsx` 的 “parses and renders a 50 KB message within a loose time limit” 在整套 `npm test` 里超时**（2026-11-25 记录）
  - 现象：T106 提交前的整套运行里耗时 11.5 秒，超过 10 秒上限；单独跑整个文件 21 项全过，该用例约 0.3 秒。测试注释写明上限放宽是因为整套并行运行时机器繁忙。
  - 已知：v0.2.5 没有改 Markdown 的代码和这个测试。和 K1 一样，是整套并行运行时的负载问题，表现为计时类断言超时。
  - 未知：为什么整套运行会慢到单独运行的约 38 倍。没有测量各测试文件的耗时分布，也没有确认 v0.2.5 新增的测试是否让整套变慢。
  - 下一步：和 K1 一起查。可以先用 `--reporter=verbose` 记下整套里各文件的耗时，看是否有新增测试拖慢了整体；或者把计时类测试放到单独的运行里。

## 阶段 4 选区引用

- [x] **T110 SSH 口令保存的后端（F-CRED-04，AC-154 到 AC-157 的后端部分，ADR-0050）**
  - 验收：`serux-store` 计算引用名 `cred://<device_id>/ssh-<hash>`（表驱动：大小写、末尾点、端口、用户名区分大小写、结果是合法 slug）；`devices.json` 新字段 `ssh_passwords`（为空不写出，旧文件照常读，更新设备时原样带回）；`config.toml` 新表 `[ssh] offer_save_password`（缺省 `true`）。`ssh_session::connect` 返回这次当场询问得到的口令副本（只在“口令”方式）；`session_open_ssh` 和手动重连先读已保存的口令，有就不问；读出的口令被拒绝时失败种类是 `savedRejected`；认证成功后按 §4.14.2 的条件发 `savePassword` 询问，不阻塞连接；`session_answer` 接受 `{ promptId, save }`，保存时先写凭据库再写索引，索引写失败删掉凭据库条目；连接关闭时未答的保存询问释放、口令副本清零。新增 `device_ssh_passwords`、`device_ssh_password_delete`；删除设备时先删它的口令，删不掉不删设备。
  - Verify：`cargo test -p serux-store ssh_password`；`cargo test -p serux-app ssh_password`（测试 SSH 服务器：保存后重连不问、换 user/host/port/设备会问、被拒绝报 `savedRejected`、各种不问的条件、关闭连接后回答失败、索引写失败回滚、删除顺序、删除设备）；金丝雀：保存后 `SERUX_HOME` 全文命中 0，询问事件和命令返回值命中 0；`GATE`。
  - 依赖：T95。文件：`crates/serux-store/src/ssh_password.rs`（新）、`crates/serux-store/src/device.rs`、`crates/serux-store/src/config.rs`、`src-tauri/src/ssh_session.rs`、`src-tauri/src/ssh_commands.rs`、`src-tauri/src/ssh_prompt.rs`、`src-tauri/src/catalog.rs`、测试。规模：M 到 L，开工时如超过一天就拆成存储层和连接层两步提交。

- [x] **T111 SSH 口令保存的界面（AC-154、AC-156 的窗口部分）**
  - 验收：`savePassword` 询问框按 §4.14.2：标题、两个按钮、焦点在“不保存”、Esc 等于不保存、“不再询问”两个按钮都生效并写 `ssh.offer_save_password`；保存失败时一句本地化原因；设备窗口“已保存的 SSH 口令”一节按 §3.7；设置窗口“终端”一节的复选框“SSH 口令登录成功后询问是否保存口令”；`ssh.failed.savedRejected` 文案。字符串走 `t()`，颜色读 `--srx-*`。
  - Verify：`npm test -- SavePasswordPrompt DevicePanel Settings`；`npm run check:i18n`、`npm run check:contrast`；`GATE`。
  - 依赖：T110。文件：`ui/src/ssh/SavePasswordPrompt.tsx`（新）、`ui/src/ssh/api.ts`、`ui/src/device/`、`ui/src/settings/`、i18n、测试。规模：M。

- [x] **T105 文字引用的后端：`Send.refs` 新变体、提示词包装、脱敏（AC-149、AC-37 的发送部分，spec D3、Q1）**
  - 验收：`Send.refs` 加文字引用变体（标签名、文字），来源由后端固定为 `human-pty`；上限 200 行、64 KiB，超过返回固定错误；去掉换行和制表符以外的控制字符；提示词里放进不可信数据块，带 `source="human-pty"`，与 `<device_output>` 一样转义结束标签；发送前预览和 `confirm_large` 的大小计算把它算在内；带文字引用的消息，脱敏器额外装入所有设备已存的凭据值（plan PD6），只在内存里用；脱敏出错整条不发（RL-08）。**第一步**确认“所有设备已存的凭据”从哪里枚举（plan §7），找不到可靠来源就停下问。
  - Verify：`cargo test -p serux-agent text_ref`（上限、控制字符、包装与转义、窗口给的来源被忽略）；`cargo test -p serux-app text_ref`（另一台设备的金丝雀口令出现在文字引用里时被替换；不带文字引用的消息不读其他设备的凭据；凭据库读取失败时不发；预览与发送内容一致；`chat.jsonl` 里是脱敏后的文字）；`GATE`。
  - 依赖：T95、T110（Q1 的凭据来源是 `ssh_passwords`，ADR-0050 S8）。文件：`crates/serux-agent/src/events.rs`、`crates/serux-agent/src/prompt.rs`、`crates/serux-agent/src/turn.rs`、`src-tauri/src/ai_commands.rs`、测试。规模：M。

- [x] **T106 窗口：本机终端选区的“问 AI”和“发送到对话”（AC-38、AC-39、AC-149 的窗口部分，AC-150）**
  - 验收：本机终端选区的浮条和 `Ctrl+I`、`Ctrl+L` 直接用选中的文字生成文字引用卡片，不走 `locateSelection`；卡片显示“Local pwsh · N 行”；超过上限时浮条提示选区过大，不生成卡片；去重按标签名加文字；“跳回原文”沿用按文字在终端缓冲里查找；没有选区时 `Ctrl+L` 照常清屏（AC-39）；只开本机终端、没有设备时这两个按钮也可用；侧栏输入框里选中文字不出现浮条。
  - Verify：`npm test -- useQuoteActions references ReferenceCard`（文字卡片内容、上限提示、去重、`Ctrl+L` 有无选区两种情况、无设备可用）；`GATE`。
  - 依赖：T101、T105。文件：`ui/src/terminal/useQuoteActions.ts`、`ui/src/ai/references.ts`、`ui/src/ai/ReferenceCard.tsx`、`ui/src/ai/useReferences.ts`、`ui/src/ai/api.ts`。规模：M。

### 检查点 C4（T106 之后）

- [ ] `GATE` 全绿；AC-38、AC-39、AC-149、AC-150 通过。

## 阶段 5 收尾

- [x] **T107 端到端与安全测试（AC-37、AC-148、AC-149、AC-153）**
  - 验收：一个对话里同时有本机终端和 `MemLink` 设备连接，`MockProvider` 依次调用三个读取工具，结果里都没有本机终端的内容；把本机终端选区发送一次，请求正文里只有脱敏后的这段文字；本机终端持续大量输出（Linux `yes`、Windows `dir /s`）时，设备终端的按键延迟不超过 `<INPUT_LATENCY_MS>`；AI 回合运行时本机终端照常响应；前端 canary：本机终端的输出不进 React state，只写 xterm。
  - Verify：`cargo test -p serux-app local_shell_e2e`；`npm test -- canary`；`GATE`。
  - 依赖：T100、T102、T103、T104、T106。文件：`src-tauri/src/local_shell_e2e.rs`（新）、`ui/src/test/canary.test.tsx`。规模：M。

- [ ] **T108 版本号、发布说明、轮播、实机检查单**
  - 验收：版本号 0.2.5；发布说明写清用户能做什么和限制（AI 看不到本机终端；选中发送的内容会脱敏后发给模型；Windows 上 bash 来自 WSL 或 Git Bash；没有会话记录和导出）；版本更新轮播加本机终端的页（§3.1.13）；`docs/PRD.md` 加本机终端的用户说明；`docs/ROADMAP.md` 标 v0.2.5 完成；实机检查单覆盖 Windows 11 + pwsh 7、Windows 10 + Windows PowerShell、Ubuntu 24.04 + bash、一个 WSL 发行版、Git Bash，以及中文 Windows 上的 `ping`、`ipconfig` 显示。
  - Verify：`npm test -- whatsNew`；文档检查三件套 0 错误；`GATE`；检查单由你在真实窗口里跑。
  - 依赖：T107。文件：`Cargo.toml`、`package.json`、`src-tauri/tauri.conf.json`、`ui/src/shell/whatsNewContent.ts`、`docs/release-notes/v0.2.5.md`、`docs/PRD.md`、`docs/ROADMAP.md`、`tests/hil/v0.2.5-checklist.md`。规模：S（文件多，改动小）。

### 检查点 C5（T108 之后）

- [ ] `GATE` 全绿；AC-145 到 AC-153 的 M 层全部通过；发布说明、检查单已写好，检查单由你执行。
