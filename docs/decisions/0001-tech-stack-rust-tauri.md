---
id: ARC-ADR-001
title: ADR-0001 技术栈采用 Rust + Tauri 2 + TypeScript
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

# ADR-0001 技术栈采用 Rust + Tauri 2 + TypeScript

## 状态

`accepted`，2026-11-09，维护者在需求确认中选定。复审触发：终端性能验证在任一目标平台不达标。

## 上下文与驱动因素

- 开发量集中在终端仿真（vim、htop、中文宽字符、输入法、选区、回滚）和 AI 对话界面（Markdown、代码块、流式输出、卡片）。
- 核心要解析大量不可信字节流（设备输出、模型输出），内存安全有直接价值。
- 运行环境为 Windows 10/11 和 Ubuntu 22.04/24.04（ADR-0002）。
- 依赖许可证要允许闭源分发（ADR-0003）。
- 维护者最初倾向 C++。

## 决策

核心逻辑（连接、控制台、权限、Agent、存储）用 Rust 实现，桌面外壳用 Tauri 2，界面用 TypeScript，终端显示用 xterm.js。串口使用 `serialport` crate。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| Rust + Tauri 2 + TypeScript | 终端直接用 xterm.js。核心内存安全。安装包比 Electron 小。Windows 使用系统 WebView2 | 两种语言。团队需学习 Rust。Ubuntu 上 WebKitGTK 承载 xterm.js 的性能待验证 | 采用 |
| C++20 + Qt 6 | 符合最初倾向。QSerialPort 成熟。原生性能 | 没有许可证合适的跨平台终端控件，需基于 libvterm 自绘渲染、选区和输入法。对话区富文本能力有限。Qt 的 LGPL 合规要求动态链接 | 未采用，UI 工作量和风险最大 |
| Electron + TypeScript | 单一语言。xterm.js、ssh2、serialport、官方 LLM SDK 齐全 | 安装包和内存占用大。serialport 原生模块需随 Electron 版本重编译。核心逻辑缺少内存安全保障 | 未采用 |

## 后果

- 正面：终端仿真复用 xterm.js。核心 crate 可脱离 UI 用 `cargo test` 测试。
- 负面：cargo 和 npm 两套工具链，IPC 边界两侧的类型需要同步。
- 风险：WebKitGTK 上 xterm.js 吞吐不足。触发信号：DESIGN.md §4.15 初值在 Ubuntu 上不达标。缓解：切换 xterm.js 渲染器，加大批量推送间隔。
- 风险：部分 Windows 10 机器缺少 WebView2 运行时。缓解：安装包内置 WebView2 引导安装。

## 可逆性

只有 `serux-app` 依赖 Tauri。更换桌面外壳只影响 `serux-app` 和 `ui/`，核心 crate 不变。

## 验证

### 构建基线（T7，2026-11-17，Windows 11）

基线用于每个版本对比，不设硬性上限。

| 项目 | 结果 | 说明 |
|---|---|---|
| `serux.exe`（release） | 7,878,144 字节 | `lto`、`strip`、`codegen-units = 1` |
| NSIS 安装包 `Serux_0.1.0_x64-setup.exe` | 1,971,128 字节 | 当前用户安装 |
| 窗口句柄出现 | 402、158、137、122、139 毫秒（5 次） | 只代表窗口创建，不含 WebView 内容渲染。首屏时间待前端加渲染完成埋点后补测 |
| 前端 JS | 611.94 kB（gzip 171.20 kB） | Vite 提示单个 chunk 超过 500 kB |
| 构建耗时 | 3 分 10 秒（首次，含依赖编译） | |

Ubuntu 22.04（WSL2，2026-11-18）：`cargo build --release --workspace --exclude serux-app` 成功，用时 14 秒（含依赖编译，产物放在 WSL 自己的目录，不在 `F:` 盘上）。`cargo test --workspace --exclude serux-app` 192 个测试全部通过。Rust 1.100.0，用 `rustup` 最小配置安装。

Ubuntu 上没有验证的部分：`serux-app`（Tauri 窗口）没有构建。它依赖 WebKitGTK，WSL2 里没有装，需要另行准备图形环境。`serux-app` 的 20 个测试因此没有在 Linux 上跑。

### 终端吞吐（T9，AC-56 的 Windows 部分，2026-11-17）

方法：Rust 的 `bench_stream` 命令以 2 MB/s（`<UI_THROUGHPUT_TARGET>`）经 `tauri::ipc::Channel` 推送 79 列的可打印文本，持续 60 秒，前端写入 xterm.js（scrollback 1000）。每个 `<UI_FLUSH_MS>` 取值各跑一轮。入口是 `npm run tauri dev` 加 `#bench`，仅开发构建可用。

| 指标 | `<UI_FLUSH_MS>` = 16 | `<UI_FLUSH_MS>` = 50 |
|---|---|---|
| 实际送达 | 120,000,000 / 120,000,000 字节 | 120,000,000 / 120,000,000 字节 |
| 帧率 | 59.64 fps（3582 帧） | 59.76 fps（3587 帧） |
| 帧间隔 p95 / 最大 | 16.8 / 25.2 毫秒 | 16.8 / 25.3 毫秒 |
| 超过 50 毫秒的帧 | 0 | 0 |
| 写入排队延迟 p50 / p95 / 最大 | 4.6 / 5.8 / 7.3 毫秒 | 4.7 / 5.6 / 6.0 毫秒 |
| JS 堆（起始 / 结束） | 12.5 / 25.9 MB | 25.9 / 27.6 MB |

结论：2 MB/s 下 16 和 50 毫秒都没有丢字节，没有卡顿帧，两者差别在测量噪声内。`<UI_THROUGHPUT_TARGET>` 的初值 2 MB/s 达标，`<UI_FLUSH_MS>` 初值保持 16，待 C2 评审确认。

测量的边界：

- "按键到回显延迟"没有真实按键。这里每 250 毫秒向 xterm 写入一个空序列，量它的完成回调，代表回显排在数据流后面的等待时间，不含键盘和 IPC 往返。
- JS 堆来自 `performance.memory`。第二轮的起始值是第一轮结束后的残留，所以不是空闲基线。空闲基线只有第一轮的 12.5 MB。WebView2 进程的总内存没有测。
- Rust 端是 debug 构建，前端是 Vite 开发模式。release 构建只会更快，结果偏保守。
- Ubuntu 22.04 上的吞吐待办。它要在有图形界面的 Ubuntu 上运行 `serux-app`，WSL2 现在没有。

## 关联

DESIGN.md §4.2、§4.14、§4.15。ADR-0002、ADR-0003、ADR-0013。
