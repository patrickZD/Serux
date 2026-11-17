---
id: ARC-ADR-009
title: ADR-0009 后端维护无头终端模型供 AI 读屏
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

# ADR-0009 后端维护无头终端模型供 AI 读屏

## 状态

`accepted`，2026-11-18。提议于 2026-11-09，2026-11-17 完成 T8 评测，维护者 2026-11-18 确认采用 `vt100`，`alacritty_terminal` 保留作对照。

## 上下文与驱动因素

- AI 需要理解全屏界面（UEFI 设置菜单、menuconfig）和被 `\r` 反复覆盖的进度行，只看去掉转义序列的字节流做不到。
- 控制台状态机需要知道是否进入备用屏幕、光标在哪一行。
- AI 和状态机不能依赖前端在线（RL-06）。

## 决策

后端用一个无头终端仿真库接收与 xterm.js 相同的字节，维护屏幕网格。AI 的 `read_terminal(view=screen)` 和状态机都从这里读取。

**选定 `vt100`（MIT）**，固定版本 `=0.18.1`。`alacritty_terminal`（Apache-2.0）只作为 `serux-term` 的 dev-dependency 保留，让对比测试能重新运行，不进入发布产物。两个库都在 T8 里用同一批录制夹具评测（AC-57）。

库放在 `serux-term` 的 trait 之后（D5），上层不直接依赖 `vt100`，以后换库只改这一个 crate。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 后端无头终端模型 | 不依赖前端。状态机和 AI 用同一数据 | 字节被解析两次。与 xterm.js 在边缘情况下可能不一致 | 提议采用 |
| 只用去除转义的字节流 | 实现简单 | 无法理解全屏界面和覆盖行 | 只作为行日志使用 |
| 从 xterm.js 序列化屏幕 | 与 FAE 所见完全一致 | AI 依赖前端在线。每次读取都要 IPC 往返 | 未采用 |
| `vt100`（本决策） | 4 份夹具与 `alacritty_terminal` 结果完全一致。依赖 6 个 crate。接口直接：`cursor_position`、`set_size`、`alternate_screen`、`scrollback_len`。MIT | 单人维护的小库 | 采用 |
| `alacritty_terminal` | 结果与 `vt100` 一致。成熟，随 Alacritty 发布 | 依赖 49 个 crate。偏向做完整终端程序，接口面更大，纯读屏用不上 | 未采用，保留为 dev-dependency |

## 后果

- 每个连接多一份 CPU 和内存开销，在 §4.15 的预算中测量。
- 两边渲染不一致只影响 AI 的视图，FAE 看到的以 xterm.js 为准。

## 可逆性

封装在 `serux-term` 内，可更换仿真库。

## 验证

评测日期 2026-11-17，`cargo test -p serux-term --test emulator_eval -- --nocapture`。

夹具由 `tools/record-transcripts.py` 在 WSL2（Ubuntu 22.04）里通过伪终端录制，窗口 80×24，`TERM=xterm-256color`，放在 `tests/fixtures/transcripts/`。录制前清空了环境，只保留 `TERM`、`LANG`、`HOME`（临时目录）。写入前把本机用户名和主机名换成等长占位符，并扫描 IP、MAC、宿主路径和凭据字样，命中即拒绝保存。夹具里只有 htop 的系统进程名和内存数字。

| 夹具 | 字节 | `vt100` 与 `alacritty_terminal` |
|---|---|---|
| `vim_open_exit.bin`（打开文件、输入、`:q!`） | 2342 | 备用屏幕进入和退出检测一致，屏幕上有输入的文字 |
| `htop_one_screen.bin`（一屏后退出） | 4147 | 页眉 `Tasks:` 和页脚 `Quit` 的整屏文本逐字相同 |
| `progress_bar_cr.bin`（`\r` 覆盖的进度条） | 176 | 只留最终的 100%，一致 |
| `cjk_wide.bin`（中文宽字符） | 72 | 宽字符单元格都是 18 个，文本一致 |

另外确认 `vt100` 满足 T17、T18 要用的能力：光标位置、`set_size` 调整大小、滚回缓冲行数。

**这次评测证明的和没证明的**

- 证明：在这四份样本上两个库没有差别，所以选择依据是依赖体积和接口，不是正确性。
- 没证明：夹具来自本机 Linux 的 vim 和 htop，不是 Thor、U-Boot 或 UEFI Shell 的真实输出。UEFI 设置菜单、menuconfig 这类界面没有覆盖。F-TERM-01 要求兼容的全屏程序里，只验证了 vim 和 htop。
- 后续：拿到 Thor 的真实启动日志后，脱敏放进 `tests/fixtures/transcripts/`，在 `emulator_eval.rs` 里加用例。出现差异时回到本 ADR 复审。
- 一处夹具细节：htop 退出前自己会清掉底行（`ESC[24d ESC[J`），所以整屏比较取的是清理之前的字节。

## 关联

DESIGN.md §2.4 F-TERM-04、§4.5、§4.6.3。ADR-0001、ADR-0003。
