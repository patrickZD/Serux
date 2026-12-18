---
id: ARC-ADR-008
title: ADR-0008 SSH 使用 russh，AI 命令走独立 exec channel
diataxis: explanation
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
adr_status: proposed
supersedes: null
superseded_by: null
---

# ADR-0008 SSH 使用 russh，AI 命令走独立 exec channel

## 状态

`proposed`，2026-11-09。"AI 用独立通道执行"来自维护者的 PRD 草稿，库的选择为本 ADR 的提议。

## 上下文与驱动因素

- AI 命令需要准确的退出码、分开的 stdout 和 stderr、超时控制。
- AI 执行时不能干扰 FAE 正在用的交互终端。
- 主机密钥校验、认证方式要在 Serux 内统一处理和呈现。
- 依赖许可证受 ADR-0003 约束。

## 决策

- SSH 客户端使用 `russh`（异步，许可证已按 ADR-0003 复核，版本和后端见下一节）。
- FAE 交互终端用 PTY channel。
- exec channel 是可选通道（2026-12-13 修订，原为默认）：每个动作开一个 exec channel，不分配 PTY，用于委托的外部 Agent 和多 Agent 并行，不占 FAE 的终端和写入权。人与单个 AI 的对话默认走终端通道（`channel: terminal`），与 FAE 共用 PTY 并受写入权约束（ADR-0011），串口和 SSH 一致。默认值的代码实现随后改，改之前现状仍是 exec 默认。

### 库版本与加密后端（2026-11-18，v0.1 引入时评审）

维护者于 2026-11-18 批准引入 `russh`。v0.1 只用客户端的 PTY channel（T29 到 T34），exec channel 随 AI 能力在 v0.2 之后实现，本 ADR 的 `proposed` 状态不变。

| 项 | 取值 |
|---|---|
| 版本 | `=0.65.2`，与仓库其他依赖一样精确固定，升级要先过 `cargo deny check licenses` |
| 加密后端 | `ring`，关闭 `russh` 的默认特性（默认是 `aws-lc-rs`） |
| 开启的特性 | `ring`、`rsa`（Ed25519、ECDSA 默认可用，RSA 公钥认证需要 `rsa`） |
| 不开的特性 | `aws-lc-rs`、`des`（3DES）、`dsa`（DSA）。后两个被 `russh` 标为不安全。`flate2` 压缩不开，需要时再议 |
| tokio 特性 | `serux-transport` 在已有的 `sync` 之外追加 `net`、`rt`、`io-util`、`time` |

决策依据（探针实测，Windows 11 与 Ubuntu 22.04，两种后端各一份）：

- **原稿"无 C 依赖"不准确。** `russh` 必须二选一 `aws-lc-rs` 或 `ring`，两者都带 C 和汇编代码，没有纯 Rust 后端。`ring` 的 C 部分量小。
- **`aws-lc-rs` 在含中文的路径下编译失败。** `aws-lc-sys` 调用 NASM 汇编时，路径是 `F:\灵境智源\...` 就报错，复制到纯英文路径才通过。FAE 机器的用户目录可能含中文，这会变成现场问题。它还要求构建机有 NASM 和 cmake。
- `ring` 在同样的环境里 34 秒构建完成，不需要额外工具。
- 许可证：两种后端在 `deny.toml`（ADR-0003）下都通过，无需放宽。`ring` 加 `rsa` 共新增 84 个 crate（`ring` 后端本身 81 个，`rsa` 特性加 `rsa`、`pkcs1`、`crypto-primes`）。

已知限制：

- 默认拒绝 SHA-1 系列密钥交换和 MAC、CBC 加密、DH group1。旧设备（老 Dropbear）若只支持这些，连接会失败，届时按设备配置逐项开启，不改全局默认。
- `russh-cryptovec` 含 36 处 `unsafe`（密钥内存管理），`russh` 本体有 1 处（服务端代码，不使用）。属第三方代码，Serux 自己的代码仍不写 `unsafe`（CLAUDE.md）。
- Windows 上支持 Pageant。Windows 自带的 OpenSSH agent 未验证。
- 库由单一维护者主持，2026-10 到 2026-11 发布了 5 个版本。更换库只影响 `serux-transport`，见"可逆性"。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| `russh` + exec channel | 加密后端带少量 C 代码（`ring`），无 OpenSSL。channel 粒度可控。异步 | 成熟度不如 OpenSSH。Windows 上 ssh-agent 支持待确认 | 提议采用 |
| `ssh2` crate（libssh2） | 成熟 | C 依赖，Linux 上依赖 OpenSSL。阻塞 API | 未采用 |
| 调用系统 `ssh` 程序 | 兼容用户已有配置 | 各平台可用性不一。需要解析提示。主机密钥交互不受控 | 未采用 |
| AI 在 FAE 的 PTY 里输入 | 与 FAE 共享工作目录和环境 | 无退出码。干扰 FAE。与串口同样需要哨兵 | 仅作为可选通道 |

## 后果

- exec channel 与 PTY 是不同的远端会话，工作目录和环境变量不共享，系统提示词需要说明。
- 不分配 PTY 时，关闭 channel 不一定能结束远端进程。超时结果注明"远端进程可能仍在运行"。
- `sudo` 通过 `-S` 从 stdin 读密码，由 Serux 代填（ADR-0010）。
- 风险：russh 与某些 SSH 服务端或密钥类型不兼容。缓解：测试矩阵覆盖 OpenSSH 和 Dropbear，实机验证。

## 可逆性

SSH 实现封装在 `serux-transport` 内，更换库不影响上层。

## 验证

进程内 russh 测试服务器、容器内 OpenSSH、Thor 实机。覆盖密码、公钥、keyboard-interactive、主机密钥变化、断线（AC-11、AC-05）。检查状态：待验证。

## 关联

DESIGN.md §2.3、§4.4、§4.7.1、RL-07。ADR-0003、ADR-0010、ADR-0011。
