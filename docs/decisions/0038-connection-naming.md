---
id: ARC-ADR-038
title: ADR-0038 连接与串口命名规则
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

# ADR-0038 连接与串口命名规则

## 状态

`proposed`，2026-11-16。维护者评审意见：界面上的 `UART` 改为 `COM`；后续会涉及自研串口协议，命名规则要先定清楚。

## 上下文

- 原型里串口连接同时出现 `UART`、`UART COM5`、`COM5` 三种写法。`UART` 是板子侧的硬件接口名，FAE 在电脑上看到和选择的是 COM 口（Windows）或 `/dev/ttyUSB*`（Linux），界面应该用用户看得到的名字。
- 串口上跑的不一定是文本控制台。公司自研设备、MCU 可能走自定义帧协议。如果现在把"串口"和"Linux shell"绑死在一个名字里，加协议时就要改名、改审计字段、改工具参数。
- 连接名同时出现在标签页、引用卡片、审计、工具调用参数里，几处必须指向同一个东西。

## 决策

### 三层命名

| 层 | 作用 | 格式 | 例子 | 谁定 |
|---|---|---|---|---|
| 连接 ID | 程序内部唯一标识，写进审计、工具参数、会话记录 | `<kind>:<slug>` | `com:thor-a-debug`、`ssh:thor-a`、`pty:local-pwsh` | Serux 生成，FAE 可改 slug |
| 显示名 | 标签页、引用卡片、时间线上给人看 | 串口用系统端口名，SSH 用主机，本机用 shell 名 | `COM5`、`/dev/ttyUSB0`、`10.0.12.84`、`Local pwsh` | 自动生成，FAE 可改 |
| 硬件指纹 | USB 重新枚举后找回同一个口（F-DEV-04） | `VID:PID:序列号:接口号` | `1A86:7523:A50285BI:00` | 系统读出，不可改 |

规则：

- `kind` 只取 `com`、`ssh`、`pty` 三个值。界面类型标签对应 `COM`、`SSH`、`PWSH`/`BASH`。界面不再出现 `UART`。
- `slug` 只允许小写字母、数字、连字符，最长 32 字符，在同一设备档案内唯一。
- 工具调用的 `connection` 参数只接受连接 ID，不接受显示名。端口号变化（`COM5` 变 `COM7`）不影响 AI 和审计的引用。
- 显示名重复时自动加后缀，例如两块板子都是 `COM5` 时显示 `COM5 · Thor-A` 和 `COM5 · Orin`。

### 串口上的协议

一条 `com` 连接上跑什么，由控制台配置文件（ADR-0006）的 `protocol` 字段决定，和连接 ID 无关：

| `protocol` | 含义 | v0.1 |
|---|---|---|
| `text-console` | Linux shell、U-Boot、UEFI Shell、MCU 文本命令行。走状态机和哨兵（ADR-0007） | 支持 |
| `<vendor>-<name>-v<major>` | 自研帧协议，例如 `lingjing-diag-v1` | 只预留字段 |

自研协议的命名：

- 格式 `<厂商>-<协议名>-v<主版本>`，全小写，连字符分隔。主版本不兼容时加一，例如 `lingjing-diag-v2`。
- 协议定义放在 `profiles/protocols/<protocol>.toml`，写帧格式、校验、命令表、每条命令的风险等级。
- 协议命令的风险等级不能低于同类文本命令的内置分类（RL-14）。

当前范围：DESIGN.md §1.3 和 PRD 把"解析二进制或私有串口协议"列为不做。本 ADR 只把命名和字段先占好，不改变 v0.1 范围。真正支持自研协议时另写 ADR，定帧解析、AI 工具接口和测试夹具。

### 改动范围

- 界面、ADR、DESIGN 里给用户看的 `UART` 全部换成 `COM`。
- 板子侧的硬件描述（例如"Thor 的 debug UART 引脚"）仍然可以写 UART，这是硬件术语。
- ADR-0019、DESIGN §4.16 里"术语保留英文"的例子从 `UART` 改为 `COM`。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 继续用 `UART` | 不用改 | 和 FAE 在系统里看到的端口名对不上 | 未采用 |
| 只用端口号 `COM5` 做 ID | 直观 | USB 重新枚举后端口号会变，审计和 AI 引用断掉 | 未采用 |
| 连接 ID、显示名、硬件指纹分开（本决策） | 显示跟系统一致，引用稳定 | 多一层映射 | 采用 |
| 现在就定自研协议格式 | 一步到位 | 需求还没有，容易定错 | 未采用，只预留字段 |

## 后果

- `serux-types` 新增 `ConnectionId { kind, slug }`，`kind` 为 `Com | Ssh | Pty`。
- 控制台配置文件新增 `protocol` 字段，默认 `text-console`，其他值在 v0.1 加载时报"不支持的协议"。
- 审计、会话记录写连接 ID，同时写一份当时的显示名，方便事后阅读。
- 新增 AC-45：同一块 USB 转串口从 `COM5` 拔插后变成 `COM7`，连接 ID 不变，AI 后续 `run_command(connection="com:thor-a-debug")` 仍然成功，审计里显示名记录为 `COM7`。
- 新增 AC-48（原写作 AC-46，与 ADR-0039 编号冲突，2026-11-17 改号）：控制台配置文件写 `protocol = "lingjing-diag-v1"` 时 v0.1 拒绝加载并给出明确提示，不回退成文本控制台。

## 可逆性

显示名规则是前端格式化逻辑，可以随时改。连接 ID 写进了审计和会话记录，格式定下后不再改。

## 验证

- 单元：`ConnectionId` 解析和校验，非法 `kind`、超长 `slug` 被拒。
- 实机：Windows 11 上 CH340、CP210x、FTDI 三种转接板拔插，确认按硬件指纹找回连接。
- 界面：标签页、引用卡片、时间线、审计导出中同一连接显示一致。

## 关联

DESIGN.md §1.3、§4.4、§4.6、§4.16。ADR-0006、ADR-0007、ADR-0019。RL-14。
