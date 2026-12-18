---
id: ARC-ADR-051
title: ADR-0051 串口 login 的密码来源与保存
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

# ADR-0051 串口 login 的密码来源与保存

## 状态

`proposed`，2026-11-26。依据 v0.3 spec Q3（维护者 2026-11-25 批准做法：沿用 ADR-0050）。

## 上下文

v0.3 的 `login` 工具在串口 `login_prompt` 状态下代填用户名和密码（DESIGN §4.9.2、§4.7，流程 E）。设备重启后 AI 要能自己登录，模型不能看到密码（RL-03）。

ADR-0050 只覆盖 SSH 的密码认证。串口 shell 的登录密码没有保存位置，`credential_ref` 参数无处可取。

## 决策

| 编号 | 决定 |
|---|---|
| L1 | 第一次 `login` 时，`serux-console` 向前端发起安全输入框请求，FAE 输入用户名和密码。密码经 WebView 一次，约束同 §4.14.2。模型只看到 `login` 的结果（`status`、`state_after`） |
| L2 | 登录成功后（状态到 `shell_idle`）才问是否保存，询问不阻塞终端。失败、`credential_prompt` 状态下 AI 没有可用动作时不问。凭据库不能持久保存（`NotPersistent`）时不问 |
| L3 | 选“保存”写系统凭据库，引用 `cred://<device_id>/login-<16 位十六进制>`，后缀是 `"login" 0 user` 的 SHA-256 前 8 字节，`user` 原样（区分大小写）。设备档案 `devices.json` 加可选字段 `login_passwords`，元素 `{user}`，只记索引不记密码。为空数组时不写出，旧版本读到时忽略 |
| L4 | 之后同一台设备、同一用户名的 `login` 直接读已保存密码，不再问。已保存的密码被拒绝时结果为 `failed`、`auth_failed`，不重试，不改为询问（F-CRED-03）。FAE 在设备窗口删除 |
| L5 | 密码以 `WriteBytes::Secret` 写入，会话记录只记 `secret_redacted`（AC-50）。审计写 `credential.filled`（`purpose = serial_login`、`credential_ref`），不记内容和长度 |
| L6 | 删除设备时先删它的 `login_passwords` 指向的密码，凭据库删不掉就不删设备（同 ADR-0050 S7） |

## 对红线的影响

不改任何红线。RL-03：密码只在凭据库和后端内存，不进 `devices.json`、会话记录、审计、模型请求、前端状态。RL-15：已保存的密码只在后端读取。RL-04：`login` 是否被允许由 `serux-policy` 按动作（R1）和控制台状态判定，不看模型给的理由。

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| 复用 ADR-0050 的 `ssh_passwords` 索引 | 未采用。串口没有 `host:port`，用户名之外没有可用的键，混进同一个索引会让设备窗口的列表含义不清 |
| 每次 `login` 都弹安全输入框，不保存 | 未采用。设备反复重启是主要场景，每次手输会让 AI 的重启排查频繁停下 |
| 把密码交给模型，由模型作为 `send_keys` 的文本发送 | 否决。违反 RL-03 |
| 把用户名也放进凭据库 | 未采用。用户名不是凭据，且需要用于引用名和设备窗口列表 |

## 后果

**变好的：** 设备重启后 AI 能等到登录提示并登录，模型看不到密码。

**变差的：** 凭据库多了 Serux 存的串口登录密码，凭据库被解锁的人能读到，与 F-CRED-01 一致。索引有而凭据库没有时按“未保存”处理，下次 `login` 重新询问。

**改动面：** `docs/DESIGN.md` §4.13.3、§4.9.2；`crates/serux-store`（`login_passwords`、引用名计算）；`crates/serux-console`（`login` 执行）；`src-tauri`（询问、保存、删除命令）；`ui/` 设备窗口加“已保存的串口登录密码”。

## 不做什么

- 不保存 `sudo` 的密码。串口上 `sudo` 提示出现时代填或弹安全输入框，本版不持久保存。
- 不保存 U-Boot、UEFI Shell 的登录信息（v0.5）。
- 不在任何界面显示密码内容。

## 验证

- AC-168：`login` 在 fake console 上代填，状态到 `shell_idle`，密码不进模型请求、会话记录、审计。
- AC-04：金丝雀密码跑完串口 `login` 后，模型请求体、会话目录、对话目录、前端状态快照命中 0。
- 表驱动用例：引用名后缀对相同 `user` 稳定、对不同 `user` 不同。
