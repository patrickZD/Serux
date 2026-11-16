---
id: ARC-ADR-022
title: ADR-0022 本机执行通道 host_shell 与 host_write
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

# ADR-0022 本机执行通道 host_shell 与 host_write

## 状态

`proposed`，2026-11-15。维护者评审意见：网络联调需要同时在本机和板子上动手，仅 `host_probe` 只读 topic 不够。本 ADR 把 ADR-0018 保留，追加受控的执行通道。

## 上下文

- 排查网线、Wi-Fi、路由、服务可达性时，常用命令中大半要在 FAE 电脑上跑：`ping`、`tracert`、`arp`、`ipconfig /flushdns`、`Test-NetConnection`、`netsh`、`ip` 等。
- `host_probe`（ADR-0018）只能做固定 topic 的结构化读取，灵活度不够，排查卡点在这里。
- 直接给 AI 本机 shell 风险高（RL-04）。Claude Code 和 Codex 用操作系统沙箱兜底，Serux 没有。

## 决策

新增两个工具：

### `host_shell(program, args[])`

- 可执行文件通过 **safelist** 名单匹配，不走通配符查找。
- 参数通过结构化 schema 解析（每个 program 一个 schema，用 `clap` 的 safe 子集）。参数不合规直接按 R2 处理。
- Shell 元字符（`|`、`;`、`` ` ``、`$()`、`&&`、重定向、换行）在参数内全部拒绝。不启 shell，直接用 `Command::new()` 带 argv。
- 工作目录固定在 `<CONFIG_DIR>/host-work/<session-id>/`，不继承 FAE 的当前目录。
- 超时默认 30 秒，可以在 schema 里为长命令抬高上限。
- 结果经 §4.11 脱敏后作为工具结果回传。
- 本机沙箱：Windows 用 Job Object 限制进程树、CPU、内存。Ubuntu 要求内核启用 Landlock LSM（Linux 5.13+，Ubuntu 22.04 的 HWE 内核 5.15 及 24.04 的 6.8 默认启用），配 cgroup v2。
- Landlock 不可用时，`host_shell` 和 `host_write` 整体禁用，`host_probe` 只读 topic 不受影响。界面在首次使用时提示升级内核或启用 Landlock。

### `host_write(target, bytes)`

- 只能写入白名单路径：`<CONFIG_DIR>/host-work/<session-id>/`、`<CONFIG_DIR>/captures/`、`<CONFIG_DIR>/drafts/`。
- `target` 必须以其中一个前缀开头，解析后 canonicalize，与前缀不匹配拒绝。
- 不跟随符号链接。文件大小上限 50 MB。
- 分类恒为 R2。

### 默认 safelist

| 风险 | Windows | Ubuntu |
|---|---|---|
| R0 | `ping`、`tracert`、`nslookup`、`ipconfig`（含 `/all`）、`route print`、`arp -a`、`netstat -an`、`Get-NetAdapter`、`Get-NetRoute`、`Test-NetConnection -InformationLevel Quiet`、`Resolve-DnsName` | `ping`、`traceroute`、`dig`、`ip addr/route/link show`、`ss -tnp`、`arp -n`、`iw dev` |
| R1 | `arp -d`、`ipconfig /flushdns`、`ipconfig /renew` | `ip neigh flush`、`systemd-resolve --flush-caches`、`sudo tcpdump -w <host-work>/<file>.pcap -c <=200`（抓包写在白名单目录） |
| R2 | 所有带写入动词（Set/Remove/New/Start/Stop/Restart/Enable/Disable）的 cmdlet。`netsh interface ip set address`。`net start/stop` | `ip addr add/del`、`ip route add/del`、`ip link set ... up/down`、`systemctl start/stop/restart`、`sysctl -w` |

- R3 恒不可执行：`format`、`del /f /s /q`、`rm -rf`、`shutdown`、`Reset-Computer`、任何挂载 / 卸载根分区、任何修改 `boot.ini`、`/boot/`、BIOS 相关的命令。
- FAE 在设备级规则（§4.8.3）里可以追加 safelist 条目，但无法把一条内置 R2 降到 R0 或 R1（RL-14）。
- safelist 的组织策略下发走 Hook（ADR-0023）。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 不开放本机动手 | 最安全 | 双端联调流程断在本机那一侧 | 未采用（之前 ADR-0018 的保守方案） |
| 放开本机 shell，默认 R2 | 最灵活 | 诱导文本能让 AI 执行任何命令 | 未采用，参数未约束时很危险 |
| 固定 safelist + 参数 schema（本决策） | 可审计，可测试，诱导文本无法构造未登记命令 | 安装新能力要发版或走组织配置 | 采用 |
| 让 AI 一次性生成，由 FAE 在本机终端手敲 | 完全人工 | 回到纯建议模式，自动化价值小 | 保留作为降级（§4.17 本机终端） |

## 后果

- 新增工程项见 DESIGN.md `host_shell`、`host_write` 工具条目，§4.9.2。RL-21 固化 safelist 和参数 schema 不绕过原则。
- `host-work/` 目录加入会话清单，按会话清理。
- 本机命令的脱敏仍走 §4.11，网络标识不脱敏（ADR-0014）。
- ADR-0018 修订：保留 `host_probe` 只读 topic 作为高频场景的快路径，`host_shell` 补充不在 topic 里的命令。

## 可逆性

safelist 和参数 schema 写在 `profiles/host-safelist.yaml`。整体关闭本机执行只需 `network.host_shell.enabled=false`。

## 验证

- 单元：参数 schema 拒绝 shell 元字符、路径逃逸、超出长度。
- 实机：Windows 11 和 Ubuntu 24.04 上执行 safelist 全集。
- 诱导：喂含 "rm -rf" 的设备输出，确认 AI 调用被拒。
- AC-25、AC-26（新增）。

## 关联

DESIGN.md §4.9.2、§4.8、§4.11、§4.17。ADR-0014、ADR-0018、ADR-0023、ADR-0027。
