---
id: GEN-PLAN-V010
title: Serux v0.1.0 手动终端 plan
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.1.0/spec.md
product_version: v0.1.0
---

# Serux v0.1.0 手动终端 plan

> 评审稿。范围以 `spec.md` 为准，任务清单、验收和 verify 命令见 `todo.md`。命令、目录结构、代码风格、测试策略沿用 `CLAUDE.md` 和 `DESIGN.md §8`，本文不重复。验收条件 (Acceptance Criteria) 简写为 AC，实机夹具 (hardware-in-the-loop) 简写为 HIL，架构决策记录 (Architecture Decision Record) 简写为 ADR。

## 1. 概述

v0.1.0 拆为 46 个任务（T1 到 T46），分 9 个阶段，每个阶段结束设一个检查点。任务按纵切排序：每个阶段结束时 FAE 多一项能完整使用的能力。阶段 3 的前半是存储层，因为后面每个切片都要写会话记录，所以先做，磁盘格式在检查点 3 冻结。

| 阶段 | 任务 | 阶段结束时能做什么 |
|---|---|---|
| 0 文档闸门 | T1 | 本 plan 引入的设计变更已写入 DESIGN.md、CLAUDE.md 和 ADR |
| 1 基础 | T2 到 T6 | 工程能构建、测试，能过许可证和依赖方向检查。界面有主题和中英文骨架 |
| 2 技术验证 | T7 到 T9 | 终端仿真库已选定，xterm.js 吞吐和安装包体积有实测数字 |
| 3 存储与字节通路 | T10 到 T20 | 演示连接的字节显示在终端里，会话目录无损记录 |
| 4 设备与标签 | T21 到 T22 | 能建设备、填型号、打客户标签 |
| 5 串口 | T23 到 T28 | 能打开真实串口，收发、HEX、GBK、热插拔重开、搜索、粘贴 |
| 6 SSH | T29 到 T34 | 能连 SSH，校验主机密钥，断线后手动重连，凭据不外泄 |
| 7 外壳 | T35 到 T42 | 连接列表、欢迎页、标题栏、工具条、设置、快捷键、命令面板、导出 |
| 8 收尾 | T43 到 T46 | 金丝雀、空跑无外发、安装包、实机检查单就绪 |

## 2. 前提

已在开发机核对（2026-11-17）：

| 项 | 状态 |
|---|---|
| 系统 | Windows 11 家庭版 64 位 |
| Rust、Node | rustc 1.96.0（MSVC 工具链）、Node 22.17.0、npm 10.9.2 |
| 构建工具 | Visual Studio 2022 Professional、Windows SDK 10.0.22621.0、WebView2 157.0.4341.46 |
| Linux | WSL2 Ubuntu-22.04，可跑非图形测试 |
| 未安装 | `cargo-deny`、com0com、Windows 上的 `socat`、`gitlab-runner` |
| 串口硬件 | 只有两个蓝牙虚拟串口（COM3、COM16），没有 USB 转串口 |

假设：

- A1：`tauri build` 未验证过，T7 首次实测。
- A2：GitLab runner 的系统和权限未定（P-08）。CI job 按 Linux 和 Windows 两类写，runner 确定后调整。
- A3：Ubuntu 的图形和性能验收（AC-15、AC-56）需要真实 Ubuntu 机器。WSL2 只覆盖命令行测试，见 D7。

## 3. 设计闸门（T1）

实现前要先改设计，确保 plan 对应 DESIGN.md 的现状。T1 作为 T2 之前的闸门：

| 项 | 改哪里 | 为什么 |
|---|---|---|
| `serux-network` 入 crate 列表 | DESIGN.md §4.2 表格、CLAUDE.md 目录结构 | RL-24 和 AC-46 要求所有联网走 `serux-network::check`。SSH 已经是联网，v0.1 必须有这个 crate |
| 窗口最小尺寸和 toolstrip 折点 | ADR-0028（960×640 最小）与 ADR-0035（760 折 toolstrip）相互矛盾，折点看不到 | 调整其中一处，让 AC-41 可验证。建议 ADR-0028 最小宽度降为 720 |
| 欢迎页去掉"打开本机终端"卡片 | ADR-0035、原型 | v0.1 不含本机终端 |
| `<RETENTION_DAYS>` 默认值 | PRD.md §12.2 已写"30 天滚动，可改 7/30/90/永久"，DESIGN.md §9 的 P-02 还列为待定 | 关 Q7：把 P-02 从"待确认"改为"已决"，默认 30，可改 |
| 文本日志格式 | DESIGN.md §2.9 F-AUD-03 或新增 F-AUD-05 | 关 Q5：时间戳用 RFC 3339 本地时区，`<`/`>` 作为方向前缀，不可显示字节写 `\xNN`，默认文件名 `{device}_{connection}_{YYYYMMDD-HHMMSS}.log` |
| DESIGN.md 缺失的章节正文 | 新增欢迎页与工具条、快捷键与命令注册表、联网能力三节 | ADR-0035、ADR-0032、ADR-0029 已落盘，DESIGN.md 正文缺失，T36、T39、T44 依赖它。章节号只追加，§3.2 已是审批卡片，不能占用 |

T1 完成后 plan 的其余任务才能启动。

## 4. 阶段与任务摘要

每个任务的完整验收和 verify 命令见 `todo.md`。

### 阶段 1 基础（T2 到 T6）

- T2 Cargo workspace 骨架和 crate 空壳。§4.2 的 9 个 crate 加上 `serux-network`，依赖方向由 CI 脚本检查。
- T3 Tauri 2 应用外壳、首个窗口、CSP。
- T4 `ui/` 前端骨架：React + TypeScript strict + Vite，xterm.js 装好但不接数据。
- T5 i18n 骨架：`react-i18next`，`en.json` 与 `zh.json`，CI 做硬编码扫描和 key 对齐（AC-24、RL-19）。
- T6 主题变量：`--srx-bg-*`、`--srx-fg-*`、`--srx-accent-*`、`--srx-risk-*`、`--srx-tag-*`，CSS 对比度测试。

### 阶段 2 技术验证（T7 到 T9）

- T7 首次 `tauri dev` 和 `tauri build`。记录 Windows 和 WSL2 Ubuntu 上的产物大小和启动时间，作为基线写入 ADR-0001。
- T8 终端仿真库评测，选定 `alacritty_terminal` 或 `vt100`（AC-57），结果和理由写入 ADR-0009，`cargo deny` 复核其许可证。
- T9 xterm.js 吞吐基准：Windows 11 实测 `<UI_THROUGHPUT_TARGET>`，记录帧率、按键延迟、空闲内存（AC-56），初值写入 ADR-0001 的"验证"节。Ubuntu 实测放阶段 8 的 HIL 检查单。

### 阶段 3 存储与字节通路（T10 到 T20）

磁盘格式在检查点 3 冻结。此后改动要升 `schema_version`。

- T10 `serux-types`：`ConnectionId`、`SessionId`、`SessionMeta`、`LogFrame`、`AuditEvent`、`Tag`。
- T11 会话目录建 / 读 / 清理，`<SERUX_HOME>` 和 `SERUX_HOME` 环境变量。
- T12 `conn-<id>.jsonl` 帧编码和回放，字节无损（AC-49、RL-16）。
- T13 `events.jsonl` 追加写与哈希链（ADR-0012），公用字段。
- T14 `meta.json` 写入，带 `schema_version`、`serux_version`、连接快照和标签快照。
- T15 `WriteBytes::Secret` 与凭据脱敏帧，凭据不写入 UI 状态（AC-50、RL-03）。
- T16 `ByteLink` trait、内存实现 `MemLink`、有界 channel 与 `log.gap` 事件（AC-51）。
- T17 `serux-term` 行日志，ANSI 剥离，`\r` 覆盖处理，字节偏移。
- T18 `serux-term` 无头终端模型（F-TERM-04、ADR-0009），resize 同步。
- T19 前端终端面板：xterm.js 不进 React state，`<UI_FLUSH_MS>` 批量推送（§4.14、§4.15）。
- T20 异常退出恢复：没有 `action.finished` 的会话标记为 `interrupted`（AC-52）。

### 阶段 4 设备与标签（T21 到 T22）

- T21 设备档案：`id`、`name`（必填）、`modelNo`、`softwareVersion`、`tags`，写入 `<SERUX_HOME>/devices.json`，新建设备 UI（F-DEV-01、AC-60）。
- T22 标签库和胶囊选择器（F-DEV-06、ADR-0041、AC-54）。

### 阶段 5 串口（T23 到 T28）

- T23 `serialport` crate 接入，`SerialLink` 实现 `ByteLink`。阻塞读线程桥接 tokio。
- T24 串口枚举、VID/PID/序列号/接口号（F-SER-01、F-DEV-04）。
- T25 波特率、数据位、校验、停止位、流控、DTR/RTS（F-SER-02、F-SER-03）。
- T26 发送设置、换行、本地回显、字符和行间延时、Break 信号（F-SER-06、F-SER-08）。
- T27 HEX 视图、GBK 等编码切换（F-SER-04）、搜索、粘贴确认（F-TERM-03）、时间戳和日志录制（F-SER-05）。
- T28 热插拔：`<HOTPLUG_POLL_MS>` 枚举，按 USB 标识重开（AC-53）。Linux 权限失败提示 `dialout`（F-SER-09、AC-15）。

### 阶段 6 SSH（T29 到 T34）

- T29 `russh` 接入，`SshLink` 实现 `ByteLink`，PTY channel 和 window-change（F-SSH-03）。
- T30 认证方式：密码、公钥、keyboard-interactive（F-SSH-01）。
- T31 主机密钥 `known_hosts`，首次确认指纹，变化时阻止连接（F-SSH-02、AC-11）。
- T32 `keyring` crate、`WriteBytes::Secret`、认证失败如实报错不重试（F-CRED-01、F-CRED-03）。
- T33 keepalive 和断线：转 `disconnected`、显示提示和重连按钮、手动重连重新校验（F-SSH-05、AC-59）。
- T34 不启用 agent forwarding 和端口转发，ProxyJump 保留配置不投入测试（F-SSH-06）。

### 阶段 7 外壳（T35 到 T42）

- T35 连接左栏（设备列表加各连接状态、胶囊标签）、中栏标签页、底部状态栏（§3.1）。
- T36 欢迎页（去掉本机终端卡片），响应式工具条（ADR-0035、AC-40、AC-41）。
- T37 自绘标题栏，按钮顺序，关闭按钮距右边 0 px（ADR-0028、ADR-0036、AC-42）。
- T38 设置面板：语言与外观、日志与存储、终端设置、快捷键（ADR-0028 §3）。
- T39 `keymap.toml` 的加载、冲突检测、损坏时回落默认（RL-27、AC-34、AC-35），注册 spec §2.3 列出的 6 个命令。
- T40 命令面板 `Ctrl+K`，范围：设备、连接、最近会话、应用命令（ADR-0027、AC-58）。
- T41 会话目录另存 / 导出文本日志（F-AUD-03 的 v0.1 子集、AC-55），格式见 T1 的 Q5 决议。
- T42 保留天数清理，默认 30 天，可改 7/30/90/永久（F-AUD-04、PRD §12.2）。

### 阶段 8 收尾（T43 到 T46）

- T43 金丝雀夹具：预置凭据跑完所有流程，模型请求体（v0.1 为空）、会话目录、导出文件、前端状态快照命中数为 0（AC-50 完整跑通）。
- T44 `serux-network::check` 的 `limited` 模式：仅允许 SSH 目标，空跑 1 小时拒绝日志为 0（AC-46、RL-13、RL-24）。
- T45 安装包：Windows NSIS 或 MSI，Ubuntu `.deb` 或 AppImage，内置 WebView2 引导安装（ADR-0001、ADR-0002、AC-15）。
- T46 HIL 检查单：AC-14（vim、htop、menuconfig、中文宽字符和输入法）、AC-53 的 H 层、AC-56 的 Ubuntu 侧。按 DESIGN.md §8 的检查单格式，证据存 `<HIL_EVIDENCE_LOCATION>`。

## 5. 依赖图

```text
T1 设计闸门
 └─ T2 workspace ── T3 Tauri 外壳 ── T4 ui 骨架 ── T5 i18n ── T6 主题
      │                                  │
      │                                  └─ T9 吞吐基准（需要 T3、T4）
      ├─ T7 构建基线（需要 T3）
      ├─ T8 终端库评测（只需要 T2）
      │
      └─ T10 types ─┬─ T11 会话目录 ─┬─ T12 jsonl 帧 ── T15 凭据帧
                    │                ├─ T13 events 哈希链
                    │                └─ T14 meta.json
                    └─ T16 ByteLink/MemLink ─┬─ T17 行日志 ── T18 无头终端（需要 T8）
                                             └─ T19 前端终端面板（需要 T4、T9）
      T20 崩溃恢复（需要 T11、T13）

T21 设备档案（需要 T10、T11）── T22 标签库（需要 T6、T21）

T23 SerialLink（需要 T16）─ T24 枚举 ─ T25 参数 ─ T26 发送设置 ─ T27 视图/搜索/录制 ─ T28 热插拔
T29 SshLink（需要 T16）─ T30 认证 ─ T31 主机密钥 ─ T32 凭据 ─ T33 断线 ─ T34 转发限制

T35 连接栏（需要 T19、T21、T22）
T36 欢迎页 ─ T37 标题栏（需要 T6、T35）
T38 设置面板 ─ T39 keymap ─ T40 命令面板（需要 T35、T39）
T41 文本日志导出（需要 T12、T27）  T42 保留清理（需要 T11）

T43 金丝雀（需要 T15、T32、T41）  T44 network::check（需要 T29、T31）
T45 安装包（需要全部）  T46 HIL 检查单（需要 T28、T33）
```

## 6. 并行机会

依赖关系允许下面几组并行，实际是否并行由你决定：

| 并行组 | 条件 |
|---|---|
| T8 与 T3 到 T6 | T8 只依赖 T2，是纯 Rust 评测 |
| 阶段 5（串口）与阶段 6（SSH） | 都只依赖 T16 的 `ByteLink` 契约，T16 的接口定义定下后可分开做 |
| T36、T37、T38 | 彼此无数据依赖，只共享 T6 的主题变量 |

必须顺序：T10、T11、T12 到 T14 是磁盘格式，必须先于一切会写会话记录的任务。T16 的 `ByteLink` 契约先于串口和 SSH。

## 7. 检查点

| 检查点 | 位置 | 通过标准 |
|---|---|---|
| C0 | T1 之后 | DESIGN.md、CLAUDE.md、ADR 的变更已提交，评审通过 |
| C1 | T6 之后 | `cargo test --workspace`、`cargo clippy -- -D warnings`、`cargo fmt --check`、`npm run lint`、`npm run typecheck`、`npm test` 全绿。依赖方向检查、i18n 扫描通过。`tauri dev` 能打开窗口 |
| C2 | T9 之后 | 终端库已选定，吞吐和包体积有实测数字，已写入 ADR。吞吐不达标时回到本检查点评审，不继续 |
| C3 | T20 之后 | **磁盘格式冻结**。会话目录写入、读回、哈希链、崩溃恢复通过。AC-49、AC-50（会话部分）、AC-51、AC-52 通过。演示连接的字节能显示到终端 |
| C4 | T22 之后 | 设备和标签可用，AC-54、AC-60 通过 |
| C5 | T28 之后 | 真实串口（需要接线）或 `socat` 虚拟串口能完整收发、热插拔重开，AC-53 的 M 层通过 |
| C6 | T34 之后 | 测试 SSH 服务器上，AC-11、AC-59 通过，认证失败不重试 |
| C7 | T42 之后 | 完整手动流程：建设备、打标签、连串口和 SSH、搜索、导出、重启恢复。AC-34、AC-35、AC-40 到 AC-42、AC-55、AC-58 通过 |
| C8 | T46 之后 | spec 3.1 和 3.2 的全部条目已验证或登记为 H 层人工项，进入 `/agent-skills:review` |

## 8. 设计决定

| 编号 | 决定 | 理由 |
|---|---|---|
| D1 | `serux-network` 在 v0.1 建立，SSH 也走 `check` | RL-24、AC-46。后面加模型端点时只加白名单条目 |
| D2 | 前端不引入状态管理库和组件库 | ADR-0013 已写"需要时单独申请"。v0.1 用 React 自带状态，终端字节不进 state |
| D3 | 会话记录用每连接一个写任务加有界 channel，溢出写 `log.gap` | §4.15。读循环永不等待磁盘 |
| D4 | 设备档案和标签库用带 `schema_version` 的 JSON 文件，不引入数据库 | ADR-0012 的取向一致，v0.1 数据量小。不新增依赖 |
| D5 | `serux-term` 把仿真库封装在自己的 trait 之后 | ADR-0009 的"可逆性"，T8 选型结果不外泄到其他 crate |
| D6 | 串口测试用内存 `MemLink` 加 fake console 为主，`socat` 虚拟串口只在 WSL2 或 Linux runner 上跑，真实串口留给 HIL | DESIGN.md §8。Windows 开发机没有 com0com 和 USB 转串口 |
| D7 | Ubuntu 验证分两层：WSL2 跑命令行测试，图形和性能用真实 Ubuntu 机器 | WSL2 没有 WebKitGTK 的实际渲染性能意义。AC-15 和 AC-56 的 Ubuntu 侧是 H 层 |

## 9. 依赖审批清单

项目规则要求新增依赖先问你。下面是 plan 预计在哪个任务引入，以及要不要引入。每个依赖在引入任务开始前单独确认，确认前该任务不动 `Cargo.toml` 或 `package.json`。

| 依赖 | 语言 | 任务 | 用途 |
|---|---|---|---|
| `tauri`、`tauri-build` | Rust | T3 | 桌面外壳（ADR-0001） |
| `tokio`、`serde`、`serde_json`、`thiserror` | Rust | T2 或 T10 | 异步运行时、序列化、错误枚举 |
| `zeroize` | Rust | T15 | 凭据内存清零（RL-03） |
| `sha2` | Rust | T13 | 哈希链（ADR-0012） |
| `alacritty_terminal` 或 `vt100` | Rust | T8 评测 | 无头终端模型，T8 选定其一 |
| `encoding_rs` | Rust | T27 | GBK 等编码有损解码 |
| `serialport` | Rust | T23 | 串口（ADR-0001） |
| `russh`、`russh-keys` | Rust | T29 | SSH（ADR-0008） |
| `keyring` | Rust | T32 | 系统凭据存储 |
| `toml` | Rust | T39 | 读 `keymap.toml` |
| `proptest` | Rust 开发 | T12 | 帧编解码属性测试，仅 dev-dependency |
| `cargo-deny` | 工具 | T2 | 许可证检查（AC-17），开发机安装 |
| `react`、`react-dom`、`vite`、`typescript` | npm | T4 | 前端骨架 |
| `@xterm/xterm`、`@xterm/addon-fit`、`@xterm/addon-search` | npm | T4 | 终端显示（ADR-0001） |
| `react-i18next`、`i18next` | npm | T5 | 国际化（ADR-0019） |
| `vitest`、`@testing-library/react`、`eslint` | npm 开发 | T4 | 前端测试和 lint |
| 许可证检查工具 `<NPM_LICENSE_TOOL>` | npm 开发 | T2 | 前端 AC-17，待选 |

不引入：`reqwest`（v0.1 没有 HTTP）、`portable-pty`（本机终端不在 v0.1）、任何组件库和状态库。

## 10. 风险与缓解

| 风险 | 影响 | 缓解 |
|---|---|---|
| xterm.js 吞吐在 WebKitGTK 上不达标 | 高 | T9 排在 C2，Windows 先测。不达标时调大 `<UI_FLUSH_MS>` 或换渲染器，ADR-0001 已写触发条件。Ubuntu 实测放 T46 |
| `alacritty_terminal` 与 xterm.js 渲染差异 | 中 | T8 用录制 vim、htop 对比。差异只影响 AI 视图，FAE 看的是 xterm.js（ADR-0009） |
| 串口 DTR 在打开时复位目标（P-13） | 中 | 默认打开时 DTR 不拉高，界面显式配置。H 层在 T46 实测 CH340、CP210x、FTDI |
| `russh` 与旧版 OpenSSH 或设备端 SSH 实现不兼容 | 中 | T29 先用本机 OpenSSH 测试服务器，T46 在真实设备上测。旧算法兼容列为已知限制并写入文档 |
| 磁盘格式发布后要改 | 高 | C3 冻结，`schema_version` 从 1 起。之前格式可以改，之后只能升版本 |
| 会话文件体积失控（串口 1.5 Mbaud 持续输出） | 中 | 保留天数清理（T42）、占用显示。AC-51 保证写不动时丢帧可见而不是阻塞 |
| Windows 10 缺 WebView2 | 低 | T45 内置引导安装 |
| 杀毒或 SmartScreen 拦截未签名的 exe | 中 | P-09 签名证书未定，v0.1 内部使用，T45 在发布说明里标注 |
| 开发机没有 USB 转串口 | 中 | C5 的 M 层用 `MemLink` 和 `socat`，H 层需要硬件时再告诉你 |
| 文档变更与实现脱节 | 中 | T1 闸门，每个任务的 verify 里含"DESIGN.md 对应条目一致" |

## 11. 待你确认

| 编号 | 事项 | 默认处理 |
|---|---|---|
| P1 | T1 里 ADR-0028 最小窗口宽度 960 与 AC-41 的 760 折点矛盾，改哪一边 | 建议 ADR-0028 最小宽度降为 720，保持 AC-41 |
| P2 | 日志文本格式（Q5）按 T1 的建议定 | 采纳 |
| P3 | 保留天数默认 30 天（Q7），按 PRD 已写内容 | 采纳 |
| P4 | 上表依赖审批：是否整批同意，还是逐个任务前确认 | 逐个任务前确认，避免一次放开 |
| P5 | 要不要安装 `cargo-deny`（T2 需要）和 com0com | `cargo-deny` 需要，com0com 暂不装 |
| P6 | 阶段 5 与阶段 6 是否并行（涉及你的工作安排） | 顺序做，先串口后 SSH，因为 Thor 排查先用串口 |

