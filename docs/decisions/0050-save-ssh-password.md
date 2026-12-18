---
id: ARC-ADR-050
title: ADR-0050 SSH 登录成功后询问是否保存密码，并作为本机终端文字引用的脱敏比对来源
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

# ADR-0050 SSH 登录成功后询问是否保存密码，并作为本机终端文字引用的脱敏比对来源

## 状态

`accepted`，2026-11-25。维护者参照 MobaXterm 的做法决定，并选定保存范围、“不再询问”的记录位置、删除入口和索引位置。

## 上下文

ADR-0049 的 Q1 定的是：发送带本机终端文字引用的消息时，脱敏器额外装入所有设备已保存的凭据值。T105 开工时核实，v0.2.x 里没有任何设备凭据被保存过：

- 会话 `meta.json` 的 `credential_ref` 在 `device_session.rs` 里写死为 `None`。
- `session_open_ssh` 每次都现场询问密码，`ssh_session::connect` 的 `saved` 参数一直传 `None`（t35-split §5）。
- 设备档案没有凭据字段，`CredentialVault` 没有枚举接口。

所以 Q1 按原写法实现，装入的是空集合，挡不住 FAE 在本机终端里敲的 `sshpass -p <密码>`。DESIGN §4.14.2 早就规划了“表单选了已保存的凭据”这条路径，但从没有保存的入口。

## 决策

| 编号 | 决定 |
|---|---|
| S1 | 只保存 SSH 的“密码”认证方式的密码。keyboard-interactive 的回答和私钥密码短语本版不保存，私钥文件仍每次由表单提交 |
| S2 | 认证成功后才问，失败不问。询问不阻塞连接：终端照常可用，问题以对话框出现，和 MobaXterm 一样。凭据库不能持久保存（`NotPersistent`）、`ssh.offer_save_password = false`、或这次的密码本来就是读出来的已保存密码时，不问 |
| S3 | 询问载荷只有 `user`、`host`、`port`，不含密码。密码的副本留在后端内存（`Zeroizing`），回答后或连接关闭时清零，不经过窗口 |
| S4 | 选“保存”时写进系统凭据库，引用 `cred://<device_id>/ssh-<16 位十六进制>`，后缀是 `user`、规整后的 `host`、`port` 的 SHA-256 前 8 字节。同时在设备档案 `devices.json` 的新字段 `ssh_passwords` 里记 `{user, host, port}`，不记密码 |
| S5 | 下次用同一台设备、同一个 `user@host:port` 以密码方式连接（含手动重连）时，后端读出已保存的密码直接用，不再问。已保存的密码被服务器拒绝时如实报告，不改为询问，不尝试其他凭据（F-CRED-03）；FAE 在设备窗口删除它后再连 |
| S6 | 询问框的“不再询问”写 `config.toml` 的 `ssh.offer_save_password = false`，点哪个按钮都生效，设置窗口能重新打开。已保存的密码照常使用 |
| S7 | 设备窗口列出该设备已保存的密码（`user@host:port`），每条可删除。删除先删凭据库，再改设备档案。删除设备时先删它的全部已保存密码，凭据库删不掉就不删设备 |
| S8 | ADR-0049 Q1 的“所有设备已保存的凭据”就是所有设备 `ssh_passwords` 指向的密码。只在消息带文字引用时读，只在后端内存里用。凭据库读取失败时整条不发（RL-08） |

## 对红线的影响

不改任何红线。RL-03：密码只在系统凭据库和后端内存里，不进 `devices.json`、会话记录、审计、导出、模型请求、前端状态。RL-15：已保存的密码只在后端读取，询问框和设备窗口只见 `user@host:port`。RL-08：脱敏比对读不到凭据就不发。

## 考虑过的选项

| 选项 | 结论 |
|---|---|
| 在 SSH 表单里加“保存密码”复选框 | 未采用。表单提交时还不知道密码对不对，会存下错误密码 |
| 只写会话 `meta.json` 的 `credential_ref` 当索引 | 未采用。会话记录按保留期清理后，密码还在凭据库，设备窗口列不出、删不掉，脱敏也比对不到 |
| 引用名直接用 `user@host:port` | 未采用。引用的名字部分只能是 32 字符以内的小写字母、数字和连字符，主机名和 IPv6 地址放不进去 |
| 认证失败时自动删除已保存的密码并改为询问 | 本版不做（维护者 2026-11-25 选定只在设备窗口删除） |
| 通用的密码形态匹配（`-p <值>`、`password: <值>`） | 未采用。是新的规则集，有误报漏报，超出 Q1 范围 |

## 后果

**变好的：** 同一台设备重复登录不用每次输密码；本机终端文字引用里出现已保存的密码时会被替换。

**变差的：** 系统凭据库里多了 Serux 存的密码，凭据库被解锁的人能读到。这与 F-CRED-01 一致，是有意承担的。脱敏只认识保存过的密码：没保存的、或在别的工具里用的密码，选中发送时仍可能原样发出，发布说明写明。

**改动面：**

| 位置 | 改动 |
|---|---|
| `docs/DESIGN.md` | F-CRED-04（新增）；§3.7 设备窗口；§4.12；§4.13.1 `ssh.offer_save_password`；§4.14.2 询问种类 `savePassword` 和凭据来源；§4.17.4 Q1 来源；AC-154 到 AC-158；变更记录 |
| `crates/serux-store` | 引用名的计算；`devices.json` 的 `ssh_passwords`；`config.toml` 的 `[ssh]` |
| `src-tauri` | 认证成功后的询问、回答、保存；连接时读已保存密码；列出和删除命令；删除设备时清凭据库；T105 的枚举 |
| `ui/` | 保存询问框；设备窗口的“已保存的 SSH 密码”；设置窗口的开关 |
| 磁盘格式 | `devices.json` 新增可选字段 `ssh_passwords`（为空时不写出，`schema_version` 仍为 1，旧版本读到会忽略）；`config.toml` 新增 `[ssh] offer_save_password`（缺省 `true`）。两项维护者 2026-11-25 批准 |

## 不做什么

- 不保存 keyboard-interactive 的回答、私钥密码短语和私钥文件。
- 不保存 SSH 的连接参数（主机、端口、用户名仍每次由表单填写），不做自动登录。
- 不在任何界面显示已保存的密码内容。
- 不提供明文文件存储（§4.12）。

## 验证

AC-154 到 AC-158，见 DESIGN §7。
