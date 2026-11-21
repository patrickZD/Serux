---
id: GEN-TODO-001
title: Serux v0.1.0 手动终端 todo
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.1.0/plan.md
product_version: v0.1.0
---

# Serux v0.1.0 手动终端 todo

> 评审稿。任务编号 T1 到 T46，是第一个版本，下一版本从 T47 起。依据 `spec.md` 和 `plan.md`。每个任务先写失败的测试再实现（`CLAUDE.md` 测试策略），完成时贴出 verify 的输出。规模：S 为 1 到 2 个文件，M 为 3 到 5 个文件。任何任务触及超过 5 个文件就先拆分。
>
> 通用 verify 记作 `GATE`：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`，涉及前端时加 `npm run lint`、`npm run typecheck`、`npm test`。新增依赖的任务在开始前先取得你的确认（plan §9）。

## 阶段 0 文档闸门

- [x] **T1 设计闸门：把 plan 引入的设计变更写进文档**
  - 验收：
    - DESIGN.md §4.2 和 CLAUDE.md 目录结构加入 `serux-network`，并写明依赖方向（只依赖 `serux-types`）。
    - ADR-0028 最小窗口宽度与 ADR-0035 的 760 折点不再矛盾（P1）。
    - ADR-0035 和原型图 2 去掉"打开本机终端"卡片。
    - DESIGN.md §9 的 P-02 改为已决：默认 30 天，可改 7/30/90/永久。
    - DESIGN.md 新增文本日志格式条目（F-AUD-05）：时间戳 RFC 3339 本地时区，`<`/`>` 方向前缀，不可显示字节写 `\xNN`，默认文件名 `{device}_{connection}_{YYYYMMDD-HHMMSS}.log`。
    - spec 的 Q5、Q7 标为已决。
    - DESIGN.md 补上 v0.1 要实现但正文缺失的三节：欢迎页与工具条（T36）、快捷键与命令注册表（T39）、联网能力 `serux-network`（T44）。章节号只追加，不占用已有编号。Hook、MCP、Skill Git、Checkpoint、多会话、本机 PTY 六节随对应版本补。
  - Verify：`DOC_OWNER_ALLOWLIST=fae-tooling bash <standard>/scripts/check-frontmatter.sh docs`、`bash <standard>/scripts/lint-docs.sh docs`、人工评审。
  - 依赖：无。文件：`docs/DESIGN.md`、`CLAUDE.md`、`docs/decisions/0028-*.md`、`docs/decisions/0035-*.md`、`tasks/v0.1.0/spec.md`。规模：M。

### 检查点 C0（T1 之后）

- [ ] 文档变更已提交，你评审通过后再开始 T2。

## 阶段 1 基础

- [x] **T2 Cargo workspace 骨架、依赖方向检查、许可证闸门**
  - 验收：
    - 根 `Cargo.toml` 为 workspace，`crates/` 下有 `serux-types`、`serux-transport`、`serux-term`、`serux-policy`、`serux-console`、`serux-llm`、`serux-agent`、`serux-store`、`serux-network` 九个空 crate，每个只有 `lib.rs` 和一条通过的冒烟测试。
    - `tools/check-deps.py` 读 `cargo metadata`，违反 §4.2 依赖方向时返回非零（`serux-transport`、`serux-term` 不依赖 agent、llm、policy）。
    - `deny.toml` 按 ADR-0003 配置，`cargo deny check licenses` 通过。
    - `.gitlab-ci.yml` 有 `lint`、`test`、`deny`、`deps` 四个 job（runner 系统待 P-08）。
  - Verify：`cargo test --workspace`、`python -I tools/check-deps.py`、`cargo deny check licenses`。故意加一条违规依赖，确认 `check-deps.py` 报错，再撤销。
  - 依赖：T1。文件：`Cargo.toml`、`crates/*/Cargo.toml`（批量）、`tools/check-deps.py`、`deny.toml`、`.gitlab-ci.yml`。规模：M。

- [x] **T3 Tauri 2 外壳和 `serux-app`**
  - 验收：`src-tauri/` 为 `serux-app`，只做装配。`npm run tauri dev` 打开空白窗口。CSP 为 `default-src 'self'`，capability 只授予 Serux 自己的命令，不启用 shell、宽范围 fs、http 插件（§4.14）。
  - Verify：`npm run tauri dev` 手动确认窗口。`cargo test --workspace`。检查 `tauri.conf.json` 的 CSP 和 `capabilities/*.json` 没有被禁用的插件。
  - 依赖：T2。文件：`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-tauri/src/main.rs`、`src-tauri/capabilities/default.json`。规模：M。

- [x] **T4 `ui/` 前端骨架**
  - 验收：React、TypeScript strict、Vite。xterm.js 能在页面里渲染一个空终端。`any` 被 lint 规则禁止。`npm run lint`、`typecheck`、`test` 都有至少一个通过的测试。
  - Verify：`npm run lint`、`npm run typecheck`、`npm test`、`npm run tauri dev` 看到终端光标。
  - 依赖：T3。文件：`package.json`、`ui/vite.config.ts`、`ui/tsconfig.json`、`ui/src/main.tsx`、`ui/src/terminal/Terminal.tsx`。规模：M。

- [x] **T5 i18n 骨架与 CI 扫描**
  - 验收：`react-i18next`，`ui/src/i18n/en.json` 和 `zh.json`。`tools/check-i18n.mjs` 检查：两份 key 集合相等，JSX 文本节点和属性无硬编码字符串。故意写入一个硬编码字符串，扫描失败。语言按 OS locale 探测，首启弹一次选择并持久化（§4.16）。
  - Verify：`node tools/check-i18n.mjs`、`npm test`（locale 探测的单元测试）。
  - 依赖：T4。文件：`ui/src/i18n/index.ts`、`ui/src/i18n/en.json`、`ui/src/i18n/zh.json`、`tools/check-i18n.mjs`、`ui/src/i18n/i18n.test.ts`。规模：M。

- [x] **T6 主题变量与对比度测试**
  - 验收：`--srx-bg-*`、`--srx-fg-*`、`--srx-accent-*`、`--srx-risk-*`、`--srx-tag-*`、终端 ANSI 一组。深色、浅色、跟随系统，默认深色，首启弹一次选择。组件不写死色值（RL-19）。`tools/check-contrast.mjs` 验证风险色和标签文字在两个主题的各底色上不低于 4.5:1。
  - Verify：`node tools/check-contrast.mjs`、`npm test`。切换主题，肉眼确认终端区域深浅主题下可读。
  - 依赖：T4。文件：`ui/src/theme/tokens.css`、`ui/src/theme/useTheme.ts`、`tools/check-contrast.mjs`、`ui/src/theme/theme.test.ts`。规模：M。

### 检查点 C1（T6 之后）

- [ ] `GATE` 全绿。`cargo deny check licenses`、`tools/check-deps.py`、`node tools/check-i18n.mjs`、`node tools/check-contrast.mjs` 通过。`npm run tauri dev` 能打开窗口。
- [ ] 与你评审，通过后进入技术验证。

## 阶段 2 技术验证

- [x] **T7 构建基线：`tauri build` 实测**（Windows 部分完成；Ubuntu `cargo build --release` 待办，WSL2 里还没有 Rust 工具链）
  - 验收：Windows 上 `npm run tauri build` 成功。记录 exe 大小、安装包大小、冷启动到首屏的时间。WSL2 Ubuntu 上 `cargo build --release` 成功（只验证后端 crate，不含 Tauri 窗口）。结果写入 ADR-0001 的"验证"节，作为每个版本对比的基线，不设硬性上限。release profile 加 `lto`、`strip`、`codegen-units = 1`。
  - Verify：`npm run tauri build`，贴出产物大小。`wsl -d Ubuntu-22.04 -- cargo build --release --workspace`。
  - 依赖：T3。文件：`Cargo.toml`（profile）、`docs/decisions/0001-*.md`。规模：S。

- [x] **T8 终端仿真库评测（AC-57）**
  - 验收：脱敏的录制夹具放 `tests/fixtures/transcripts/`：vim 打开退出、htop 一屏、进度条 `\r` 覆盖、中文宽字符。评测程序把同一字节流喂给 `alacritty_terminal` 和 `vt100`，输出屏幕快照与期望对比。选定其一，结论和差异写入 ADR-0009，`cargo deny` 复核其许可证。引入前先取得你对该依赖的确认。
  - Verify：`cargo test -p serux-term --test emulator_eval`，`cargo deny check licenses`。夹具不含真实 IP、主机名、序列号。
  - 依赖：T2。文件：`crates/serux-term/Cargo.toml`、`crates/serux-term/tests/emulator_eval.rs`、`tests/fixtures/transcripts/*`（批量）、`docs/decisions/0009-*.md`。规模：M。

- [x] **T9 xterm.js 吞吐基准（AC-56 的 Windows 部分）**（Ubuntu 待办）
  - 验收：合成数据按 `<UI_THROUGHPUT_TARGET>`（2 MB/s）持续推送 60 秒，记录帧率、按键到回显延迟、空闲内存、`<UI_FLUSH_MS>` 为 16 和 50 时的差别。结果和校准后的初值写入 ADR-0001。不达标则在检查点 C2 停下评审，不继续。
  - Verify：`npm run tauri dev` 加 `tools/bench/throughput.html` 或等价的基准入口，贴出数字。
  - 依赖：T3、T4。文件：`ui/src/bench/throughput.ts`、`src-tauri/src/bench.rs`、`docs/decisions/0001-*.md`。规模：S。

### 检查点 C2（T9 之后）

- [ ] ADR-0009 选型和 ADR-0001 基线已提交。吞吐是否达标，由你评审。
- [ ] 不达标时回到 plan，调整 `<UI_FLUSH_MS>` 或渲染方案后再继续。

## 阶段 3 存储与字节通路

- [x] **T10 `serux-types` 领域类型**
  - 验收：`ConnectionId { kind, slug }`（`kind` 只取 `com`、`ssh`；`slug` 小写字母数字连字符，最长 32，ADR-0038）、`SessionId`、`DeviceId`、`LogFrame`、`AuditEvent`（公用字段 `seq`、`ts`、`session_id`、`type`、`actor`、`connection_id`、`payload`、`prev_hash`）、`TagId`。非法输入返回错误枚举，不 panic。
  - Verify：`cargo test -p serux-types`（非法 `kind`、超长 `slug`、大写字母的表驱动用例）。
  - 依赖：T2。文件：`crates/serux-types/src/{lib,ids,frame,event}.rs`。规模：M。

- [x] **T11 会话目录与 `<SERUX_HOME>`**
  - 验收：`SERUX_HOME` 环境变量覆盖默认 `~/.serux`（Windows `%USERPROFILE%\.serux`）。会话目录名 `<YYYYMMDD-HHMMSS>-<device-slug>-<short-id>`。创建、列出、按名读取。目录名在 Windows 上合法（连接 ID 的 `:` 映射为 `-`）。
  - Verify：`cargo test -p serux-store session_dir`。`SERUX_HOME` 指向临时目录的测试，不污染真实目录。
  - 依赖：T10。文件：`crates/serux-store/src/{lib,home,session_dir}.rs`、测试。规模：S。

- [x] **T12 `conn-<id>.jsonl` 帧编码、读回、属性测试**
  - 验收：每行一帧，字段 `v`、`ts`（RFC 3339 UTC 纳秒）、`dir`、`kind`、`enc`、`data`。解码后再编码得到原字节时用 `utf8`，否则用 `b64`。非法 UTF-8、GBK、半个多字节字符、NUL 往返逐字节相同（AC-49、RL-16）。崩溃后最后一行不完整时，读回丢弃该行并继续。
  - Verify：`cargo test -p serux-store frame`，含 `proptest` 往返属性测试（任意字节序列）。
  - 依赖：T10、T11。文件：`crates/serux-store/src/frame_codec.rs`、`crates/serux-store/src/frame_writer.rs`、测试。规模：M。

- [x] **T13 `events.jsonl` 追加写与哈希链**
  - 验收：`seq` 单调递增，每行含前一行的 SHA-256（ADR-0012）。篡改任一行后校验函数报告断点位置。v0.1 事件类型：`connection.state`、`log.gap`、`credential.filled`（不含内容）、`session.started`、`session.ended`。写入失败返回错误并向调用方暴露（RL-10 的 v0.1 部分：事件写不进时界面报警，终端继续）。
  - Verify：`cargo test -p serux-store events`，含篡改检测、磁盘满注入（只读目录）。
  - 依赖：T10、T11。文件：`crates/serux-store/src/{events,hash_chain}.rs`、测试。规模：S。

- [x] **T14 `meta.json`**
  - 验收：写入 `schema_version`（1）、`serux_version`、设备快照（`id`、`name`、`model_no`、`software_version`、标签的 `id` 与 `name` 快照）、连接配置（不含凭据，只存 `credential_ref`）。读取时忽略未知字段（向前兼容）。
  - Verify：`cargo test -p serux-store meta`，含"含未知字段的 JSON 能读"和"凭据字段不出现"的测试。
  - 依赖：T10、T11。文件：`crates/serux-store/src/meta.rs`、测试。规模：S。

- [x] **T15 凭据字节：`WriteBytes::Secret`、`secret_redacted` 帧**
  - 验收：`WriteBytes::Secret(Zeroizing<Vec<u8>>)`。写入会话记录时只出一帧 `kind=secret_redacted`，无 `data` 和长度。`Debug` 输出不含内容。使用后内存清零。前端状态快照里没有凭据（AC-50 的存储部分，RL-03）。引入 `zeroize` 前先取得你的确认。
  - Verify：`cargo test -p serux-store secret`，用金丝雀口令跑一遍写入，对 `conn-*.jsonl`、`events.jsonl`、`meta.json` 全文搜索命中数为 0。
  - 依赖：T12。文件：`crates/serux-types/src/secret.rs`、`crates/serux-store/src/frame_writer.rs`（改）、测试。规模：S。

- [x] **T16 `ByteLink` 契约、`MemLink`、有界通道与 `log.gap`**
  - 验收：`ByteLink` trait（§4.4）：`write`、`subscribe`、`state`。`MemLink` 提供内存实现和 fake console（回显、延时、断线注入）。会话记录写入队列上限 `<LOG_QUEUE_BYTES>`（8 MiB），溢出写 `log.gap` 并报警，读循环不阻塞（AC-51）。
  - Verify：`cargo test -p serux-transport -p serux-store gap`。人为让写入端阻塞，确认读循环仍在推进，`log.gap` 出现一次且带丢失字节数。
  - 依赖：T10、T12、T13。文件：`crates/serux-transport/src/{lib,link,mem_link}.rs`、`crates/serux-store/src/recorder.rs`、测试。规模：M。

- [x] **T17 行日志**
  - 验收：去除 ANSI 转义序列，`\r` 覆盖只保留最终行，每行记录时间戳和在 `conn-<id>.jsonl` 中的字节偏移，用于"跳回原文"。GBK 解码用有损模式，原始字节不变（§4.5）。
  - Verify：`cargo test -p serux-term line_log`，用 T8 的进度条夹具。
  - 依赖：T10、T16。文件：`crates/serux-term/src/{lib,line_log,ansi}.rs`、测试。规模：S。

- [x] **T18 无头终端模型**
  - 验收：封装在 `serux-term` 的 trait 之后（D5）。提供屏幕快照、备用屏幕检测、光标行。resize 同步。用 T8 选定的库。
  - Verify：`cargo test -p serux-term screen`，vim 夹具检测到备用屏幕，htop 夹具快照与期望一致。
  - 依赖：T8、T17。文件：`crates/serux-term/src/{screen,emulator}.rs`、测试。规模：M。

- [x] **T19 前端终端面板**
  - 验收：终端字节经 `tauri::ipc::Channel` 每 `<UI_FLUSH_MS>` 批量推送，直接写入 xterm.js 实例，不进 React state（ADR-0013、§4.15）。用户输入 `onData` 经 `terminal_input(connection_id, bytes)` 回到后端写入 `ByteLink`。resize 同步到后端。演示连接（`MemLink` 加 fake console）可见、可输入。
  - Verify：`npm test`（面板挂载、销毁时释放监听）、`npm run tauri dev` 手动输入和回显。
  - 依赖：T4、T9、T16。文件：`ui/src/terminal/{TerminalPanel.tsx,channel.ts}`、`src-tauri/src/terminal.rs`、`src-tauri/src/main.rs`（改）。规模：M。

- [x] **T20 异常退出恢复（AC-52）**
  - 验收：应用异常退出后重新打开，会话未写 `session.ended` 的，标记为 `interrupted`，恢复提示可见。
  - Verify：`cargo test -p serux-store recover`，杀进程模拟，下次启动读到 `interrupted`。
  - 依赖：T11、T13。文件：`crates/serux-store/src/recover.rs`、`src-tauri/src/main.rs`（改）、测试。规模：S。

### 检查点 C3（T20 之后）：磁盘格式冻结

- [x] `GATE` 全绿。AC-49、AC-50（存储部分）、AC-51、AC-52 通过。演示连接的字节显示到终端并无损写入会话目录。（2026-11-18 评审通过。AC-50 的前端快照部分留到 T32、T43。）
- [x] `meta.json`、`conn-<id>.jsonl`、`events.jsonl` 的格式冻结，`schema_version` 为 1。此后改动要升版本。你评审后进入设备与串口。

## 阶段 4 设备与标签

- [x] **T21 设备档案**
  - 验收：设备字段 `id`（由 `name` 生成 slug，可改，同机唯一）、`name`（必填）、`modelNo`（选填，自由输入，历史值作候选）、`softwareVersion`（选填，自由输入，历史值作候选）、`tags`（选填）。存盘键与其他字段一致用 snake_case（`model_no`、`software_version`），前端 TypeScript 字段为 `modelNo`、`softwareVersion`。存 `<SERUX_HOME>/devices.json`，带 `schema_version`，读取时忽略未知字段。只填名称即可保存，型号、软件版本和标签留空不报错（AC-60）。设备改名不改 `id`。新建设备对话框按原型图 6。
  - Verify：`cargo test -p serux-store device`（只填名称、重名 slug 自动加后缀、改名保持 id）。`npm test`（表单只填名称能提交）。
  - 依赖：T10、T11。文件：`crates/serux-store/src/device.rs`、`src-tauri/src/device.rs`、`ui/src/device/DeviceForm.tsx`、`ui/src/i18n/{en,zh}.json`（改）。规模：M。

- [x] **T22 客户标签库与胶囊选择器**
  - 验收：标签库 `<SERUX_HOME>/tags.json`，每条 `id`、`name`、`kind`（v0.1 只有 `customer`）、`color`（6 色色板按顺序分配，可改）、`created_at`。选择器：搜索、按最近使用排序、无匹配时出现"新建"、新建后写入标签库。胶囊一行最多 3 个，其余折叠为 `+N`。删除被设备引用的标签前提示。改名后旧会话 `meta.json` 仍显示快照名。胶囊文字在两个主题下对比度不低于 4.5:1（AC-54、ADR-0041）。
  - Verify：`cargo test -p serux-store tags`、`npm test`（折叠、新建、被引用删除提示）、`node tools/check-contrast.mjs`。
  - 依赖：T6、T21。文件：`crates/serux-store/src/tags.rs`、`ui/src/tags/{TagPill,TagPicker}.tsx`、`ui/src/theme/tokens.css`（改）、`ui/src/i18n/*.json`（改）。规模：M。

### 检查点 C4（T22 之后）

- [x] `GATE` 全绿。AC-54、AC-60 通过。手动：建一个只有名称的设备，再建一个带型号和两个标签的设备，重启后都在。（2026-11-18 评审通过。`node e2e/run.mjs c4-devices` 10 项检查全部通过；设备列表、新建表单、标签选择器、标签管理的界面由你在预览和真实窗口确认。设备管理列表页和标签管理页不在图 6 内，是按同一套卡片规则补的设计。）

## 阶段 5 串口

- [x] **T23 `serialport` 接入与 `SerialLink`**
  - 验收：每个打开的端口一个阻塞读线程，经 channel 桥接到 tokio。`SerialLink` 实现 `ByteLink`。读循环不等待任何消费者。端口被占用、权限不足、端口消失时返回对应错误枚举，不 panic。引入 `serialport` 前先取得你的确认。
  - Verify：`cargo test -p serux-transport serial`（`socat` 在 WSL2 创建虚拟串口对，收发一致）。Windows 上用 `MemLink` 替代，同一套契约测试都过。
  - 依赖：T16。文件：`crates/serux-transport/src/serial/{mod,link,error}.rs`、`crates/serux-transport/tests/serial_pair.rs`。规模：M。

- [x] **T24 串口枚举与 USB 标识（F-SER-01、F-DEV-04）**
  - 验收：枚举返回端口名、USB 描述、VID、PID、序列号、接口号。同一块转接板端口号变化后（`COM5` 变 `COM7`）按 USB 标识识别为同一个，连接 ID 不变（AC-45）。蓝牙虚拟串口和无 USB 信息的端口正常显示，标识为空。
  - Verify：`cargo test -p serux-transport enumerate`（用伪造的端口列表测匹配逻辑）。本机运行，列出 COM3、COM16。
  - 依赖：T23。文件：`crates/serux-transport/src/serial/{enumerate,identity}.rs`、测试。规模：S。

- [x] **T25 线路参数与 DTR/RTS（F-SER-02、F-SER-03）**
  - 验收：波特率（含自定义）、数据位、校验、停止位、流控（none、RTS/CTS、XON/XOFF）。DTR、RTS 在打开时的电平显式配置，默认打开时 DTR 不拉高，界面显示打开后的当前电平。新建串口会话对话框按原型图 5。
  - Verify：`cargo test -p serux-transport params`、`npm test`（对话框校验自定义波特率的合法范围）。
  - 依赖：T23、T24。文件：`crates/serux-transport/src/serial/params.rs`、`ui/src/serial/NewSerialDialog.tsx`、`src-tauri/src/serial.rs`、`ui/src/i18n/*.json`（改）。规模：M。

- [x] **T26 发送设置与 Break（F-SER-06、F-SER-08）**
  - 验收：换行符 CR、LF、CRLF，本地回显，字符间延时，行间延时。发送 Break 信号。输入缓冲小的 Bootloader 场景下，按字符间延时节流发出。
  - Verify：`cargo test -p serux-transport send_opts`（延时的单调性，用 `MemLink` 记录发送间隔）。
  - 依赖：T23。文件：`crates/serux-transport/src/serial/send.rs`、`ui/src/serial/SendOptions.tsx`、测试。规模：S。

- [x] **T27 视图、编码、搜索、粘贴、时间戳与日志录制（F-SER-04、F-SER-05、F-TERM-03）**
  - 验收：文本视图和 HEX 视图切换，显示层编码 UTF-8 和 GBK 切换且不改动存储字节（RL-16）。每行带主机接收时间戳。搜索支持可选正则。多行粘贴到串口前提示确认，并按 T26 节流。回滚缓冲区上限 `<SCROLLBACK_LINES>`（10000），超出部分从会话记录检索。
  - Verify：`npm test`（搜索、粘贴确认）、`cargo test -p serux-term encoding`（同一份字节在 UTF-8 与 GBK 下显示不同，存储字节相同）。引入 `encoding_rs` 前先取得你的确认。
  - 依赖：T12、T17、T19、T26。文件：`crates/serux-term/src/encoding.rs`、`ui/src/terminal/{HexView,Search,PasteGuard}.tsx`、`ui/src/terminal/TerminalPanel.tsx`（改）。规模：M。

- [x] **T28 热插拔与 Linux 权限提示（AC-53、F-SER-09）**
  - 验收：每 `<HOTPLUG_POLL_MS>`（1000 ms）枚举一次，端口消失时连接转 `reconnecting`，重新出现时按 VID、PID、序列号、接口号重开，可关闭自动重开（F-DEV-04）。Linux 下打开串口因权限失败时显示把当前用户加入 `dialout` 的命令（AC-15）。
  - Verify：`cargo test -p serux-transport hotplug`（注入端口消失与重现）。WSL2 里 `socat` 断开重建对。`GATE`。
  - 依赖：T24、T25。文件：`crates/serux-transport/src/serial/hotplug.rs`、`crates/serux-transport/src/serial/error.rs`（改）、`ui/src/serial/PermissionHint.tsx`、测试。规模：M。

### 检查点 C5（T28 之后）

- [x] `GATE` 全绿。AC-45、AC-53 的 M 层通过。用 `MemLink` 或 WSL2 虚拟串口完成：打开、收发、HEX、GBK、搜索、热插拔重开。（2026-11-18 评审通过。Windows 与 WSL2 Ubuntu 22.04 上传输层 `serial_pair` 12 项、全部 crate 测试通过；真实窗口 `node e2e/run.mjs c5-terminal` 21 项通过，覆盖回显、每行时间戳、HEX、GBK、查找。AC-45、AC-53 的 M 层由假端口列表的单元测试覆盖，没有真实 USB 拔插。）
  - 已知缺口，不影响 C5，归属如下：Break、多行粘贴节流、`Supervisor` 的定时驱动尚未接进真实会话，并入 T35；终端查找只覆盖 10000 行回滚缓冲区，会话记录里的查找并入 T41；终端工具条、查找栏、粘贴确认还没有样式，并入 T35。
- [x] AC-53 的 H 层需要 USB 转串口，登记到 T46 检查单。（T46 验收已列 CH340、CP210x、FTDI 拔插，由你按检查单执行。）

## 阶段 6 SSH

- [x] **T29 `russh` 接入与 `SshLink`（F-SSH-03）**
  - 验收：每个 SSH 连接一条 TCP 连接，用户终端走 PTY channel，随窗口尺寸发送 window-change。`SshLink` 实现 `ByteLink`。用进程内 `russh` 测试服务器收发一致。引入 `russh` 前先取得你的确认。
  - Verify：`cargo test -p serux-transport ssh`（进程内测试服务器，echo 往返、resize 被服务器收到）。
  - 依赖：T16。文件：`crates/serux-transport/src/ssh/{mod,link,error}.rs`、`crates/serux-transport/tests/ssh_server.rs`。规模：M。

- [ ] **T30 认证方式（F-SSH-01）**
  - 验收：密码、公钥（Ed25519、ECDSA、RSA，OpenSSH 格式）、keyboard-interactive。私钥口令走 `WriteBytes::Secret`。认证失败返回 `auth_failed`，不重试其他凭据（F-CRED-03）。
  - Verify：`cargo test -p serux-transport ssh_auth`（三种认证各一个成功用例，错误口令一个失败用例，失败后服务器端只见到一次尝试）。
  - 依赖：T15、T29。文件：`crates/serux-transport/src/ssh/auth.rs`、`ui/src/ssh/NewSshDialog.tsx`、测试。规模：M。
  - 进度（2026-11-18）：后端完成并提交（`038871b`），`ssh_auth` 10 项通过。`NewSshDialog.tsx` 未做：对话框要保存凭据（T32）并弹主机密钥确认（T31）才能连通，改为排在 T32 之后，届时 T30 再勾选。
- [ ] **T31 主机密钥校验（F-SSH-02、AC-11）**
  - 验收：`<SERUX_HOME>/known_hosts`（OpenSSH 格式），可只读导入 `~/.ssh/known_hosts`。首次连接显示指纹，FAE 确认后记录。指纹变化时阻止连接，显示新旧指纹，FAE 显式选择后才继续（RL-07）。**确认前不发送任何认证信息**。
  - Verify：`cargo test -p serux-transport host_key`（首次未知、已知匹配、已知变化三个用例，变化用例里测试服务器断言没有收到认证请求）。
  - 依赖：T29。文件：`crates/serux-transport/src/ssh/host_key.rs`、`ui/src/ssh/HostKeyPrompt.tsx`、测试。规模：M。
  - 进度（2026-11-18）：后端完成，`ssh_host_key` 10 项通过，含变化的密钥被阻止且服务器没收到认证请求、询问期间不发送任何东西、导入文件只读。`HostKeyPrompt.tsx` 未做，和 T30 的 `NewSshDialog.tsx` 一起排在 T32 之后，届时 T30、T31 再勾选。

- [ ] **T32 凭据存储（F-CRED-01、F-CRED-03）**
  - 验收：`keyring` 存 SSH 密码和私钥口令（Windows Credential Manager，Linux Secret Service）。引用格式 `cred://<device_id>/<name>`，`meta.json` 只存引用。Secret Service 不可用时不持久保存，改为每次弹安全输入框，不提供明文文件存储。引入 `keyring` 前先取得你的确认。
  - Verify：`cargo test -p serux-store credential`（用 mock 后端，不碰真实凭据库）。金丝雀口令跑完认证后，会话目录和前端状态快照全文命中数为 0。
  - 依赖：T15、T30。文件：`crates/serux-store/src/credential.rs`、`ui/src/ssh/SecureInput.tsx`、测试。规模：M。
  - 进度（2026-11-19）：维护者批准引入依赖，实际引入 `keyring-core`、`windows-native-keyring-store`、`zbus-secret-service-keyring-store`（不用 `keyring` 本体，原因见 DESIGN.md §4.12）。后端完成：`credential` 11 项通过（含金丝雀）。真实 Windows 凭据库用 `cargo test -p serux-store --test os_credential_store -- --ignored` 手动验证，已通过；Linux Secret Service 未验证，登记到 T46。`SecureInput.tsx` 未做，和 `NewSshDialog.tsx`、`HostKeyPrompt.tsx` 一起做。

- [ ] **T33 keepalive、断线与手动重连（F-SSH-05、AC-59）**
  - 验收：keepalive 失败后连接转 `disconnected`（不自动重连）。界面显示断线提示和重连按钮。手动重连重新校验主机密钥，指纹变化则阻止。写 `connection.state` 事件。
  - Verify：`cargo test -p serux-transport ssh_reconnect`（杀掉测试服务器，状态转 `disconnected`，不发起任何新连接尝试；重启服务器后手动重连成功）。
  - 依赖：T31。文件：`crates/serux-transport/src/ssh/keepalive.rs`、`ui/src/ssh/DisconnectBanner.tsx`、测试。规模：S。
  - 进度（2026-11-19）：后端完成，`ssh_reconnect` 10 项通过：沉默的服务器和干净断开都被发现，断线后 1.5 秒内没有任何新连接，手动重连成功，指纹变化时重连被阻止且服务器没收到认证。变异检查：关掉 keepalive，沉默测试超时失败。新增 `ConnectionStatus`（`serux-types`）和 `connection_state_payload`。**`connection.state` 事件没有写盘**：整个应用目前没有任何地方写这个事件（串口也没有），事件写入要接到会话生命周期，随 T35 一起做。`DisconnectBanner.tsx` 未做，和 T30、T31、T32 的界面一起。

- [x] **T34 转发限制（F-SSH-06）**
  - 验收：不启用 agent forwarding 和端口转发，服务器端请求这两项时被拒绝。ProxyJump 保留配置项，v0.1 不投入测试。
  - Verify：`cargo test -p serux-transport ssh_forwarding`（测试服务器请求 `auth-agent-req` 和 `tcpip-forward`，均被拒绝）。
  - 依赖：T29。文件：`crates/serux-transport/src/ssh/forwarding.rs`、测试。规模：S。
  - 进度（2026-11-19）：完成，`ssh_forwarding` 6 项通过。测试发现 `russh` 默认接受服务器主动打开的所有通道，修复前 6 项全部失败。现在 agent、X11、forwarded 与 direct 的 tcpip 和 streamlocal、服务器反向打开的 session 都被拒绝。变异检查：把 agent 通道改回接受，对应测试失败。

### 检查点 C6（T34 之后）

- [x] `GATE` 全绿。AC-11、AC-59 通过。测试服务器上：密码和公钥登录、指纹变化被拦截且服务器没收到认证信息、断线后手动重连。（2026-11-19 评审通过，**范围为后端**。依据：`ssh_auth` 10 项、`ssh_host_key` 10 项、`ssh_reconnect` 10 项、`ssh_forwarding` 6 项、`credential` 11 项，全 workspace 测试、clippy、fmt、`check-deps.py`、`cargo deny` 全绿。AC-11 和 AC-59 中“界面”部分没有验证：`NewSshDialog.tsx`、`HostKeyPrompt.tsx`、`SecureInput.tsx`、`DisconnectBanner.tsx` 四个界面未做，随 T35 之后统一补，T30、T31、T32、T33 在界面完成后再勾选。`connection.state` 事件写盘并入 T35。Linux 的 Secret Service 与 SSH 行为登记到 T46。）

## 阶段 7 外壳

- [x] **T35 主界面三区布局与会话接线（§3.1）**，拆分方案见 `tasks/v0.1.0/t35-split.md`（2026-11-19 评审通过：SSH 与串口参数 v0.1 不保存；会话目录在第一次成功打开连接时创建，关闭最后一个连接时写 `session.ended`）。五步全部完成后才勾选本项，同时勾选 T30 到 T33。
  - [x] **T35a** 后端会话层：`Sessions` 持有真实 `ByteLink`；`session_open_serial`；创建会话目录并写 `meta.json`、`conn-<id>.jsonl`；写 `session.started`、`session.ended`、`connection.state`；拒绝同一设备第二个已连接的串口（F-SER-10）。
  - [x] **T35b** 串口接线：`Supervisor` 定时驱动并上报状态；发送 Break；多行粘贴走 `send_paced`。
    - 进度（2026-11-19）：完成。`SwitchLink` 让屏幕流和记录跨热插拔保持订阅；`session_send_break`、`session_paste` 两个命令和 `connection-state` 事件见 DESIGN.md §4.14.1。`serial_monitor` 10 项、`serial_commands` 9 项、`serial_session` 11 项、前端 `TerminalPanel` 31 项通过。变异检查：去掉旧链路收尾转发的循环，对应测试失败。**尚未在真实串口上验证**：热插拔和 Break 的实机项在 T46 检查单里做，界面入口（Break 菜单项、状态点）在 T35e 接上。
  - [x] **T35c** SSH 后端接线：`session_open_ssh`；主机密钥与凭据询问事件；断线事件与重连命令。
    - 进度（2026-11-19）：完成，格式见 DESIGN.md §4.14.2。`ssh_prompt` 12 项、`ssh_session` 9 项、`ssh_monitor` 10 项、`ssh_commands` 13 项通过，全仓 `cargo test --workspace` 646 项、clippy、fmt 通过。变异检查：取消仍带口令、凭据库失败退回询问、忽略已保存凭据、断线时允许重连、旧链路不释放、拨号标志卡住、空主机放行、密钥变化被当成拒绝，改成这些错误写法后对应测试都失败。**没有对真实 SSH 服务器做端到端验证**：`session_open_ssh` 的 Tauri 接线（事件发出、`SshLink` 的真实连接）只靠编译和分层测试覆盖，端到端要等 T35d 的界面接上后在 `npm run tauri dev` 里手动做，并登记到 T46。v0.1 不保存 SSH 参数和凭据，每次连接都询问。
  - [x] **T35d** SSH 界面：`NewSshDialog`、`HostKeyPrompt`、`SecureInput`、`DisconnectBanner`。
    - 进度（2026-11-19）：四个组件和 `ui/src/ssh/api.ts` 完成，`ui/src/ssh` 下 58 项通过，全量前端 543 项、`typecheck`、`lint`、`check:i18n`、`check:contrast` 通过。变异检查：不清空口令框、口令框不遮盖、浏览器自动补全开启、可重复提交、默认焦点落在“信任”、Escape 变成信任、变化的密钥用普通措辞、不显示旧指纹、取消被当成错误、重试不清旧错误、端口校验放行、同一拍内重复提交、丢掉私钥口令标记、显示后端原始文本、选私钥方式不选文件、切走后仍带旧私钥，改成这些错误写法后对应测试都失败。**四个组件还没有被任何页面使用**（接线在 T35e），所以这里只勾 T35d，T30 到 T33 等 T35e 之后再勾。`defaultConnectionName` 加了可选后缀参数，SSH 连接名为 `<设备>-ssh`，串口行为不变。**没有在真实窗口里看过**：布局和焦点只在 jsdom 里验证，真实渲染要等 T35e 接上后用 `npm run tauri dev` 看。
  - [x] **T35e** 主界面外壳：设备列表加连接状态点、标签页、状态栏、左栏折叠；`App.tsx` 去掉 `com:demo`。
    - 进度（2026-11-20）：代码完成，**未勾选**：拆分文档要求在真实窗口里验证后才勾，这一步还没做。已做：标签页（带状态点）、最小空状态、状态栏（只有会话数）、新建串口和 SSH 对话框接线、关闭按钮、启动时找回连接并接回屏幕、常驻询问处理器、终端启动横幅、`App.tsx` 不再使用 `com:demo`。**没做**：左栏设备列表和左栏折叠，设备列表仍在“设备”按钮打开的面板里，与原型图 3 的三栏布局不同；这一项没有挡住任何功能，单独排期。后端 `terminal_open` 和 `MemLink` 演示会话暂留，只被测试和基准页使用。前端 715 项、Rust 689 项通过，各层做过变异检查。**待你在 `npm run tauri dev` 里验证**：(1) 用真实串口新建会话，横幅和设备输出都出现，输入回车能换行；(2) 保存一个前端文件触发重载，标签页和状态点还在，最近输出被补回，之后的输出继续显示；(3) 重载后点关闭，串口被释放，能再次打开；(4) 拔掉再插回转接板，状态点经过橙色回到绿色；(5) 用 vim 或 top 时重载，记下画面是否错乱（已知限制，见 DESIGN.md 4.14.3）；(6) SSH 到一台设备：首次连接出现指纹确认，选信任后登录，口令框遮盖，断开后出现重连条。
  - 原验收与并入项（C5、C6）如下，按上面五步分配：
    - `NewSshDialog.tsx`（T30）：新建 SSH 会话，认证方式三选一。
    - `HostKeyPrompt.tsx`（T31）：未知主机显示指纹，密钥变化时同时显示新旧指纹。
    - `SecureInput.tsx`（T32）：凭据库不能持久保存时，每次使用弹出输入框。
    - `DisconnectBanner.tsx`（T33）：断线提示和重连按钮，AC-59 的界面部分。
    - `connection.state` 事件写盘：状态变化时由会话层调用 `connection_state_payload` 写入 `events.jsonl`，串口和 SSH 都要写。目前整个应用没有任何地方写这个事件。
    - 四个界面完成并通过后，T30、T31、T32、T33 才勾选。
  - 补充进度（2026-11-20，未打勾）：左栏设备栏已做（`DeviceBar`，设备、标签、连接状态点、折叠成 48px 图标条、`Ctrl+[`）。图标条上悬停弹出子面板、按窗口宽度自动折叠没做，见 DESIGN §3.1.6。仍需在真实窗口里验证后 T35 才能打勾。
  - 规模：并入后超过 5 个文件，开工前先拆分，拆分方案先给你评审。
  - Verify：`npm test`（设备列表渲染、标签页增删切换）、`npm run tauri dev` 手动。
  - 依赖：T19、T21、T22。文件：`ui/src/shell/{DeviceList,TabBar,StatusBar}.tsx`、`ui/src/shell/Shell.tsx`、`ui/src/i18n/*.json`（改）。规模：M。

- [ ] **T36 欢迎页与响应式工具条（ADR-0035、AC-40、AC-41）**
  - 验收：首次启动或所有会话关闭后显示欢迎页，有三张快速入口卡片（新建串口会话、新建 SSH 会话、恢复上次会话），不含"打开本机终端"。最近会话最多 5 条，带 COM 和 SSH 类型标签。新建会话后欢迎页被工作区替换，关闭全部会话回到欢迎页。v0.1 工具条只有新建会话、设备两个按钮，宽度小于 1200 时隐藏文字标签，窗口最小宽度 720 时两个按钮仍可见。不出现会话管理、分屏、同步输入、录制、导入/导出、Skills、AI 按钮。
  - Verify：`npm test`（三个宽度的组件快照，欢迎页与工作区切换）、手动缩放窗口。
  - 依赖：T35。文件：`ui/src/shell/{Welcome,Toolstrip}.tsx`、`ui/src/shell/Welcome.test.tsx`。规模：M。
  - 进度（2026-11-20，未打勾）：最近会话已接通（`session_recent`，DESIGN §4.14.4）：最多 5 条、带 COM 或 SSH 标签，点击打开同类型对话框并预选设备，“恢复上次会话”卡片可用。与验收原文的差别：点击不会直接重连，因为 v0.1 不保存连接参数和凭据（t35-split 已定）。欢迎页响应式只靠 CSS 规则测试证明，没有在真实窗口里缩放过。

- [x] **T37 自绘标题栏（ADR-0028、ADR-0036、AC-42）**
  - 验收：从左到右依序为 logo、菜单、拖拽区、搜索、折叠按钮、设置、分隔线、最小化、最大化、关闭。关闭按钮距窗口右边缘 0 px。四边 4px、四角 8×8 的缩放命中区。菜单栏为文件、编辑、视图、会话、设备、工具、帮助，不含 AI 和 Skills。窗口阴影按主题。
  - Verify：`npm test`（DOM 顺序断言、关闭按钮的 `right` 偏移断言）、手动：Windows 11 拖动、缩放、最大化。
  - 依赖：T6、T35。文件：`ui/src/shell/TitleBar.tsx`、`ui/src/shell/WindowControls.tsx`、`src-tauri/tauri.conf.json`（`decorations: false`）、`src-tauri/capabilities/default.json`（改）。规模：M。
  - 进度（2026-11-20，未打勾）：组件、菜单、缩放命中区、窗口权限已做，前端 767 个测试通过，变异检查 22 项只剩 1 个等价变异。未做：窗口阴影（DESIGN §3.1.4 说明原因）；搜索、折叠按钮、设置为灰色占位；菜单里只有新建会话、设备管理、关闭标签、退出有动作。没有在真实窗口里验证拖动、缩放、最大化、关闭，所以不打勾。

- [x] **T38 设置面板（ADR-0028）**
  - 验收：模态窗口，分区：语言与外观（语言、主题、字号）、日志与存储（保存路径默认 `%USERPROFILE%\.serux\sessions`、保留时长、当前占用、立即清理）、终端设置、快捷键。AI、模型端点、Skill、Hook、MCP 分区在 v0.1 不出现。设置改动立即生效并持久化到 `<SERUX_HOME>/config.toml`。
  - Verify：`npm test`（各分区渲染、语言和主题切换持久化）。
  - 依赖：T5、T6、T35。文件：`ui/src/settings/{SettingsModal,Appearance,Storage,Terminal}.tsx`、`crates/serux-store/src/config.rs`、`src-tauri/src/settings.rs`。规模：M。
  - 进度（2026-11-20，未打勾）：`config.rs`、`settings_get/set`、设置窗口（语言与外观、日志与存储只读路径与保留时长、终端回滚行数、快捷键占位）、标题栏齿轮和 `Ctrl+,` 已做。界面字号目前只改终端字号和 `--srx-font-size` 变量，其余界面用固定 px，不会跟着变。占用与立即清理并入 T42；快捷键分区等 T39。没有在真实窗口里验证，所以不打勾。

- [x] **T39 快捷键子集（ADR-0032、AC-34、AC-35）**
  - 验收：`keymap.toml` 加载，同作用域内键位唯一，冲突时设置面板红色提示且不允许保存（RL-27）。文件损坏时回落默认，并提示一次。注册 6 个命令：`terminal.next_tab`（`Ctrl+Tab`）、`session.new`（`Ctrl+T`）、`terminal.close_tab`（`Ctrl+W`，terminal）、`device.toggle_sidebar`（`Ctrl+[`）、`settings.open`（`Ctrl+,`）、`palette.open`（`Ctrl+K`）。`Ctrl+W` 在终端聚焦时关闭终端标签，焦点在其他区域时按兜底作用域处理。引入 `toml` 前先取得你的确认。
  - Verify：`cargo test -p serux-store keymap`（损坏文件回落默认）、`npm test`（冲突检测、`Ctrl+W` 按作用域分派）。
  - 依赖：T35、T38。文件：`crates/serux-store/src/keymap.rs`、`ui/src/keys/{keymap,dispatch}.ts`、`ui/src/settings/Shortcuts.tsx`、测试。规模：M。
  - 进度（2026-11-20，未打勾）：`keymap.rs`（26 个测试）、`keymap_get/set`、`ui/src/keys/`、设置里的快捷键分区、菜单键位提示、终端 `data-focus-scope` 已做。四条已有处理函数的命令生效：`session.new`、`terminal.next_tab`、`terminal.close_tab`、`settings.open`；`device.toggle_sidebar`（设备栏未做）和 `palette.open`（T40）在功能上线前不拦截按键，设置里标注“暂不可用”。没有在真实窗口里验证，所以不打勾。

- [ ] **T40 命令面板（ADR-0027、AC-58）**
  - 验收：`Ctrl+K` 打开。输入设备名、连接名或客户标签，模糊匹配并列出；回车跳转到对应设备或标签页。同时包含最近会话和应用命令（新建串口会话、新建 SSH 会话、打开设置）。不出现 Skill、记忆、AI 命令条目。`Esc` 关闭。
  - Verify：`npm test`（输入"N60"找到设备，输入标签名找到带该标签的设备，输入不存在的词显示无结果，不出现 AI 条目）。
  - 依赖：T35、T39。文件：`ui/src/palette/{CommandPalette,search}.tsx`、`ui/src/palette/palette.test.tsx`、`ui/src/i18n/*.json`（改）。规模：S。
  - 补充进度（2026-11-20）：最近会话条目已加入（同上命令）。验收原文的条目现已齐全。
  - 进度（2026-11-20，未打勾）：搜索、面板、三处入口、焦点还原已做。验收里的“最近会话”条目没做：它依赖读会话记录的后端命令（同 T36），DESIGN §3.1.5 已写明。其余条目为应用命令、已打开的连接、设备。没有在真实窗口里验证，所以不打勾。

- [ ] **T41 文本日志导出与会话目录导出（AC-55、AC-16）**
  - 验收：导出文本日志：每行带时间戳（RFC 3339 本地时区）和 `<`/`>` 方向前缀，不可显示字节写成 `\xNN`，不修改原始记录。默认文件名 `{device}_{connection}_{YYYYMMDD-HHMMSS}.log`，导出对话框可改。另提供"导出会话目录"（复制整个会话目录）。未配置任何模型端点时这两项都可用。
  - Verify：`cargo test -p serux-store export_log`（含 `\x00`、`\x1b`、GBK 字节的夹具，导出后原始 `conn-*.jsonl` 哈希不变）。
  - 并入项（C5 评审，2026-11-18，你同意）：终端查找（T27）只覆盖当前 10000 行回滚缓冲区。T41 读会话记录文件时，同时提供"在会话记录里查找"：按 `conn-<id>.jsonl` 的行日志检索，命中项能跳到原始字节偏移（`LineLog` 已记录每行的偏移）。查找栏在回滚内无命中时给出"在会话记录中继续查找"入口。后端只读，不改记录。
  - 规模：并入后超过 5 个文件，开工前先拆分，拆分方案先给你评审。
  - 依赖：T12、T27。文件：`crates/serux-store/src/export_log.rs`、`src-tauri/src/export.rs`、`ui/src/export/ExportDialog.tsx`、测试。规模：M。
  - 进度（2026-11-21，未打勾）：按 `t41-split.md` 拆成 a、b、c、d 四步，都已做完并提交。a 文本日志格式化（时间固定北京时间 +08:00，经确认）；b 后端命令（新增依赖 `tauri-plugin-dialog`，经批准；窗口不传路径）；c 导出窗口，入口为菜单和命令面板；d 在会话记录里查找，形态改为“查找栏无命中时多一个按钮，打开只读的记录查看面板”，命中用行号定位而不是字节偏移（原文写“跳到字节偏移”，终端屏幕回不到几万行以前，偏移对窗口无用，已写进 DESIGN §4.14.7）。没有在真实窗口里验证，所以不打勾。

- [ ] **T42 保留天数与清理（F-AUD-04）**
  - 验收：默认 30 天，可改 7、30、90、永久。启动时按会话目录名里的时间戳清理过期会话，不读会话内容。设置页显示当前占用，"立即清理"按钮可手动清除，清除前确认。清理不影响正在使用的会话。
  - Verify：`cargo test -p serux-store retention`（造 3 个不同日期的会话目录，保留 30 天时只删最旧的，正在写入的会话不删）。
  - 依赖：T11、T38。文件：`crates/serux-store/src/retention.rs`、`ui/src/settings/Storage.tsx`（改）、测试。规模：S。
  - 进度（2026-11-20，未打勾）：`retention.rs`（21 个测试，含 Windows 上被占用文件和目录联接）、`storage_usage` 和 `storage_clean`、启动清理、设置里的占用与“立即清理”（先确认）已做。默认改为 30 天并增加 7 天档，是按 PRD 对 T38 默认值的改动，已在 DESIGN §4.13.1、§4.13.2 写明。没有在真实窗口里验证，尤其是启动清理会不会误删，请先在测试数据上试。

### 检查点 C7（T42 之后）

- [ ] `GATE` 全绿。AC-16、AC-34、AC-35、AC-40 到 AC-42、AC-55、AC-58 通过。
- [ ] 手动完整流程：建设备、打标签、连串口和 SSH、搜索、导出、重启后恢复，在 Windows 11 上走一遍。你评审通过后进入收尾。

## 阶段 8 收尾

- [ ] **T43 金丝雀全流程（AC-50）**
  - 验收：预置金丝雀口令，跑完 SSH 登录、导出全流程。会话目录、导出文件、前端状态快照（序列化导出）里金丝雀命中数为 0。
  - Verify：`cargo test -p serux-store --test canary`、`npm test -- canary`。
  - 依赖：T15、T32、T41。文件：`crates/serux-store/tests/canary.rs`、`ui/src/test/canary.test.ts`、`tests/fixtures/canary/*`。规模：S。
  - 进度（2026-11-21，未打勾）：后端 `crates/serux-store/tests/canary.rs` 4 项：会话目录、导出的文本日志、复制出的会话目录、记录查找和前后文返回值，都查口令的明文、小写、base64、URL-safe base64、小写和大写十六进制、`\xNN` 转义写法；每项另有一个非口令的标记行必须能找到，防止流程什么都没产生也算通过。前端 `ui/src/test/canary.test.tsx` 6 项：在密码框里时快照能找到它（证明快照有效），发送后、取消后、Esc 后、显示为明文再发送后，页面、所有输入框的值、localStorage、sessionStorage、写给设置和快捷键文件的内容、console 输出里都没有。文件名与原计划不同：前端用 `.tsx`（要渲染 App），不需要 `tests/fixtures/canary/*`（口令是测试内的常量，不是脱敏夹具）。**没有覆盖**：真实 SSH 登录的整条链路（T30–T33 你还没在真实服务器上验证）；`serux-agent` 和模型请求体（v0.1 没有）。变异检查：存储和导出的 2 项变异被抓；前端“存进 localStorage”“写进 console”2 项被抓，“发送后不清空输入框”“取消时不清空输入框”2 项存活：输入框在发送后会随弹窗一起卸载，页面里本来就没有，这两处清空是纵深防护，测试看不到差别。

- [ ] **T44 `serux-network::check`（AC-46、RL-13、RL-24）**
  - 验收：`network.enabled = disabled | limited | full`，默认 `limited`。v0.1 白名单只有用户配置的 SSH 目标，白名单外拒绝并记录。SSH 连接前调用 `check`。禁止其他模块直接建立到外网的连接（`tools/check-deps.py` 加一条规则：除 `serux-network` 和 `serux-transport` 外不得依赖网络 crate）。空跑 1 小时拒绝日志为 0。
  - Verify：`cargo test -p serux-network`、`python -I tools/check-deps.py`。1 小时空跑和抓包：`tools/soak/idle-network.ps1`，贴出拒绝日志计数和连接清单。
  - 依赖：T29、T31。文件：`crates/serux-network/src/lib.rs`、`crates/serux-transport/src/ssh/link.rs`（改）、`tools/check-deps.py`（改）、`tools/soak/idle-network.ps1`。规模：M。
  - 进度（2026-11-20，未打勾）：`check`（24 个测试）、`SshSettings` 必须带 `EgressGuard`、应用层与传输层两道检查、`check-deps.py` 的网络 crate 规则、`tools/soak/idle-network.ps1` 已做并在 1 分钟试跑过一次。**没做**：1 小时空跑和抓包，要你来跑；被拒绝的连接不写 `network.rejected` 审计（原因见 DESIGN §4.18.1，与 §4.18 原文有差别）；`network.enabled` 只能手改 `config.toml`，没有界面入口。

- [ ] **T45 安装包（AC-15、ADR-0002）**
  - 验收：Windows 出 NSIS 或 MSI 安装包，内置 WebView2 引导安装。Ubuntu 出 `.deb` 和 AppImage（在 WSL2 或 Ubuntu 机器上构建）。安装目录包含主程序、卸载程序和资源目录，不带额外动态库（除系统库）。记录各包大小与 T7 基线对比。未签名，发布说明标注（P-09）。
  - Verify：`npm run tauri build`，在干净的 Windows 11 虚拟机或沙盒里安装、启动、卸载。Ubuntu 安装在真实机器上做，登记到 T46。
  - 依赖：全部。文件：`src-tauri/tauri.conf.json`（bundle）、`docs/release-notes/v0.1.0.md`。规模：S。
  - 进度（2026-11-21，未打勾）：Windows 的 NSIS 安装包已构建：`Serux_0.1.0_x64-setup.exe` 3,684,565 字节（T7 基线 1,971,128），`serux.exe` 13,878,272 字节（基线 7,878,144），SHA-256 `8e209bcb…eaf`（完整值在发布说明）。`tauri.conf.json` 写明 WebView2 为 `downloadBootstrapper` 静默安装，当前用户安装，配置检查加了 3 条测试。安装包里只有 `serux.exe`，没有额外 DLL（`$PLUGINSDIR` 里是 NSIS 自身的安装插件，不会装到磁盘上）；`serux.exe` 只链接 Windows 自带的系统库。冒烟：空数据目录启动，窗口标题 Serux，一个 WebView2 子进程，只生成 `config.toml`。发布说明 `docs/release-notes/v0.1.0.md` 为草稿，frontmatter、链接、密钥扫描检查 0 错误，markdownlint 和 Vale 未安装所以没跑。**没做**：MSI（验收写“NSIS 或 MSI”，选了 NSIS）；`.deb` 和 AppImage（需要 Linux）；在干净的 Windows 虚拟机里安装、启动、卸载（本机不是干净环境，登记到检查单 H-15）；安装包未签名（P-09）。

- [ ] **T46 HIL 检查单**
  - 验收：生成实机检查单 `tests/hil/v0.1.0-checklist.md`，每项带步骤、预期、证据位置。包含：AC-14（vim、htop、`make menuconfig`、中文宽字符、中文输入法，串口和 SSH 各一遍）、AC-15（Windows 10、Windows 11、Ubuntu 22.04、Ubuntu 24.04 安装运行，Ubuntu 无串口权限提示）、AC-53 的 H 层（拔插 CH340、CP210x、FTDI）、AC-56 的 Ubuntu 侧吞吐、P-13 的 DTR 行为（三种芯片）。你按检查单执行，证据存 `<HIL_EVIDENCE_LOCATION>`。
  - 并入项（C6 评审，2026-11-19，你同意）：Linux 实机项。`cargo test -p serux-store --test os_credential_store -- --ignored` 在 Ubuntu 22.04 和 24.04 桌面上运行（Windows 已验证）；无 Secret Service 的环境（例如无桌面的 SSH 登录）确认 `save` 返回 `NotPersistent`，界面改为每次输入；SSH 在 Linux 上的断线检测和主机密钥校验各走一遍。
  - Verify：检查单本身评审。逐项执行由你完成，不由我声称通过。
  - 进度（2026-11-21，未打勾）：检查单已写成 `tests/hil/v0.1.0-checklist.md`，共 8 节：H-14 终端兼容、H-15 安装、H-53 串口拔插与 DTR（P-13）、H-56 Ubuntu 吞吐、H-30 到 H-33 真实 SSH、H-LX Linux 凭据、H-44 空跑不联网、H-UI 真实窗口里的界面项（T36、T40、T41、T42 等没人看过的项）。每项有步骤、预期、证据，结果栏留空。证据目录 `<HIL_EVIDENCE_LOCATION>` 仍未定值，检查单里留了一行让你填。检查单写作时对照代码改正了三处原先的假设：SSH 在 v0.1 不保存凭据（没有“保存密码”入口）；无序列号的 CH340 不自动重开，是设计行为；keepalive 是 15 秒乘 3 次。同时发现并修复一个缺陷：被网络设置拒绝的 SSH 连接，对话框显示原始键名 `ssh.failed.notPermitted`（T44 漏了界面文案）。Linux 安装包目前不存在，H-15 里 Ubuntu 的项只能记为未执行。
  - 依赖：T28、T33、T45。文件：`tests/hil/v0.1.0-checklist.md`。规模：S。

### 检查点 C8（T46 之后）

- [ ] spec §3.1 和 §3.2 全部条目已验证，或登记为 H 层人工项并附检查单。
- [ ] `GATE` 全绿。进入 `/agent-skills:review`。

## 体验修订（2026-11-21，三轮界面反馈）

不占任务编号，改动记在 DESIGN §3.1.10 到 §3.1.13、§4.4.1、§4.14.8 和 §4.13.1 的 `terminal.font_family`。已做：端口描述去掉厂商名和重复的 `(COMn)`，蓝牙串口从注册表识别（新增 `windows-registry`，经批准），端口被自己的连接占用时可一键断开并打开（修 `[object Object]`）；Windows 串口读超时 5 ms、写入重试、屏幕流见字节即送，降低键入延迟；终端字体列表与设置、行高 1.2、闪烁淡蓝光标、`#202020` 背景和 16 色调色板、复制粘贴键位与右键菜单、主题滚动条、时间列按批合并与开关、横幅居中；关闭所有标签后显示主页；窗口无全局滚动条，所有浮动对话框可拖动。**没在真实窗口里验证**，并入检查单 H-UI。

后续规划（未排期）：

- [ ] 状态栏重新设计：时间列开关、连接参数、收发字节计数、记录状态等放在哪里，和 §3.8 统计看板一起设计。现在状态栏只有会话数。
- [ ] 版本更新轮播（DESIGN §3.1.13）：v0.2 起实现，原型 `docs/mockups/whats-new-carousel.html`。“看过的版本号”存在哪里是磁盘格式变更，实现前先确认。每版内容随发布定。
- [ ] 图标与终端外观选型：从候选里选定一套图标风格和终端配色，再统一替换。

