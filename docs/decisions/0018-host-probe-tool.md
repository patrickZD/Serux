---
id: ARC-ADR-018
title: ADR-0018 本机环境读取用 host_probe 工具统一入口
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

# ADR-0018 本机环境读取用 host_probe 工具统一入口

## 状态

`proposed`，2026-11-15。维护者评审意见：网络排查时，AI 既要读本机环境、文件夹和配置，也要通过串口和 SSH 读板子。本 ADR 定义怎么在不破坏权限模型的前提下让 AI 读本机。

## 上下文与驱动因素

- 排查双端通信问题时，AI 需要知道 FAE 电脑的 IP、路由、ARP、所用 USB-转串口的枚举情况，才能和板子上的信息比对。这些数据在 FAE 的本机，不是在板子上。
- 不能让 AI 在本机随意执行命令。本机有 FAE 的私钥、浏览器 Cookie、其他客户的资料和个人文件，AI 不该进去。
- 权限模型（§4.8）目前只覆盖发往目标设备的字节。本机命令要用单独的通道，并且走同一套权限判定。

## 决策

新增工具 `host_probe`，是 AI 读本机环境的唯一入口。实现要点：

### 工具形状

```text
host_probe(topic, args?) -> ProbeResult
```

`topic` 是枚举，一个 topic 对应一个固定的收集脚本，结果结构固定。首批 topic：

| topic | 返回 | 实现方式 |
|---|---|---|
| `network_interfaces` | 本机所有网卡名、MAC、IPv4/IPv6、子网、状态、MTU | Windows 用 `GetAdaptersAddresses`，Ubuntu 用 netlink |
| `routes` | 路由表 | 同上 |
| `arp` | ARP 缓存 | 同上 |
| `listen_ports` | 本机监听端口和对应进程名（不含命令行） | Windows `GetExtendedTcpTable`、Ubuntu `/proc/net/tcp` |
| `serial_ports` | 已枚举的串口、USB VID/PID、序列号、是否被 Serux 占用 | 复用 `serux-transport` 的枚举 |
| `dns_resolve` | 对给定域名的解析结果 | 系统 DNS，args: `{host}` |
| `ping` | 从本机 ping，返回 RTT 和丢包 | Windows 用 `IcmpSendEcho2`，Ubuntu 用非特权 ICMP datagram socket（依赖 `net.ipv4.ping_group_range`，待验证），args: `{host, count<=5}` |
| `list_dir` | 白名单目录下的文件名、大小、修改时间，不递归超过 3 层 | `std::fs`，不跟随符号链接 |
| `os_info` | 操作系统版本、主机名、架构、Serux 版本 | 启动时采集 |
| `env_file` | 读取白名单目录内的文本文件 | `std::fs`，不跟随符号链接 |

每个 topic 走纯 Rust 实现，不 shell out。结果以结构化 JSON 返回。

### 权限判定

- `host_probe` 不向目标设备发送字节，不属于 §4.8 定义的 AI 动作，不走风险分级矩阵。它有自己的三条规则：
  1. 首次使用任一 topic 时弹一次设备级确认："允许 AI 读取本机 `<topic>`。可随时撤回。"同意后对该设备持续生效。
  2. `observe` 模式下只允许不产生网络流量的 topic：`network_interfaces`、`routes`、`arp`、`listen_ports`、`serial_ports`、`os_info`、`list_dir`、`env_file`。`ping`、`dns_resolve` 会从本机发包，`observe` 下拒绝。
  3. `list_dir`、`env_file` 只能访问白名单目录。
- `env_file` 的白名单初始为空，FAE 显式加入才允许。常见候选目录给出引导：`<USERPROFILE>/.ssh/config`（内容按 §4.11 脱敏）、`<USERPROFILE>/.serux/profiles/`、`<USERPROFILE>/.serux/notes/`。
- `env_file` 不跟随符号链接（同 RL-17）。

### 边界

- `host_probe` 不提供执行任意命令的 topic。不新增 shell 执行入口。
- 不读 `AppData`、`Documents`、代码仓库、浏览器数据目录，除非 FAE 显式把路径加入白名单。
- 结果经过 §4.11 的脱敏管线：凭据内容照常遮盖，网络信息原样发送（ADR-0014）。
- 工具调用的参数和结果都写审计（§4.13）。审计事件新增 `host.probed`。
- 单次结果大小上限 256 KB，`env_file` 单文件 1 MB。超出截断并在结果里说明。

### 和 Skill 的配合

Skill 描述里可以声明 `required_host_topics: [...]`，告诉 FAE 启用这个 Skill 会用到哪些 topic。首次启用时统一确认，省得每次都弹窗。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 固定 topic 的 `host_probe`（本决策） | 可审计，可测试，扩展清楚 | 加新能力要发版 | 采用 |
| 给 AI 一个本机 shell 工具（Claude Code、Codex 的做法） | 最灵活 | 那两个工具靠操作系统沙箱兜底（Codex 在 Linux 用 Landlock 和 seccomp）。Serux 首版不做本机沙箱，开放 shell 等于让诱导文本直接作用于 FAE 电脑 | 未采用，作为后续选项 |
| 允许 AI 修改本机配置（如给网卡加 IP） | 网络排查可一步到位 | 改的是 FAE 电脑，出错会影响 FAE 其他工作 | 首版不做。AI 给出步骤，FAE 自己操作。后续可考虑固定动作集加单独确认 |
| 让 AI 读本机任意文件 | 简单 | 隐私和凭据风险大 | 未采用 |
| 把本机数据当作上下文塞进系统提示 | AI 不用主动调用 | 浪费上下文。信息过时。不可审计 | 未采用 |

## 后果

- 新增工程项见 DESIGN.md §2.6 F-AI-14、§4.9.2 工具表、§4.13 事件、RL-18、AC-23。
- 权限模型不变：§4.8 的分类器只管发往目标设备的字节。`host_probe` 的规则独立实现在 `serux-agent`，并写入审计。
- 架构信任边界（§4.1）更新：现在 T1 既对 T3（目标设备）发出字节，也对 T1 内的本机环境发出结构化查询。新增 "T1' 本机数据平面"，由 `host_probe` 单独承接。
- 隐私：Thor 相关排查会读本机网络信息，这些会随请求发到模型端点。AC-18 已经覆盖：网络信息原样发送。

## 可逆性

topic 以配置形式加入，删除一个 topic 只影响依赖它的 Skill。白名单由 FAE 维护，可随时清空。

## 验证

- 单元：每个 topic 的结构体字段固定、空结果正常处理。
- 回放：构造一次"本机 ping 板子失败 → 查本机路由 → 查板子路由"的流程，确认两端查询都走审计。
- 隐私：故意把 `~/.ssh/id_ed25519` 放进白名单，确认内容被 §4.11 脱敏管线替换为 `<REDACTED:private-key-block>`。
- 检查状态：待验证。

## 关联

DESIGN.md §2.6 F-AI-14、§4.1、§4.8、§4.9.2、§4.11、§4.13、RL-18、AC-23。ADR-0014、ADR-0015、ADR-0017。
