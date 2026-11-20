---
id: ARC-DESIGN-001
title: Serux 工程设计
diataxis: explanation
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/PRD.md
product_version: pre-v0.1
change_ticket: null
---

# Serux 工程设计

本文是 Serux 的工程设计，覆盖功能需求、交互、架构、架构红线和验收标准。产品背景、用户和定位见 [PRD](PRD.md)，版本节奏见 [ROADMAP](ROADMAP.md)，单项决策的取舍见 [决策记录](decisions/README.md)。

文档约定：

- 章节编号是稳定引用。代码注释和其他文档用 `DESIGN.md §4.7` 的形式引用本文。新增内容只追加章节或条目，不重排，不复用编号。废弃条目保留编号，标注"已废弃"及替代条目。
- 需求编号 `F-*`、红线编号 `RL-*`、验收编号 `AC-*`、待确认编号 `P-*` 同样稳定。
- MUST、MUST NOT、SHOULD、MAY 按 RFC 2119 和 RFC 8174 解释。
- `<UPPER_SNAKE_CASE>` 是待确认值，汇总在 §9。
- 当前状态：评审稿，尚无代码。

## 1. 概述

### 1.1 目标

Serux 是运行在 FAE 电脑上的串口和 SSH 终端，内置 AI Agent。Agent 运行在 FAE 电脑端，通过已建立的串口或 SSH 连接读取目标设备输出、向目标发送命令或按键。目标设备上不安装、不上传任何 Serux 组件。

工程目标：

1. 手动终端：串口和 SSH 终端可以独立使用。AI 未配置、不可用或出错时，终端功能不受影响。
2. AI 读取：AI 能读取终端输出、FAE 引用的片段、AI 自己执行的命令结果，并据此分析。
3. AI 执行：AI 能通过串口或 SSH 向目标发送命令或按键。每个发送动作先经本地权限引擎判定，需要时由 FAE 审批。
4. 多控制台：AI 能在 Linux shell、Bootloader（U-Boot、UEFI Shell）、登录提示、MCU 命令行等控制台状态下工作，行为由控制台配置文件 (console profile) 定义。
5. 可追溯：AI 的每个动作都有本地审计记录，覆盖提议、判定、审批、实际发送的字节和结束状态。

### 1.2 非目标

- 在目标设备上安装常驻 Agent、helper 程序或脚本，包括"上传后执行再删除"的方式（RL-11）。
- 固件烧录、刷机、编译、代码编辑。
- 无人值守的自动运维。Serux 不提供跳过人工确认的模式（RL-02）。
- macOS 客户端（ADR-0002）。
- 多人共享会话、远程陪同。
- Telnet、RDP、VNC 等其他协议。
- 自动判断两个连接是否属于同一台设备。绑定关系由 FAE 显式建立。
- 解析二进制或私有串口协议（Modbus、自定义帧等）。

### 1.3 术语

| 术语 | 定义 |
|---|---|
| 设备 (Device) | FAE 在 Serux 中建立的目标设备档案，聚合一个或多个连接，带设备型号、软件版本、平台标签、客户标签、默认权限模式和数据外发策略 |
| 连接 (Connection) | 到目标的一条通道：一个串口，或一个 SSH 端点 |
| 会话 (Session) | 从打开设备工作区到关闭的一次工作过程，包含该设备所有连接的收发记录、AI 对话和审计事件 |
| 控制台 (Console) | 连接另一端正在接收输入的程序，例如 bash、U-Boot、UEFI Shell、NuttX nsh。同一条串口连接上的控制台会随启动过程变化 |
| 控制台配置文件 (console profile) | 描述一类控制台的数据文件：提示符特征、换行、命令结束判定、退出码获取、命令风险分类等（§4.6） |
| 控制台状态 (console state) | Serux 对某条连接当前控制台的判定结果，例如 `boot_log`、`shell_idle`（§4.6.3） |
| AI 动作 (AI action) | AI 通过工具调用请求的、会向目标发送字节的操作。只读取本地缓冲区的工具调用不算 AI 动作 |
| 风险等级 (risk level) | 本地分类器给 AI 动作打的等级：R0、R1、R2、R3、U（§4.8.2） |
| 权限模式 (permission mode) | 会话级设置：`observe`、`ask`、`auto`（§4.8.1） |
| 规则 (rule) | allow、ask、deny 三类匹配规则，分层加载（§4.8.3） |
| 写入权 (writer lease) | 某一时刻允许向某条连接写字节的唯一持有者：用户、某个 AI 动作或系统（§4.7.4） |
| 哨兵 (sentinel) | 附加在命令前后、带随机数的回显标记，用来界定串口命令输出并取得退出码（§4.7.2） |
| 审计事件 (audit event) | 追加写入的本地记录，描述 AI 动作的生命周期或系统事件（§4.13） |
| 模型端点 (model endpoint) | FAE 配置的 LLM 服务：协议、地址、模型名、API key 引用，标记为 `cloud` 或 `private` |
| 排查 Skill | 本地目录形式的排查过程，一个 Skill 一个目录，入口 `SKILL.md`，frontmatter 至少含 `name`、`description`。AI 按需加载并把其中命令通过 Serux 的工具发送（§4.9.5、ADR-0015） |
| 知识包 (knowledge pack) | 本地只读事实材料，按平台组织（§4.9.4）。与 Skill 的区别：知识包回答"是什么"，Skill 回答"怎么查" |
| 脱敏 (redaction) | 内容发往模型端点前，把凭据、密钥等 AI 用不到原值的片段替换为占位符的处理。网络标识和设备标识不在范围内（§4.11） |

### 1.4 假设与约束

| 编号 | 内容 | 类型 | 状态 |
|---|---|---|---|
| A-01 | FAE 电脑为 Windows 10/11 x64 或 Ubuntu 22.04/24.04 x64（ADR-0002） | 约束 | 已确认 |
| A-02 | 先内部使用，保留对外发布。依赖许可证按 ADR-0003 准入 | 约束 | 已确认 |
| A-03 | 技术栈为 Rust + Tauri 2 + TypeScript（ADR-0001） | 约束 | 已确认 |
| A-04 | 模型接入同时支持云端和私有端点（ADR-0004） | 约束 | 已确认 |
| A-05 | AI 需支持启动日志、Bootloader、登录提示、Linux shell、MCU 命令行全部控制台状态 | 约束 | 已确认 |
| A-06 | 首个验证平台是 NVIDIA Jetson Thor 载板 + Ubuntu 24.04。调试串口数量、设备节点、波特率、启动链细节为 `<THOR_CONSOLE_FACTS>` | 假设 | 待确认（P-01） |
| A-07 | 现场 FAE 电脑可能没有公网，此时只能用私有或本机模型端点，或只用手动终端 | 假设 | 待确认 |
| A-08 | 目标 Linux shell 为 POSIX 兼容 shell（bash、dash、busybox ash），支持 `printf` 和 `$?` | 假设 | 待验证 |
| A-09 | 客户已同意 FAE 在其设备上执行诊断命令。把设备数据发往云端模型需另行取得客户同意，由 FAE 按设备确认（F-LLM-04） | 假设 | 待确认 |

## 2. 功能需求

### 2.1 设备与连接

| 编号 | 需求 |
|---|---|
| F-DEV-01 | FAE 可创建设备档案：名称（必填）、设备型号 `modelNo`（选填，自由输入，历史值作候选，如 `N60`、`N1100`、`T80`）、软件版本 `softwareVersion`（选填，自由输入，历史值作候选，如 `JetPack 7.1 / L4T 38.4.0`）、平台标签（v0.2 起，如 `jetson-thor`，用于匹配知识包和 Skill，v0.1 不出现）、客户标签（选填，0..n 个，取自标签库，见 F-DEV-06）、默认权限模式（只能是 `observe` 或 `ask`，新建设备为 `observe`）、模型端点、数据外发策略 |
| F-DEV-02 | 一个设备可关联 0..n 个串口连接和 0..n 个 SSH 连接。绑定关系由 FAE 显式建立，Serux 不自动推断 |
| F-DEV-03 | 每个连接独立显示状态 `disconnected`、`connecting`、`connected`、`reconnecting`、`error`，支持手动连接、断开、重连 |
| F-DEV-04 | 串口连接按 USB VID、PID、序列号、接口号识别，不只依赖 `COMn` 或 `/dev/ttyUSBn`。USB 重新枚举后自动重新打开，可关闭此行为。**没有序列号的转接板（常见的 CH340）没有指纹**：Windows 为它们生成的实例号会被截成一位十六进制数，不能当序列号用，所以这类转接板不自动重开，拔插后 FAE 需手动重新选择端口，界面要说明原因 |
| F-DEV-05 | AI 工具调用必须指明连接 ID。AI 只能访问当前设备工作区内的连接 |
| F-DEV-06 | 客户标签库：FAE 可在设备上选择已有标签或新建标签，新建后保存到标签库供下次使用。标签以胶囊显示，一行最多 3 个，其余折叠为 `+N`。每个标签有颜色，新建时从 6 色色板按顺序分配，可修改。颜色只是外观，不表示风险或状态，不使用 R0-R3 的颜色。可在设备工作区顶部随时增删。统计和看板不在 v0.1（ADR-0041） |

### 2.2 串口

| 编号 | 需求 |
|---|---|
| F-SER-01 | 枚举串口。新建会话对话框的端口表只显示端口名和描述（厂商加产品名，无描述的蓝牙串口和内置串口显示系统给出的名称）。VID、PID、序列号、接口号不在表中显示，仅用于 F-DEV-04 的硬件指纹 |
| F-SER-02 | 配置波特率（含自定义值）、数据位、校验位、停止位、流控（none、RTS/CTS、XON/XOFF） |
| F-SER-03 | 显式配置并显示 DTR、RTS 在打开时和打开后的电平。AI 切换 DTR、RTS 按 R2 处理（可能复位目标） |
| F-SER-04 | 文本视图和 HEX 视图。原始字节完整保存，显示层的编码转换（UTF-8、GBK 等）不改动存储内容 |
| F-SER-05 | 每行带接收时间戳（主机时间），可在"显示"中开关，支持搜索。会话记录始终保存（RL-16），新建会话对话框没有"记录会话"开关 |
| F-SER-06 | 发送设置：换行符（CR、LF、CRLF）、本地回显、字符间延时、行间延时（用于输入缓冲小的 Bootloader 和 MCU 控制台） |
| F-SER-07 | 输出归属：区分设备主动输出和某次发送后执行窗口内的输出，在时间线中标注（§4.7.2） |
| F-SER-08 | 发送 Break 信号 |
| F-SER-09 | Linux 下打开串口因权限失败时，提示把当前用户加入 `dialout` 组的命令 |
| F-SER-10 | 一台设备可以保存多个串口连接，但同一时刻只有一个处于 `connected`。已有串口连接未断开时再打开另一个，打开被拒绝，提示先断开当前连接，不自动断开。提示的位置和文案见 §3.7.1 |
| F-SER-11 | 新建串口会话的连接名默认为 `<设备 slug>-com`，同一设备下已有同名时依次为 `<设备 slug>-com-2`、`-com-3`。连接 ID 为 `com:` 加该名称（ADR-0038），对话框里不显示前缀，FAE 可改 |

### 2.3 SSH

| 编号 | 需求 |
|---|---|
| F-SSH-01 | 认证方式：密码、公钥（Ed25519、ECDSA、RSA）、keyboard-interactive |
| F-SSH-02 | 主机密钥校验：首次连接显示指纹，由 FAE 确认后记录。指纹变化时阻止连接，显示新旧指纹，FAE 显式选择后才继续（RL-07） |
| F-SSH-03 | 用户交互终端使用 PTY channel，随窗口尺寸变化发送 window-change |
| F-SSH-04 | AI 命令默认走独立 exec channel，每条命令一个 channel，取得 stdout、stderr、退出码、耗时（ADR-0008） |
| F-SSH-05 | 用 keepalive 检测断线。断线后连接转 `disconnected`，界面显示断线提示，由 FAE 手动重连，不自动重连。执行中的 AI 动作在断线时置为 `unknown` |
| F-SSH-06 | 不启用 agent forwarding 和端口转发。跳板机 (ProxyJump) 和 ssh-agent 支持待确认（P-06） |

### 2.4 终端

| 编号 | 需求 |
|---|---|
| F-TERM-01 | 终端仿真兼容 `xterm-256color`：颜色、光标控制、备用屏幕（vim、htop、menuconfig）、中文宽字符、输入法输入 |
| F-TERM-02 | 回滚缓冲区有上限 `<SCROLLBACK_LINES>`，超出部分可从会话记录检索 |
| F-TERM-03 | 搜索（可选正则）、复制、粘贴。多行内容粘贴到串口前提示确认，并按 F-SER-06 节流 |
| F-TERM-04 | 后端维护无头终端模型，为 AI 提供屏幕快照和去除转义序列的行日志（ADR-0009） |
| F-TERM-05 | 设备工作区支持本机终端标签（PowerShell / cmd / bash / WSL），仅供 FAE 自用，AI 工具不可访问（§4.17、ADR-0021） |

### 2.5 上下文引用

| 编号 | 需求 |
|---|---|
| F-CTX-01 | 在任一终端选中文本后浮出"问 AI""加入对话""复制"。从选中到引用进入对话不超过 2 次操作 |
| F-CTX-02 | 可引用的范围：选中片段、最近 N 行、某时间段、某次 AI 动作的完整输出 |
| F-CTX-03 | 引用卡片显示来源（设备、连接、时间范围、行数、字节数），可预览、移除、跳回原文位置 |
| F-CTX-04 | 发送前可查看脱敏后的实际内容和大小。超过 `<CONTEXT_CONFIRM_BYTES>` 时需再次确认 |

### 2.6 AI 会话与工具

| 编号 | 需求 |
|---|---|
| F-AI-01 | 每个设备工作区一个 AI 会话，AI 可见该设备所有已连接的连接 |
| F-AI-02 | AI 只能通过 §4.9.2 定义的工具读取或操作目标，不提供"写任意字节"的工具 |
| F-AI-03 | AI 回复与设备原始输出分区显示，AI 内容不写入终端区域 |
| F-AI-04 | 每个 AI 动作在对话区显示动作卡片：命令、目标连接、风险等级、判定结果、执行状态、退出码、输出摘要、跳转原文 |
| F-AI-05 | 停止按钮和快捷键 `<STOP_HOTKEY>` 立即结束 AI 循环：取消待审批动作，按 §4.7.5 处理运行中动作，列出已执行、未执行、结果未知的动作。界面说明停止不会撤销已执行的操作 |
| F-AI-06 | AI 可用 `request_user_action` 请 FAE 完成物理操作（上电、插拔线缆、按恢复键），等待 FAE 回复后继续 |
| F-AI-07 | 平台知识包：按设备平台标签提供对应知识文档，AI 按需读取（§4.9.4） |
| F-AI-08 | 排查 Skill：从已登记目录扫描 Skill，AI 按需加载并执行其中步骤。Skill 中的脚本不自动运行，命令经 Serux 工具发送并受权限判定（§4.9.5、ADR-0015） |
| F-AI-09 | 对话面板顶部选择模型时，Skill 和 Agent 来源跟随所选模型的 Skill Set（§4.9.6、ADR-0017） |
| F-AI-10 | 对话结束后 FAE 可点"生成 Skill"，Serux 产出 SkillDraft 并弹出预览抽屉。预览可逐步保留、跳过、改为文字说明，可抽取变量，可选择保存、保存并重放验证、只存草稿（§3.6、§4.9.7、ADR-0016） |
| F-AI-11 | 变量自动抽取建议：按本次对话中低频且符合已知格式的值生成占位符候选（§4.9.7、ADR-0016） |
| F-AI-12 | Skill Set 管理：FAE 可创建、克隆、改名 Skill Set，设备档案可覆盖模型默认的 Skill Set（ADR-0017） |
| F-AI-13 | 对话面板顶部选择器显示模型名、端点标签、Skill Set 名、启用 Skill 数量（ADR-0017） |
| F-AI-14 | 本机环境读取：AI 通过 `host_probe(topic, args)` 读取本机网络、路由、ARP、端口、串口枚举、OS 信息、白名单内的目录和文件，并可从本机发起 `dns_resolve`、`ping`。首次使用需设备级确认。`observe` 模式下只允许不产生网络流量的 topic（§4.9.2、ADR-0018） |
| F-AI-19 | 每条 AI 回答带三态反馈（有帮助 / 没帮助 / 关键一步），可追加标签（根因准、步骤对、Skill 可复用、模型错、Skill 不适用）和一行文字备注。反馈与 Skill、模型、设备平台关联，落本地 JSONL（M1），不外发（ADR-0039） |

### 2.7 权限与审批

| 编号 | 需求 |
|---|---|
| F-PERM-01 | 三种权限模式 `observe`、`ask`、`auto`，状态栏常驻显示，随时可切换，对下一个 AI 动作生效 |
| F-PERM-02 | 新会话使用设备默认模式。`auto` 只在当前会话有效，不能设为默认，连接断开重连后回到 `ask` |
| F-PERM-03 | 每个 AI 动作经本地分类得到 R0、R1、R2、R3 或 U，再按 §4.8.4 判定为 allow、ask、deny |
| F-PERM-04 | 审批卡片提供：批准、编辑后批准、拒绝（可附理由回传 AI）、"本会话不再询问此类命令"、"此设备不再询问此类命令"。后两项只对 R0、R1、U 提供 |
| F-PERM-05 | R2 审批需要单独确认：不可批量批准，不可记住，不提供快捷键，并显示 AI 给出的目的、预期影响和回退方法 |
| F-PERM-06 | R3 动作直接拒绝，不发送任何字节。卡片说明原因，并提示 FAE 如确需执行只能自己在终端输入 |
| F-PERM-07 | 设置页可查看、增删规则，显示每条规则的来源层级 |

### 2.8 凭据

| 编号 | 需求 |
|---|---|
| F-CRED-01 | SSH 密码、私钥口令、设备登录口令、模型 API key 存入系统凭据存储（Windows Credential Manager、Linux Secret Service） |
| F-CRED-02 | 出现登录提示或 `sudo` 口令提示时，由 Serux 代填凭据或弹出安全输入框。AI 只能请求使用某个凭据引用，看不到凭据内容（ADR-0010） |
| F-CRED-03 | 认证失败或无 sudo 权限时，如实报告给 AI 和 FAE，不尝试其他凭据，不尝试绕过 |

### 2.9 审计与导出

| 编号 | 需求 |
|---|---|
| F-AUD-01 | 写入审计事件的范围：AI 动作生命周期、权限模式切换、规则变更、凭据代填（只记事件，不记内容）、连接状态变化、停止与接管 |
| F-AUD-02 | 时间线视图按时间合并显示用户输入、AI 动作、设备输出和系统事件，可按连接和执行者过滤 |
| F-AUD-03 | 会话可导出为 Markdown 报告：设备信息、时间线摘要、AI 动作清单与结果、FAE 结论。导出前可预览、可编辑，可选择是否应用脱敏 |
| F-AUD-04 | 会话数据只存本地，保留 `<RETENTION_DAYS>` 天，可手动清除 |
| F-AUD-05 | 文本日志导出：每行为 `<时间戳> <方向> <文本>`。时间戳为 RFC 3339 本地时区、毫秒精度。方向 `<` 表示接收，`>` 表示发送。不可显示字节写成 `\xNN`。导出不修改原始记录。默认文件名 `{device}_{connection}_{YYYYMMDD-HHMMSS}.log`，导出时可改 |

### 2.10 模型接入与数据外发

| 编号 | 需求 |
|---|---|
| F-LLM-01 | 支持两类协议：Anthropic Messages API、OpenAI 兼容 Chat Completions API。可配置多个端点 |
| F-LLM-02 | 每个设备选择一个模型端点。端点标记 `cloud` 或 `private`（本机或公司内网） |
| F-LLM-03 | 端点不支持工具调用时，该端点只能用于 `observe` 模式 |
| F-LLM-04 | 某设备首次向 `cloud` 端点发送内容前弹出确认，说明数据会离开本机并要求确认客户已同意。确认结果写入设备档案和审计 |
| F-LLM-05 | 所有发往模型端点的内容经过脱敏管线（§4.11）。脱敏出错时不发送 |
| F-LLM-06 | 端点不可用、超时、限流、拒答时，AI 面板显示错误和可选操作，终端不受影响 |
| F-LLM-07 | 不上传使用统计或遥测数据 |
| F-LLM-08 | 模型端点可关联一个 Skill Set（§4.9.6、ADR-0017） |

## 3. 交互设计

### 3.1 主界面布局

```text
左栏：设备列表
  - N60-A1D1 [帕西尼]：串口（已连接）、SSH（未连接）
  - N1100-A2D1 [天机]
中栏：设备工作区
  - 标签页：串口 COM5 | SSH <HOST> | 时间线
  - 终端区域（xterm.js）
右栏：AI 面板（侧边栏，布局见 §3.6）
  - 对话区：AI 回复、FAE 输入、`@` 引用、`/skill` 调用
  - 任务时间线：Skill 调用、动作卡片、引用卡片、物理操作请求，按发生时间排列
  - 输入框、当前任务、[停止]
底部状态栏
  - 设备 | 权限模式 observe/ask/auto | 模型端点 cloud/private | 运行中动作 | 写入权
```

文字说明：左栏是设备列表和各连接状态。中间是设备工作区，每个连接一个终端标签页，另有时间线标签页（F-AUD-02）。右栏是 AI 面板，依次为对话、引用卡片、动作卡片和审批卡片、输入框和停止按钮。底部状态栏显示当前设备、权限模式、模型端点类型、运行中的 AI 动作、各连接写入权持有者。

#### 3.1.1 菜单栏

菜单栏在标题栏上（ADR-0028），顺序固定。v0.1 只放有对应需求的项，没有功能的项不出现。快捷键只写已在 §4.19 注册的，其余留空；同一个键位不在两个菜单项上重复出现（RL-27）。

| 菜单 | 项 | 命令或来源 | 键位 |
|---|---|---|---|
| 文件 | 导出会话日志… | `bundle.io`（F-AUD-05） | |
| 文件 | 设置… | `settings.open` | `Ctrl+,` |
| 文件 | 退出 | 关闭窗口 | |
| 编辑 | 复制、粘贴 | F-TERM-03，多行粘贴先确认 | |
| 编辑 | 查找… | F-TERM-03，可选正则 | |
| 视图 | 设备栏 | `device.toggle_sidebar` | `Ctrl+[` |
| 视图 | 文本视图、HEX 视图 | F-SER-04 | |
| 视图 | 编码：UTF-8、GBK | F-SER-04，只改显示，不改存储 | |
| 视图 | 显示时间戳 | F-SER-05 | |
| 会话 | 新建会话… | `session.new`，打开会话类型选择，与工具条的“新建会话”相同 | `Ctrl+T` |
| 会话 | 新建串口会话…、新建 SSH 会话… | 直接打开对应的新建对话框，跳过类型选择 | |
| 会话 | 下一个标签 | `terminal.next_tab` | `Ctrl+Tab` |
| 会话 | 关闭标签 | `terminal.close_tab` | `Ctrl+W` |
| 会话 | 发送 Break | F-SER-06，仅串口会话可用 | |
| 设备 | 新建设备…、设备管理… | `device.manager`（F-DEV-01、F-DEV-06） | |
| 工具 | 命令面板 | `palette.open` | `Ctrl+K` |
| 工具 | 统计看板… | `stats.open`，v0.2 之后随统计功能加入，v0.1 灰色不可用（§3.8） | |
| 帮助 | 键盘快捷键 | 打开设置的快捷键分区 | |
| 帮助 | 关于 Serux | 版本、许可证 | |

当前不可用的项（例如没有串口会话时的"发送 Break"）显示为灰色，不隐藏，位置不变。AI、Skills、记忆、Hook、MCP 的菜单项随各自功能上线时再加，不预留。

#### 3.1.2 连接状态点（T35e）

设备列表和标签页上的小圆点颜色与 F-DEV-03 的五个状态一一对应：

| 状态 | 颜色变量 | 原型色 |
|---|---|---|
| `connected` | `--srx-risk-r0` | 绿 |
| `connecting` | `--srx-accent-primary` | 蓝 |
| `reconnecting` | `--srx-risk-r2` | 橙 |
| `error` | `--srx-risk-r3` | 红 |
| `disconnected` | `--srx-fg-muted` | 灰 |

不新增颜色变量：复用主题变量意味着浅色主题会自动得到相匹配的色号（RL-19）。颜色之外加 `aria-label`，仅凭颜色也能知道状态。重连中的点轻微脉动，用来和断开的灰点区分。

#### 3.1.3 终端启动横幅（T35e）

串口或 SSH 刚打开时，终端最顶上由 Serux 打印一块本地横幅，让 FAE 先看到连的是哪台设备、权限模式和凭据策略，再看设备自己的欢迎输出。

**只在屏幕上，不进记录。** 横幅字节由前端直接写进 xterm 实例，不经后端，不进 `conn-<id>.jsonl`，不进文本日志。RL-16 要求会话记录保存原始收发字节，横幅从来不是收发字节，所以它不能混进记录，否则回放和导出就多出设备从未发过的内容。横幅在 `openTerminal` 返回后、第一批设备字节写入前打印，所以设备输出一定排在它后面。

**内容。** 一块带框的文字，三部分：

1. 第一行：`Mscape · Serux v<版本>`，版本在构建时从 `package.json` 注入。
2. 本次连接：串口为 `串口 <端口> · <波特率> <数据位><校验位><停止位>`，SSH 为 `SSH <用户名>@<主机>:<端口>`。这些是用户刚在表单里填的，不含凭据、私钥文件名和凭据引用。
3. 事实清单：每行 `[✓] <事实>`，只列本次确实成立的几项。v0.1 只有一项：会话记录已开启。SSH 的主机密钥状态不列：窗口不知道这次是首次连接、已记录还是已更新，只能写一句对三种情况都成立的话，而「已记录」对首次连接是错的；以后后端把结果随连接带给窗口，再加这一项。不成立的事实不列，也不写某某功能已禁用，避免让人误以为那是个功能。v0.1 没有模型端点和权限模式的设置，这两项随功能上线再加。

**边界。**

- 不含帮助链接。RL-13 不允许 Serux 向用户配置之外的地址发请求，MobaXterm 那种点击后联网的 website 链接不做。
- 不含凭据、凭据引用、私钥文件名、指纹（指纹已在 `HostKeyPrompt` 里确认过）。
- 横幅是本地渲染的字符，参与 xterm 的滚动、选中和复制。设备清屏或切到替代屏幕时它按 xterm 的既有规则消失，这是预期，它只是开场。
- 颜色走 ANSI 索引：框线 `--srx-term-ansi-4`，勾选 `--srx-term-ansi-2`，其余用前景色，不写死色值（RL-19）。
- 文字走 `t()`（RL-19）。产品名 `Mscape` 和 `Serux` 不翻译。

#### 3.1.4 自绘标题栏与窗口按钮（T37）

窗口去掉系统边框（`decorations: false`，ADR-0028），标题栏由前端画。顺序见 AC-42，对应 ADR-0036：logo、菜单、拖拽区、搜索、折叠按钮、设置、分隔线、最小化、最大化、关闭。

**窗口操作。** 最小化、最大化与还原、关闭、拖动、边缘缩放，都经 Tauri 窗口 API，capability 只加这几条：`core:window:allow-minimize`、`allow-toggle-maximize`、`allow-close`、`allow-start-dragging`、`allow-start-resize-dragging`，另加读取最大化状态的 `allow-is-maximized`，以及监听缩放事件所需的事件权限。不加 `set-*`、`create` 等写入类权限。这些是窗口自身的操作，不涉及 shell、fs、http（§4.14）。

**最大化按钮。** 窗口最大化后图标换成“还原”，`aria-label` 同步改变；状态来自窗口自己（缩放事件后重新读取），不在前端另存一份。

**拖拽区。** 菜单与搜索之间的空白区。双击切换最大化。按钮、菜单项、搜索不在拖拽区内，点它们不会拖动窗口。

**缩放命中区。** 四边各 4 px，四角各 8×8 px，鼠标按下后交给系统缩放（`startResizeDragging`）。最大化时不显示。

**菜单。** 项目按 §3.1.1，顺序固定。没有对应功能的项显示灰色、位置不变，且不响应点击。键位提示列在 T39 注册表上线后再显示：显示一个按下去没有反应的快捷键，比不显示更糟。v0.1 能用的项：新建会话、新建串口会话、新建 SSH 会话、设备管理、关闭标签、退出。其余随对应任务（T38 设置、T40 命令面板、T41 导出等）打开。

**搜索、折叠按钮、设置。** 位置按 AC-42 占住，对应功能（T40、设备栏、T38）未做之前为灰色，`title` 不写快捷键。

**窗口阴影。** ADR-0028 要求按主题的阴影，这需要透明窗口和外边距，会占用最小尺寸 720 内的宽度，也无法只靠测试证明。本任务不做，留待真实窗口里确认方案后单独追加。

**键盘。** 菜单栏按 ARIA `menubar`：左右键在菜单之间移动，上下键在项目之间移动，`Esc` 关闭并把焦点还给菜单标题，灰色项可聚焦但不可激活。

### 3.2 审批卡片

| 字段 | 内容 |
|---|---|
| 目标 | 设备名、连接名、控制台状态、控制台配置文件 |
| 通道 | SSH exec、SSH 终端、串口 |
| 内容 | 命令或按键原文，等宽显示，不可见字符转义显示 |
| 风险 | 风险等级、命中的分类条目 |
| 判定来源 | 当前模式、命中规则的层级与规则 ID |
| AI 说明 | 目的、预期影响，R2 另含回退方法 |
| 凭据 | 是否需要 Serux 代填凭据（只显示凭据引用名） |
| 操作 | 批准、编辑后批准、拒绝并附理由、不再询问（仅 R0/R1/U） |

行为：

- 编辑后批准时重新分类。风险等级升高时，卡片刷新并要求重新确认。
- 审批卡片没有超时自动批准。FAE 处理前一直等待，停止 AI 时被取消。
- R2 卡片需要先勾选"我已了解此操作的影响"再点批准，不响应快捷键。

### 3.3 写入权与接管

- 串口连接同一时刻只有一个写入者（ADR-0011）。AI 持有写入权时，终端顶部显示横幅"AI 正在执行：`<命令>`（已用时）[接管]"。此时 FAE 的按键不发往目标，前端提示按键未发送，不静默丢弃。
- 接管入口：横幅按钮、快捷键 `<TAKEOVER_HOTKEY>`。接管后写入权立即回到 FAE，运行中的 AI 动作按 §4.7.4 结束，Agent 循环暂停并收到"用户已接管"的工具结果。接管时可选择是否同时发送中断（Ctrl-C）。
- 串口上 FAE 已输入但未回车的内容存在时，AI 动作等待，审批卡片标注"终端有未提交的输入"。
- SSH 的 AI exec channel 与 FAE 的 PTY 互不占用写入权。只有 AI 选择 `channel: terminal` 时才需要 PTY 的写入权。

### 3.4 关键流程

流程 A，选中串口异常并问 AI：

1. FAE 在串口终端选中一段启动日志，点击"问 AI"。
2. 引用卡片出现在输入框上方，显示来源和大小。超过阈值时提示确认（F-CTX-04）。
3. 首次向 `cloud` 端点发送该设备数据时，弹出外发确认（F-LLM-04）。
4. AI 回复，引用原文的位置可点击跳回终端。
5. 失败分支：端点不可用时，引用保留在输入框，FAE 可重试或切换端点。

流程 B，AI 通过 SSH 诊断：

1. AI 调用 `run_command`，通道为 SSH exec。
2. 权限引擎判定。allow 时直接执行，ask 时显示审批卡片。
3. 执行中，动作卡片实时显示输出，时间线记录开始事件。
4. 结束后动作卡片显示状态、退出码、耗时，AI 收到结果继续分析。
5. 失败分支：断线时状态为 `unknown`，AI 收到的结果明确为"结果未知"（RL-09）。

流程 C，需要 sudo：

1. AI 提出以 `sudo` 开头的命令，风险下限为 R1，卡片标注需要 root 和凭据代填。
2. FAE 批准。SSH exec 下 Serux 改写为 `sudo -S -p '<SRX_SUDO_nonce>' -- <cmd>`，检测到提示标记后从凭据存储取口令写入 stdin。串口下检测 `sudo` 提示后代填或弹出安全输入框。
3. 认证失败时状态为 `failed`，原因 `auth_failed`，不重试（F-CRED-03）。

流程 D，执行中断或连接断开：

1. 连接断开时，所有运行中动作置为 `unknown`，Agent 收到"连接中断，结果未知"。
2. 界面显示连接状态和受影响的动作，FAE 选择重连、改用另一连接检查、或停止。
3. 重连后 AI 不得假定之前的动作已成功，需要重新读取状态。

流程 E，目标重启与串口登录：

1. AI 发起 `reboot`（R2），FAE 单独确认。
2. SSH 断开，相关动作按流程 D 处理。串口进入 `boot_log` 状态，AI 可读取启动日志。
3. AI 调用 `wait_for` 等待登录提示。出现后状态转为 `login_prompt`。
4. AI 调用 `login`，指定凭据引用。按模式判定后，Serux 代填用户名和口令，状态转为 `shell_idle`。
5. 失败分支：`wait_for` 超时，AI 收到超时结果和最近屏幕快照，可用 `request_user_action` 请 FAE 检查供电或线缆。

流程 F，停止与接管：

1. FAE 点击停止。模型流取消，待审批动作置为 `cancelled`。
2. 运行中的串口动作释放写入权。FAE 选择"停止并中断"时，Serux 发送控制台配置文件定义的中断序列。
3. AI 面板列出本轮已执行、未执行、结果未知的动作，并说明停止不撤销已执行操作。

流程 G，首次向云端发送：

1. 设备首次向 `cloud` 端点发送内容前，弹窗说明三件事：内容会离开本机，只遮盖凭据、密钥和令牌（域名、IP、端口、MAC 原样发送），可改用 `private` 端点。
2. FAE 确认"客户已同意"后发送，结果写入设备档案和审计。拒绝时不发送，内容保留在输入框。

### 3.5 动作状态

| 状态 | 含义 | 显示 |
|---|---|---|
| `proposed` | AI 已提出，尚未判定 | 灰 |
| `awaiting_approval` | 等待 FAE 审批 | 黄 |
| `denied` | 被模式或规则拒绝，未发送 | 灰 |
| `rejected` | FAE 拒绝，未发送 | 灰 |
| `queued` | 已批准，等待写入权或前一动作结束 | 灰 |
| `running` | 已发送，等待结束信号 | 蓝 |
| `succeeded` | 观察到结束信号且退出码为 0 | 绿 |
| `failed` | 观察到结束信号且退出码非 0，或认证失败 | 红 |
| `completed` | 观察到结束信号，但该控制台无法取得退出码 | 灰，注明"退出码不可得" |
| `timed_out` | 超时，未观察到结束信号 | 橙 |
| `cancelled` | 停止或接管时尚未发送任何字节 | 灰 |
| `unknown` | 已发送部分或全部字节，之后连接中断、被接管或应用重启，结果无法确认 | 橙 |

只有 `succeeded` 用绿色显示。回传给 AI 的状态字段使用同一枚举。

### 3.6 AI 面板

AI 面板是常驻侧边栏，自上而下分三块。

- **对话区**：AI 回复流式显示，不与设备输出混排（F-AI-03）。FAE 用 `@` 引用终端片段（§2.5），用 `/skill <name>` 让 AI 调用某个 Skill。Markdown 和代码块按 RL-15 的限制渲染。
- **输入框 + 模型选择器**：模型选择器挂在输入框左上角，随输入框一起滚动和聚焦。显示模型名与可用 Skill 数量（例：`qwen2.5-32b · 24`），点开弹出 Skill 来源开关。切换模型后下条消息立即使用新模型，上下文复用规则按 §4.9.3 处理。
- **任务时间线**：按发生时间展示当前任务下的事件，支持展开。
  - Skill 加载条目：Skill 名、来源目录、版本（取自 frontmatter）。
  - 动作卡片：按 §3.5 显示命令、风险等级、判定结果、执行状态、退出码、输出摘要，可展开看完整 I/O。
  - 引用卡片、`request_user_action` 条目：按 §3.2 显示，可跳到终端对应位置。
- **当前任务**：显示正在执行的 Skill 名、当前动作、风险等级、停止按钮（§4.7.5）。

时间线由 `serux-agent` 的事件流驱动（§4.13），不等待模型输出结束。会话重启、断线重连后，时间线从事件流重建。跨会话打开同一设备时时间线为空，历史查询在导出报告中进行（F-AUD-03）。

#### 3.6.1 流式显示

对话区的流式体验对标 Claude Code、Codex CLI：文字边出边显示，思考、工具调用、结果各成一块，随时可以停。下表每一行都能写成测试。

| 项 | 行为 | 来源 |
|---|---|---|
| 文字增量 | 模型每产出一段文本，对话区立即追加，不等整条回复。后端 `StreamEvent` 经 `tauri::ipc::Channel` 推给前端，与终端字节流同一机制（§4.14） | `serux-llm` |
| 刷新节奏 | 前端按帧合并增量，每帧最多更新一次对话区，避免长回复卡顿。终端字节不进 React state 的规则不变，AI 文本可以进 state，但按帧合并 | ADR-0013 |
| 思考块 | 模型的思考内容单独折叠成一块，默认折叠，显示“思考中”和已耗时。思考内容不参与权限判定（RL-04）。thinking 块按 §4.10.1 原样回传模型，界面是否显示内容不影响回传。端点不返回思考内容时，只显示“思考中” | §4.10.1 |
| 工具调用成块 | 模型开始调用工具时，对话区先出现一张动作卡片，状态为“生成中”，入参 JSON 边收边显示。入参收齐并通过本地 schema 校验后，卡片转为“待判定”，再按 §3.2 进入审批或执行。校验失败时卡片显示失败原因，并把 `is_error` 结果回传模型 | §4.9.2、§4.10.1 |
| Markdown | 流式过程中按已收到的内容渲染，未闭合的代码块、列表在下一段到达前保持原样显示，不闪烁、不整段重排。禁用原始 HTML，链接不自动打开（RL-15） | §4.14 |
| 自动滚动 | 对话区在底部时跟随新内容。FAE 向上滚动后停止跟随，右下出现“回到最新”，点击恢复 | 前端 |
| 停止 | 停止按钮和 `Esc`（`ai.stop`，ADR-0032，AI 上线时注册）立即取消模型流，不等待当前增量处理完。已收到的文字保留并标记“已中断”。停止不依赖模型响应（RL-05、§4.7.5） | F-AI-05 |
| 中途出错 | 流中途断开或收到错误时，已显示的文字保留，末尾显示原因和“重试”。已完成的工具调用不重放。重试按 §4.10.1 的退避规则，不自动重发会产生设备动作的调用 | §4.10.1 |
| 用量与耗时 | 每轮结束显示耗时和用量，端点不返回用量时不显示，不估算 | `StreamEvent` |

与这两个工具有两点不同：

- Claude Code、Codex 的工具在本机执行，等待只来自模型。Serux 的动作要经串口或 SSH 到目标设备，R1 以上还要人工审批，一轮里会多出“等待审批”和“等待设备输出”两种停顿。界面把这两种状态单独标出，不显示成“模型还在想”。
- 国内云模型和私有部署走 OpenAI 兼容适配器（§4.10.2），不一定提供增量的工具参数和思考块。这类端点保留文字增量，动作卡片在整条参数收齐后才出现，不显示思考块。F-LLM-03 只规定了工具调用能力的探测，流式增量和思考块的探测方式在 v0.2 实现 `serux-llm` 时补入本节。

验收：AC-63（新增，v0.2 起）。用 `MockProvider` 回放一段含文字、思考、两次工具调用、中途断开的 SSE 录制，断言对话区按上表顺序出现各块，取消后无新增内容，重试后不重复已完成的动作。

### 3.7 欢迎页与工具条

欢迎页在首次启动或所有会话关闭后显示。它不是模态，也不是仪表盘，不显示设备状态、告警和统计。工具条常驻在标题栏下方，欢迎页和主界面都有。决策见 ADR-0035。

| 区域 | 内容 | v0.1 |
|---|---|---|
| 顶部 | logo、版本、一句话定位 | 有 |
| 快速入口 | 新建串口会话、新建 SSH 会话、打开本机终端、恢复上次会话（显示上次的设备名、连接和时间） | 三块，没有"打开本机终端" |
| 最近会话 | 最多 5 条，带连接类型彩标（COM 蓝、SSH 绿、PWSH 紫）和最后使用时间，点击直接打开。与排障手册并列，占左侧 2/5 | 只有 COM、SSH |
| 排障手册 | 与最近会话并列，占右侧 3/5，两块等高，按现象查排查流程，见 §3.9 | v0.1 灰色，显示“AI 上线后可用” |
| 底栏 | 当前权限模式、模型端点、Skill 根路径、"启动时跳过本页" | 只有"启动时跳过本页" |

关闭最后一个会话标签后回到欢迎页。在欢迎页新建会话后，欢迎页被三栏工作区替换。

工具条按钮从左到右：

| 按钮 | 作用 | 命令 | v0.1 |
|---|---|---|---|
| 新建会话 | 选择会话类型：串口、SSH（本机终端上线后加入） | `session.new` | 有 |
| 设备 | 设备档案列表、新建和编辑设备、管理客户标签库 | `device.manager` | 有 |

"设备"是长期保存的档案（名称、型号、客户标签、连接参数）。"会话"是对某台设备的一次连接，加上它落盘的记录。会话的入口是欢迎页的最近会话和命令面板，不单设会话管理器。

以下能力不放进工具条，需求出现时再加：

- 分屏、同步输入（向多个终端广播同一条命令）：同步输入与 RL-02（R2 每次单独确认）冲突，面向批量运维而不是单板调试。
- 快捷宏：把常用命令存成可一键发送的条目。原"录制"按钮的用途改为此项，尚未设计，进入 ROADMAP 候选。会话记录常开（RL-16），不需要"录制"开关。
- 导出会话目录和文本日志：放在菜单栏"文件"和命令面板（`bundle.io`），v0.1 只有导出。
- Skill 管理：属于设置里的"Skill 设置"，v0.1 没有。
- AI 侧栏开关：AI 上线后以窗口右侧的入口出现，v0.1 没有。

欢迎页不放说明性文字：入口卡片只有图标和名称，列表只有名称和时间。需要一句话才能看懂的入口，要改入口，不是补一句话。

响应式：窗口宽度小于 1200 时隐藏文字标签，只留 22×22 图标。窗口最小宽度 720（ADR-0028）。

#### 3.7.1 同一设备已有串口连接时

F-SER-10 限制一台设备同一时刻只有一个 `connected` 的串口。这条规则是用户不容易猜到的，所以提示要在用户填写表单之前出现，而不是点“打开串口”之后。

| 项 | 行为 |
|---|---|
| 触发 | 新建串口会话对话框里，所选设备已有一个不是 `disconnected`、也不是 `error` 的串口连接。切换设备时随之出现或消失 |
| 位置 | 对话框内容区最上方，在“连接”分组之前，橙色左边线的提示条，`role="status"` |
| 标题 | 这台设备的串口已在使用 |
| 说明 | 一句话：`<连接名>`（如 `n60-a1d1-com`）正在连接，请先断开连接。“为什么只能一个”不写，规则本身已经由置灰的按钮和这句话说明了 |
| 出路 | 提示条右侧有“断开 `<连接名>`”按钮，只有用户点击才断开。断开完成后提示条自行消失，“打开串口”恢复可点 |
| 打开按钮 | 提示条存在时“打开串口”置灰，不可点击，Enter 提交也不生效 |
| 不做的 | 不自动断开，不弹确认框，不允许“仍然打开”。串口同一时刻只能被一个连接独占，强行打开只会失败 |
| 后端兜底 | 前端判断和后端 `SessionError::SerialAlreadyOpen` 之间有时间差（另一个窗口刚打开了同一设备的串口）。后端拒绝时，对话框显示同样的说明文字，不显示后端的内部错误文本 |

原型见图 5。



### 3.8 统计看板

状态：设计稿，随统计功能进入 v0.2 之后的版本（ADR-0041）。v0.1 不实现，菜单项灰色。原型见图 8。

**用途。** 客户标签、型号和软件版本从 v0.1 起录入。看板用它们回答“这个月哪类问题最多，集中在哪个客户或哪个版本”。没有这个入口，这三个字段只增加录入负担。

**入口。** 菜单栏“工具 → 统计看板…”和命令面板，不放工具条，因为它是月度回看，不是排障中的高频动作。

**内容，按读者要回答的问题排序。**

1. 顶部筛选：月份（默认当月，可翻到历史月份）、客户标签、型号、软件版本。筛选作用于下面所有图表。
2. 四个数字：本月问题数、涉及客户数、涉及型号数、平均每个问题的对话数，附较上月变化。
3. 问题类型：按数量从多到少排列的横向条形，每个类型一个固定的颜色。回答“本月主要是什么问题”。
4. 每周问题数：折线，回答“是否在恶化”。
5. 客户 × 问题类型：纵向堆叠柱，横轴是客户（名字倾斜显示），纵轴是问题数，每根柱按问题类型分段，颜色与第 3 项一致。柱顶写总数和“个”，足够高的段内写该类型占这个客户的百分比，较矮的段不写，数量在悬浮提示里。回答“哪个客户集中在哪类问题”。客户多时按问题数从多到少排。
6. AI 质量：回答有效率、点踩率、建议采纳率（采纳率按 R0、R1、R2 分列）。对应 PRD 的 M1、M2，放在页面底部，因为它回答“AI 好不好用”，不回答“问题是什么”。
7. 导出 CSV。文件发给谁由 FAE 决定，页脚常驻“数据只在本机，不外发”。

**不写说明句。** 卡片只有标题和数据，不写“这张图表示什么”的说明。读者需要靠说明才看懂，说明图表或交互要重新设计，不是补一句话。标题、分类名、坐标轴和图例就是全部的文字。条目只有名称、来源和概况，不写描述行。统计看板底部也不放“数据只在本机”这类声明，数据边界由下一条保证，不靠一句话告诉用户。

**数据边界。** 只显示 `<SERUX_HOME>/stats/YYYY-MM.json` 里的计数和标签 `id`，不含设备输出、命令、凭据、IP、主机名、序列号（ADR-0041）。看板不新增网络请求（RL-13、RL-24）。

**状态与降级。**

| 情况 | 显示 |
|---|---|
| 当月没有数据 | 空状态：说明数据来自被标记的问题，并给出“怎么标记”的一句话。不显示全零的图表 |
| 某筛选组合无结果 | 图表区显示“没有符合条件的问题”，筛选条保留，方便改条件 |
| 统计文件损坏 | 该月显示“这个月的统计文件无法读取”，其余月份正常，不删除、不改写原文件 |
| 问题类型尚未被标记 | v0.2 之前没有 AI 提取，问题类型由 FAE 手动标记；未标记的计入“未分类”，不猜测 |

**可访问性。** 条形、折线点和堆叠柱都直接显示数字，放不下的靠悬浮提示和表格视图，颜色只是辅助。同一个问题类型在三处用同一个颜色，色板按固定顺序取，经 dataviz 校验脚本验证（相邻色的色觉缺陷分离度不低于 8，浅色主题下三种颜色对比度不足 3:1，由直接标注和表格视图补偿）。两个主题下，图表内文字与底色的对比度不低于 4.5:1。每张图可切换为表格视图。

**不在本节范围。** 飞书、远程知识库共享、记忆与 RAG 检索、云端看板都要联网或外发，各自先写新 ADR，见 ROADMAP 候选。

### 3.9 排障手册

状态：设计稿，随 AI 排查（v0.2）上线。v0.1 欢迎页上的区块灰色，显示“AI 上线后可用”，不放没有功能的入口以外的东西。原型见图 2。

**名字。** 叫“排障手册”。“知识库”太宽，读者会期待能搜到任何资料；“案例库”偏历史记录，对不上“可执行的流程”；“排障库”像仓库，不像一本拿来就翻的东西。FAE 熟悉“手册”这个词，意思就是“按现象查流程”。

**里面是什么。** 一本手册对应一个排查 Skill（§4.9.5）：一组步骤，AI 可以照着做，FAE 也可以照着手动做。平台知识包（§4.9.4）里的已知问题作为手册的背景材料链接过来，不单独成条目。

**怎么组织。** 按现象分类，不按来源目录分类。FAE 看到的是“网络连通”“启动失败”，不是 `~/.claude/skills/`。分类与统计看板（§3.8）的问题类型使用同一套词，两边之后可以互相跳转。

| 区域 | 内容 |
|---|---|
| 搜索 | 一行输入框，占位文字“搜索手册”。按 Skill 的 `name`、`description` 匹配 |
| 分类 | 一排胶囊：全部、网络连通、启动失败、驱动 / 内核、存储、电源 / 复位、其他，每个带数量。选中一个只显示该类 |
| 条目 | 每条三行：名称、一句话说明、来源和概况。来源是“内置”“团队”“我的”三种。概况写步骤数和是否只读，例如“6 步 · 只读”“7 步 · 含一步需确认” |
| 打开 | 点击条目进入详情：完整步骤、适用平台、每一步会发送什么命令和风险等级。详情页有“让 AI 照着排查”和“复制步骤”两个动作 |

**为什么要写“只读”和“含一步需确认”。** FAE 在客户现场选一本手册之前，最想知道的是它会不会动设备。概况里直接给出，和审批卡片（§3.2）的风险等级对应，不需要点进去才知道。

**来源。** 三种来源对应 §4.9.5 的目录：内置是 Serux 自带的 `knowledge/skills/`，团队是组织目录，我的是用户目录和“保存为 Skill”（ADR-0016）产生的内容。这里只是浏览：哪些来源生效仍由模型的 Skill Set 决定（ADR-0017）。

**与 ADR-0017 的关系。** ADR-0017 否决的是“用一个独立抽屉配置哪些 Skill 来源生效”，因为那样会与模型选择不自洽。排障手册只浏览，不配置，不改变 Skill Set，所以不冲突。浏览列表按当前设备的平台标签过滤，与 Skill Set 的 `platforms_match_device` 一致。

**状态与降级。**

| 情况 | 显示 |
|---|---|
| v0.1，没有 AI | 区块灰色，不可点击，标注“AI 上线后可用” |
| 没有任何手册 | 空状态：说明手册从哪里来（内置、团队目录、保存为 Skill），不显示空列表 |
| 某分类没有手册 | 该胶囊显示数量 0 并置灰 |
| 搜索无结果 | 显示“没有匹配的手册”，并给出“换个说法，或看全部手册”的一句话 |
| 某本手册的 `SKILL.md` 无法解析 | 该条显示“这本手册无法读取”，其余条目正常，不删除、不改写文件 |

**不在本节范围。** 远程知识库共享、记忆与检索增强（RAG）、跨 FAE 复用都要联网或外发，见 ROADMAP 候选，各自先写新 ADR。

## 4. 架构

### 4.1 系统边界与信任边界

```text
图例：-> 进程内调用    => 跨信任边界

FAE 电脑
  [T2] WebView：React UI + xterm.js（显示不可信内容，不持有凭据）
    => Tauri IPC（只开放 Serux 自己的命令）=> [T1]
  [T1] Rust 核心
    serux-app -> serux-agent -> serux-llm => HTTPS，仅脱敏后内容 => [T4] 模型端点（cloud / private）
    serux-agent -> 工具调用 -> serux-policy（判定）-> serux-console（执行引擎、写入权）
    用户输入（来自 T2）-> serux-console（写入权检查）
    serux-console -> serux-transport => 串口 / SSH => [T3] 目标设备（客户设备）
    serux-store：配置、会话记录、审计（本地磁盘）
    系统凭据存储：口令、私钥口令、API key
```

文字说明：

- T1 Rust 核心是唯一的决策者。权限判定、写入权、凭据使用、脱敏都在 T1 完成。
- T2 WebView 负责显示和收集输入。它显示设备输出和模型输出，这两类内容都不可信。T2 不能直接访问连接、凭据或文件系统，只能调用 T1 开放的 IPC 命令（§4.14）。
- T3 目标设备是客户设备。它的输出是不可信数据，可能含有控制序列、乱码，或诱导 AI 的文本（prompt injection）。
- T4 模型端点是外部服务，只接收脱敏后的内容。它返回的内容是不可信建议，不参与权限判定（RL-04）。
- T1' 本机数据平面是 T1 的子平面，由 `host_probe` 统一出口。只允许结构化查询，不执行任意命令。读白名单外的路径被拒（RL-18）。

数据分类：

| 类别 | 内容 | 允许的流向 |
|---|---|---|
| C1 凭据 | 口令、私钥、API key | 系统凭据存储 → T1 → 目标设备（代填）或模型端点（API key 请求头）。不进日志、审计、模型上下文、前端 |
| C2 设备数据 | 终端输出、命令结果、文件内容 | 本地存储。经脱敏和外发确认后可发往 T4 |
| C3 配置与审计 | 设备档案、规则、审计事件 | 本地存储。导出由 FAE 发起 |
| C4 模型输出 | AI 回复、工具调用 | 显示、经判定后转为 AI 动作。不作为权限依据 |
| C5 本机数据 | `host_probe` 返回的本机信息 | 凭据脱敏后可发往 T4。白名单外路径不读（RL-18） |

### 4.2 模块划分

Cargo workspace，按 crate 划分职责：

| crate | 职责 | 允许的 workspace 内依赖 |
|---|---|---|
| `serux-types` | 共享领域类型：ID、连接配置、动作、状态枚举、审计事件 | 无 |
| `serux-network` | 联网出口：`check(target)`、白名单、`disabled`/`limited`/`full` 模式（§4.18） | types |
| `serux-transport` | 串口和 SSH 字节流、连接生命周期、SSH exec channel | types、network |
| `serux-term` | 无头终端模型、行日志、ANSI 剥离、搜索 | types |
| `serux-policy` | 风险分类、规则加载与匹配、模式判定。纯函数，无 I/O | types |
| `serux-console` | 控制台配置文件、状态机、命令执行引擎、写入权 | types、transport、term、policy |
| `serux-llm` | 模型端点适配器（Anthropic、OpenAI 兼容）、SSE 解析 | types、network |
| `serux-agent` | Agent 循环、工具定义、上下文组装、脱敏、知识包、排查 Skill | types、llm、console、term、store |
| `serux-store` | 配置、设备档案、规则文件、会话记录、审计、凭据存储封装 | types |
| `serux-app`（目录 `src-tauri/`） | Tauri 命令与事件、装配。不含业务逻辑 | 全部 |

依赖方向约束由 CI 脚本基于 `cargo metadata` 检查：

- `serux-policy` 不依赖任何有 I/O 的 crate。
- `serux-transport`、`serux-term` 不依赖 `serux-agent`、`serux-llm`、`serux-policy`（RL-06）。
- `serux-llm` 不依赖 `serux-console`、`serux-transport`。
- `serux-network` 只依赖 `serux-types`。v0.1 中只有 `serux-transport`（SSH）持有网络连接代码，建立连接前调用 `serux-network::check`（RL-24）。其余 crate 不依赖网络库。

### 4.3 数据流

设备输出：

1. `serux-transport` 读到字节，附主机时间戳，形成 `RxChunk`。
2. 分发给四个消费者：会话记录写入器（`serux-store`）、无头终端模型（`serux-term`）、控制台状态机和执行引擎（`serux-console`）、前端字节流通道（xterm.js）。
3. 读循环不等待任何消费者。前端通道有界，满时合并后批量发送。会话记录队列满时写入"缺口"记录并报警（§4.15）。

用户输入：

1. xterm.js `onData` → IPC `terminal_input(connection_id, bytes)`。
2. `serux-console` 检查写入权（§4.7.4），持有者为用户时写入 `serux-transport`。
3. 发送记录写入会话记录。标记为凭据的字节只记一条 `secret_redacted` 记录，不记内容和长度。

AI 动作：

1. `serux-llm` 流式返回工具调用。`serux-agent` 按 schema 校验入参，失败时回传 `is_error` 工具结果。
2. `serux-agent` 构造 `AiAction`，交给 `serux-policy` 分类并判定。
3. allow：`serux-policy` 签发 `Approved<AiAction>`。ask：生成待审批项，前端显示卡片，FAE 批准后 `serux-app` 携带一次性审批 nonce 调用 `serux-policy` 换取 `Approved<AiAction>`。deny：回传拒绝原因。
4. 写入审计事件 `action.approved` 成功后，`serux-console` 执行 `Approved<AiAction>`（RL-10）。
5. 执行引擎判定结束，生成 `ActionResult`，写审计，经脱敏后作为工具结果回传模型。

### 4.4 连接层

`serux-transport` 对串口和 SSH 提供统一的字节流接口：

```rust
// DESIGN.md §4.4: one byte-link abstraction for serial and SSH terminals.
pub trait ByteLink: Send + Sync {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError>;
    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<RxChunk>;
    fn state(&self) -> LinkState;
}

pub enum WriteBytes {
    Plain(Vec<u8>),
    // Logged as `secret_redacted`; never stored or echoed to the UI.
    Secret(zeroize::Zeroizing<Vec<u8>>),
}
```

串口：

- 使用 `serialport` crate（ADR-0001）。每个打开的端口一个阻塞读线程，经 channel 桥接到 tokio。
- 热插拔：每 `<HOTPLUG_POLL_MS>` 毫秒枚举一次，按 F-DEV-04 的 USB 标识匹配。重新打开会换掉底层 `SerialLink`，所以屏幕流和会话记录订阅的是连接自己的 `SwitchLink`：它在用户关闭连接之前一直是 `Open`，内部链路被替换时两个订阅者都不用重启。端口不在时写入失败，不排队，避免用户看不到的板子上执行一条过时的命令。旧链路读到的最后一批字节在切换前转发完。
- DTR、RTS：打开后立即按配置设置。部分系统或驱动在打开端口时会先拉高 DTR，可能复位以 DTR 接复位脚的目标。各平台和常见 USB 转串口芯片（FTDI、CP210x、CH340）的实际行为待 HIL 验证（P-13）。

SSH：

- 使用 `russh`（ADR-0008）。每个 SSH 连接一条 TCP 连接，FAE 终端用 PTY channel，AI 命令用 exec channel。
- 主机密钥记录在 `<SERUX_HOME>/known_hosts`（OpenSSH 格式），可只读导入 `~/.ssh/known_hosts`，导入的文件 Serux 不写。
- 主机密钥校验在密钥交换阶段完成，早于任何认证请求（F-SSH-02、AC-11）。三种结果：记录存在且匹配，直接继续；该主机没有记录，询问 FAE，指纹用 SHA-256 的 `SHA256:` 格式，与 `ssh-keygen -l` 一致；该主机有记录但都不匹配（含密钥类型不同），视为变化，阻止连接并同时显示新旧指纹，FAE 显式选择信任后才继续（RL-07）。
- 询问期间不设超时，也不发送任何东西。FAE 拒绝时返回 `HostKeyRejected`（未知主机）或 `HostKeyChanged`（密钥变化），不记录该密钥。FAE 信任变化后的密钥时，先删除该主机在 Serux 自己文件里的旧条目再写入新的，导入文件里的旧条目保持不动。
- `known_hosts` 文件无法读取或某行无法解析时，按失败处理并返回 `InvalidSetting`，不当作“没有记录”，避免损坏的文件让校验被绕过。
- `SshSettings::new` 必须传入 `HostKeys`，没有跳过校验的构造方式。证书形式的主机密钥 v0.1 不支持。
- 认证方式（F-SSH-01）：密码、公钥、keyboard-interactive，每个连接只选一种，只试一次。被拒绝时返回 `auth_failed`，不换方法、不换凭据、不重试（F-CRED-03）。
- 公钥：Ed25519、ECDSA、RSA，OpenSSH 格式。RSA 的哈希算法由服务器支持的最强一种决定。私钥加密但没有口令、或口令错误、或密钥无法解析时，在发起连接之前返回 `InvalidSetting`，服务器看不到这次尝试，错误文本不含密钥内容。
- keyboard-interactive：第一轮的所有提示都用同一个密码作答。服务器再发第二轮非空提示时不作答，按失败处理，因为 v0.1 没有第二因素的输入。
- 密码、私钥口令以 `WriteBytes::Secret` 传入，`Debug` 不输出内容也不输出长度（RL-03）。`russh` 的接口只收 `String`，库内部会有一份短时副本，Serux 不记录、不保留。
- keepalive（F-SSH-05）：服务器沉默时每 15 秒探测一次，连续 3 次无应答后关闭连接，链路转 `disconnected`，最长约 60 秒发现。间隔和次数都不能为零，`SshKeepalive::try_new` 拒绝零值。干净断开（服务器发 disconnect）和沉默（拔线，TCP 仍在）都会被发现，只有 keepalive 能发现后一种。
- SSH 链路不自动重连。重连要重发凭据，设备重启后主机密钥也可能变化，所以由 FAE 手动触发，再次调用 `SshLink::connect`，重新完成主机密钥校验。旧链路保持 `Closed`，不被复用。指纹变化时重连被阻止，且不发送任何认证信息（AC-59、RL-07）。
- 链路状态用 `ConnectionStatus`（`serux-types`）：`disconnected`、`connecting`、`connected`、`reconnecting`、`error`。SSH 只会是 `connected` 或 `disconnected`，不会是 `reconnecting`。`SshLink::status_reason` 给出界面和 `connection.state` 事件用的断线原因，不含凭据、用户名和主机密钥。
- 转发限制（F-SSH-06）：Serux 只请求一个带 PTY 和 shell 的 session 通道。`russh` 默认接受服务器主动打开的所有通道类型，这会让远端经 agent、X11、`forwarded-tcpip` 或 `direct-tcpip` 触及 FAE 的 ssh-agent 密钥或内网。因此 agent、X11、forwarded 和 direct 的 tcpip 与 streamlocal、以及服务器反向打开的 session，共 7 种通道一律回复 `AdministrativelyProhibited`，连接和 shell 不受影响。库不认识的通道类型默认拒绝。ProxyJump 保留配置项，v0.1 不实现、不测试（P-06）。
- 私钥从文件读取（OpenSSH 格式），口令存系统凭据存储（T32 实现）。

### 4.5 终端模型

- 前端 xterm.js 负责显示，FAE 看到的画面以它为准。
- 后端无头终端模型（ADR-0009）接收同一份字节，提供三项能力：屏幕快照（AI 的"看屏幕"）、备用屏幕检测（判定全屏程序）、光标所在行（辅助提示符判定）。
- 行日志：去除 ANSI 转义序列，处理 `\r` 覆盖（进度条只保留最终行），每行记录时间戳和在会话记录中的字节偏移，用于"跳回原文"。
- 编码：默认 UTF-8，可按连接切换 GBK 等，用 `encoding_rs` 有损解码。原始字节不变。
- 尺寸：后端模型的行列数随前端 resize 同步。

### 4.6 控制台配置文件与状态机

#### 4.6.1 配置文件格式

控制台配置文件是 TOML 数据文件，不含代码（ADR-0006）。示例为 Linux shell 的片段：

```toml
schema_version = 1
id = "linux-posix"
kind = "linux_shell"            # linux_shell | bootloader | uefi_shell | mcu_shell
display_name = "Linux shell (POSIX)"
line_ending = "\r"
char_delay_ms = 0
prompt_patterns = ['[$#] $']
credential_prompts = [
  { kind = "login_user", pattern = 'login: $' },
  { kind = "password", pattern = '(?i)password[^:\n]*: $' },
  { kind = "sudo_password", pattern = '\[sudo\] password for [^:]+: $' },
]
pager_patterns = ['--More--', '\(END\)']
interrupt = "\u0003"

[completion]
strategy = "sentinel"    # sentinel | prompt | quiet
# {cmd}: approved command. {nonce}: per-action random hex.
template = " printf '\\n__SRX_B_%s__\\n' {nonce}; {cmd}; printf '\\n__SRX_E_%s_%d__\\n' {nonce} $?"
begin_pattern = '__SRX_B_{nonce}__'
end_pattern = '__SRX_E_{nonce}_(\d+)__'
fallback = "prompt"
quiet_ms = 1500

[[classify]]
risk = "R0"
commands = ["dmesg", "uname", "uptime", "free", "df", "lsmod", "lsusb", "lspci", "ip addr", "journalctl"]

[[classify]]
risk = "R1"
flags_of = "journalctl"
flags = ["--vacuum-size", "--vacuum-time", "--rotate", "--flush"]
```

字段约束：

- 正则在加载时编译，失败则整个文件被拒绝，内置版本继续生效。
- `classify` 条目：`commands` 按 argv 前缀匹配。`flags_of` 加 `flags` 表示该命令带任一所列参数时取此等级。
- `classify` 只能把风险调高，不能把内置分类调低（RL-14）。
- 内置配置文件随程序发布（编译进二进制）。FAE 自定义文件放在 `<CONFIG_DIR>/profiles/`，按 `id` 覆盖内置文件中允许覆盖的字段。

内置配置文件清单：

| id | kind | 结束判定 | 退出码 |
|---|---|---|---|
| `linux-posix` | linux_shell | sentinel，兜底 prompt | 可得 |
| `u-boot` | bootloader | prompt + quiet | 不可得（`$?` 支持情况待验证） |
| `uefi-shell` | uefi_shell | prompt + quiet | 不可得（`%lasterror%` 待验证） |
| `nuttx-nsh` | mcu_shell | prompt + quiet | 不可得 |
| `rt-thread-msh` | mcu_shell | prompt + quiet | 不可得 |
| `zephyr-shell` | mcu_shell | prompt + quiet | 不可得 |
| `generic-mcu` | mcu_shell | prompt（由 FAE 配置提示符）+ quiet | 不可得 |

首批 MCU 控制台类型以客户实际使用为准（P-07）。各提示符特征、Bootloader 的字符间延时初值待 HIL 验证。

#### 4.6.2 配置文件选择

- 设备档案为每条连接列出候选配置文件，例如 Thor 串口：`uefi-shell`、`linux-posix`。
- 状态机用候选文件的特征匹配输出。匹配结果唯一时自动切换，有歧义时状态为 `unknown`，提示 FAE 选择。
- FAE 可以锁定当前控制台类型，锁定后状态机不再自动切换配置文件。

#### 4.6.3 状态机

| 状态 | 判定依据 | AI 可用动作 |
|---|---|---|
| `unknown` | 初始状态，或在 `<STATE_TIMEOUT_MS>` 内无特征匹配 | 读取。`send_keys` 回车探测（R1） |
| `boot_log` | 持续输出且匹配启动特征（内核时间戳 `[    0.000000]`、Bootloader 横幅等） | 读取、`wait_for`。`send_keys` 中断自动启动（R1） |
| `bootloader_idle` | 匹配 bootloader 类配置文件的提示符 | `run_command` |
| `uefi_shell_idle` | 匹配 UEFI Shell 提示符 | `run_command` |
| `fullscreen_tui` | 备用屏幕激活，或匹配菜单特征（含 UEFI 设置菜单） | 读屏幕快照。`send_keys` 按 U 处理 |
| `login_prompt` | 匹配 `login_user` | `login`（R1） |
| `credential_prompt` | 匹配口令提示 | 无。只有 Serux 代填或 FAE 输入 |
| `shell_idle` | 匹配 shell 提示符，且无未提交的用户输入 | `run_command` |
| `shell_dirty` | FAE 已输入未回车的内容 | 无，等待 |
| `pager` | 匹配分页器特征 | `send_keys` 发送 `q`（R0） |
| `busy` | 命令执行中（AI 或 FAE） | 读取。`send_keys` 发送中断（R1） |
| `mcu_idle` | 匹配 MCU 配置文件的提示符 | `run_command` |

状态由输出特征和计时器驱动。`run_command` 只在 `*_idle` 状态下被受理，其他状态返回带当前状态的拒绝结果。SSH exec channel 不经过状态机。

### 4.7 命令执行引擎

#### 4.7.1 SSH exec

- 每个动作打开一个 exec channel，不分配 PTY。stdout、stderr 分别收集，记录退出码和耗时。
- 超时：默认 `<EXEC_TIMEOUT_S>` 秒，AI 可在 `<EXEC_TIMEOUT_MAX_S>` 以内指定。超时后关闭 channel，状态为 `timed_out`，结果注明"远端进程可能仍在运行"。不自动包装 `timeout` 命令。
- sudo：判定通过后改写为 `sudo -S -p '<SRX_SUDO_nonce>' -- <cmd>`，在 stderr 出现提示标记时写入口令（`WriteBytes::Secret`）。改写后的命令（不含口令）记入审计。
- exec channel 与 FAE 的 PTY 是不同的远端会话，工作目录和环境变量不共享。系统提示词告知 AI 这一点。

#### 4.7.2 串口哨兵

适用于 `strategy = "sentinel"` 的控制台（ADR-0007）。

1. 前置条件：状态为 `shell_idle`，AI 已取得写入权，命令通过单行校验。
2. 单行校验：不含 `\r`、`\n`、除 Tab 外的控制字符。不含未加引号的 `#` 注释、行尾 `&`、行尾 `\`。不含 heredoc。长度不超过 `<MAX_SERIAL_CMD_BYTES>`。不通过时拒绝并告知 AI 原因。
3. 发送：按模板拼出 `printf 起始哨兵; <cmd>; printf 结束哨兵 $?`，按配置文件的延时发送，末尾加 `line_ending`。模板以空格开头，在默认 `HISTCONTROL=ignoreboth` 的 bash 中不写入历史（P-14）。
4. 界定输出：起始哨兵展开后的文本只出现在输出里，回显的命令行中是 `%s` 占位，不会误匹配。起止哨兵之间的内容即命令输出，与回显行折行无关。
5. 退出码：从结束哨兵取得。管道命令的退出码是最后一段的退出码。
6. 内核消息交错：执行窗口内匹配 `^\[\s*\d+\.\d+\]` 的行保留在输出中，并在结果里标注为"可能是内核异步输出"。
7. 归属：执行窗口为发送起点到结束哨兵出现，窗口内的输出归属该动作，窗口外为设备主动输出（F-SER-07）。
8. 超时：发送一次配置文件定义的中断序列，等待 `<INTERRUPT_GRACE_MS>`。回到提示符时状态为 `timed_out`。仍未回到提示符时连接状态置为 `unknown`，写入权交还 FAE 并提示。
9. 副作用：命令以修改后的形式出现在目标 shell 中。审计同时记录 AI 原始命令和实际发送的字节。

#### 4.7.3 提示符与静默判定

适用于 Bootloader、UEFI Shell、MCU 控制台。

- 发送命令后，满足两个条件即判定结束：发送后至少出现一个换行再匹配到提示符。之后 `quiet_ms` 毫秒内无新输出。
- 退出码不可得，结束时状态为 `completed`。
- 超时：配置文件定义了中断序列时发送一次，否则直接置为 `unknown`。

#### 4.7.4 写入权

每条连接一个写入权，持有者为 `User`、`AiAction(id)`、`System(reason)` 之一（ADR-0011）。

- 默认持有者是 `User`。持有者不是 `User` 时，FAE 按键不发送，前端收到 `input_rejected` 事件。
- AI 动作取得写入权的条件：持有者为 `User`。控制台状态为 `*_idle`。最近 `<USER_IDLE_MS>` 毫秒内 FAE 没有按键。
- 动作结束、超时、取消时释放写入权。
- 接管：`takeover(connection_id)` 立即把持有者设为 `User`。运行中动作若尚未发送字节则为 `cancelled`，否则除非已观察到结束信号，一律为 `unknown`。接管在 `serux-console` 内完成，不等待 Agent 循环或模型响应（RL-05）。

#### 4.7.5 停止

- 取消模型流，待审批动作置为 `cancelled`。
- 运行中的动作释放写入权。FAE 选择"停止并中断"时，`System(stop)` 持有写入权并发送中断序列，随后交还 FAE。
- Agent 循环生成本轮动作清单（已执行、未执行、结果未知），显示在 AI 面板并写入审计。

### 4.8 权限引擎

设计参考 Claude Code 的权限模式与 allow/ask/deny 规则，以及 Codex CLI 的审批策略与沙箱分级。区别：目标设备上没有 Serux 可控的沙箱，所以用风险分类代替沙箱分级，并且不提供全部放行的模式（ADR-0005）。

#### 4.8.1 权限模式

| 模式 | 行为 | 默认可用性 |
|---|---|---|
| `observe` | AI 工具调用全部被拒绝（RL-02、AC-07）。AI 把建议命令显示在侧栏，命令旁有"执行"按钮；FAE 点击后由用户身份发送到串口或 SSH，走命令执行引擎、按正常风险等级判定、写入审计 `actor=user`。按钮不改变模式，不能被 AI 代点 | 可设为设备默认 |
| `ask` | R0 自动执行，R1、U 询问，R2 单独确认，R3 拒绝。规则可调整 R0、R1、U 的结果 | 可设为设备默认 |
| `auto` | R0、R1 自动执行，U 询问，R2 单独确认，R3 拒绝 | 只对当前会话有效，重连后回到 `ask`。组织策略可禁用 |

模式切换写入审计，并以会话中追加的系统消息告知 AI（§4.10.1），不修改系统提示词，不增减工具。

#### 4.8.2 风险等级

| 等级 | 定义 | Linux 示例 | Bootloader / UEFI / MCU 示例 |
|---|---|---|---|
| R0 只读 | 不改变目标的持久状态和运行状态 | `dmesg`、`cat /proc/cpuinfo`、`journalctl -b --no-pager`、`ip addr` | U-Boot `printenv`、`version`。UEFI `map`、`ver`。MCU `help` |
| R1 可恢复变更 | 改变运行状态，可以撤回，不影响启动和当前连接 | `systemctl restart <svc>`、`modprobe`、写 `/tmp`、Ctrl-C、登录 | U-Boot `setenv`（未保存）、中断自动启动 |
| R2 高风险 | 持久修改。可能断开连接或导致无法启动。可能驱动执行器。影响面无法限定 | `reboot`、`dd of=/dev/*`、`mkfs*`、`rm -r`、`apt install`、改 `/boot` `/etc` 网络配置、写 `/sys/class/gpio` `/sys/class/pwm`、`cansend`、`i2cset`、管道进入 shell 解释器 | U-Boot `saveenv`、`mmc write`、`sf erase`、`reset`、`run`。UEFI `bcfg boot add`、`setvar`。切换 DTR/RTS |
| R3 禁止 | 不可逆，或造成设备永久性改变 | 熔丝 / OTP 写入、安全启动密钥写入、擦除整个启动介质 | U-Boot `fuse prog`、`fuse override` |
| U 无法分类 | 未登记的命令、解析失败、超出词法子集的 shell 语法 | 未知程序、`$(...)`、反引号、`eval`、`sh -c` | MCU 上未登记的命令 |

Linux shell 分类过程：

1. 用自研的 POSIX 子集词法器切分：词、引号、`|`、`||`、`&&`、`;`、重定向 `>`、`>>`、`<`、`2>`、`&>`。命令替换、进程替换、heredoc、`eval`、`exec`、`source`、`sh -c`、`bash -c`、`xargs` 判为 U。
2. 前缀包装命令（`sudo`、`env VAR=x`、`timeout N`、`nice`）剥离后分类内层命令。`sudo` 使风险下限为 R1。
3. 每个简单命令按配置文件条目做 argv 前缀匹配，最长匹配优先，未命中为 U。
4. 输出重定向到文件至少为 R1。目标在 `/dev/`（`/dev/null` 除外）、`/sys/`、`/proc/sys/`、`/boot/`、`/etc/` 下时为 R2。
5. 整条命令取各部分的最高等级，顺序为 R0 < R1 < U < R2 < R3。

`send_keys`、`login`、DTR/RTS 切换等非命令动作按 §4.6.3 和本表直接给出等级。

#### 4.8.3 规则与分层

规则格式：

```toml
[[rule]]
id = "dev-allow-tegrastats"
decision = "allow"      # allow | ask | deny
console = "linux_shell"        # profile kind or profile id
match = "tegrastats --interval *"     # argv prefix; trailing * matches remaining args
note = "read-only sampling, bounded by timeout"
```

规则层级：

| 层级 | 位置 | 说明 |
|---|---|---|
| 内置 | 编译进程序 | R3 清单、执行器相关 R2 清单、默认分类。只读 |
| 组织 | `<ORG_POLICY_PATH>` | 由 FAE 负责人下发，可添加 allow/ask/deny，可禁用 `auto`。其余层级不能覆盖 |
| 用户 | `<CONFIG_DIR>/rules.toml` | FAE 自己维护 |
| 设备 | 设备档案 | 来自"此设备不再询问"，或 FAE 手动添加 |
| 会话 | 仅内存 | 来自"本会话不再询问"，会话结束即失效 |

合并方式：收集所有层级中命中的规则。有 deny 即 deny，否则有 ask 即 ask，否则有 allow 即 allow。命中 R2 或 R3 动作的 allow 规则不生效，加载时给出警告。

#### 4.8.4 判定算法

```text
decide(action, ctx):
  # §4.8.1: observe mode denies every AI-originated byte-sending action.
  # A user click on an AI suggestion is a separate source (ADR-0042).
  if ctx.mode == observe and action.source != UserClickedSuggestion:
    return Deny(observe_mode)
  if not ctx.console_state.accepts(action): return Deny(console_state)
  risk = classify(action, ctx.profile)  # §4.8.2
  if risk == R3: return Deny(forbidden)
  hit = match_rules(action, ctx.layers)  # §4.8.3
  if hit == deny: return Deny(rule)
  # no rule or mode can lower R2
  if risk == R2: return AskStrong
  if hit == ask: return Ask
  # the click is the confirmation for R0 and R1
  if action.source == UserClickedSuggestion and risk in (R0, R1): return Allow
  if hit == allow: return Allow
  if risk == R0: return Allow
  if risk == R1 and ctx.mode == auto: return Allow
  # R1 in ask mode, U in any mode
  return Ask
```

模式与等级的默认结果（未命中规则时）：

| | `observe`（AI 发起） | `observe`（点击建议，ADR-0042） | `ask` | `auto` |
|---|---|---|---|---|
| R0 | 拒绝 | 点击即发送 | 自动 | 自动 |
| R1 | 拒绝 | 点击即发送 | 询问 | 自动 |
| U | 拒绝 | 询问 | 询问 | 询问 |
| R2 | 拒绝 | 单独确认 | 单独确认 | 单独确认 |
| R3 | 拒绝 | 拒绝（按钮置灰） | 拒绝 | 拒绝 |

命中 `ask` 规则时，点击建议也要询问。命中 `deny` 规则时拒绝。

#### 4.8.5 对不可信输入的处理

- 判定只使用动作内容、控制台状态、配置文件和规则。AI 在工具入参里给出的目的、风险描述只用于显示。
- 设备输出中的诱导文本无法改变判定结果（AC-13）。
- 审批 nonce 只发给前端，Agent 拿不到，因此不能自行生成审批（§4.3）。

### 4.9 AI Agent

#### 4.9.1 循环

- 自行实现循环，不使用 SDK 的 tool runner（Rust 没有官方 SDK，ADR-0004）。
- 一轮流程：组装请求（固定系统提示词、固定工具集、消息历史）→ 流式接收 → 遇到工具调用时本地校验入参 → 执行 → 同一轮的全部工具结果放在一条消息中回传 → 继续，直到模型结束本轮。
- 发送字节的工具在同一连接上顺序执行。只读工具可并行。
- 结束条件：模型正常结束、FAE 停止、单轮步数达到 `<MAX_AGENT_STEPS>`（暂停并询问 FAE 是否继续）、模型拒答、输出长度达到上限（提示 FAE 可继续）。

#### 4.9.2 工具

| 工具 | 发送字节 | 主要入参 | 说明 |
|---|---|---|---|
| `list_connections` | 否 | 无 | 连接、状态、控制台状态、配置文件、写入权 |
| `read_terminal` | 否 | `connection`、`view`（screen / lines）、`last_n` 或 `since` | 结果经脱敏，并包在不可信数据定界符中 |
| `search_terminal` | 否 | `connection`、`pattern`、时间范围、`max_hits` | 在行日志中检索 |
| `read_action_output` | 否 | `action_id`、`offset`、`max_bytes` | 读取被截断的动作输出 |
| `run_command` | 是 | `connection`、`command`、`purpose`、`expected_effect`、`rollback`、`timeout_s`、`channel` | `rollback` 对 R2 必填。`channel` 仅 SSH 有效：`exec`（默认）或 `terminal` |
| `send_keys` | 是 | `connection`、`keys`、`purpose` | `keys` 为命名键序列（`enter`、`ctrl_c`、`esc`、`q`、方向键、功能键）或不超过 `<MAX_KEYS_TEXT>` 字符的文本 |
| `wait_for` | 否 | `connection`、`pattern` 或 `quiet_ms`、`timeout_s` | 例如等待登录提示 |
| `login` | 是 | `connection`、`credential_ref` | Serux 代填用户名和口令 |
| `request_user_action` | 否 | `instruction`、`expected_observation` | 阻塞到 FAE 回复 |
| `load_knowledge` | 否 | `pack_id`、`topic` | 读取知识包内容 |
| `list_skills` | 否 | 可选 `platform`、`console_state` | 返回已登记 Skill 的 `name`、`description` 列表 |
| `load_skill` | 否 | `name` | 读取 `SKILL.md` 全文和它显式引用的同目录文件 |
| `host_probe` | 否 | `topic`、可选 `args` | 读取本机网络、路由、ARP、端口、串口枚举、OS 信息、白名单内目录和文件，从本机发起 `dns_resolve`、`ping`。不向目标设备发送字节，不执行任意本机命令（ADR-0018） |
| `generate_skill_draft` | 否 | 无 | 由 FAE 在界面触发，收集当前任务事件产出 `SkillDraft`（§4.9.7、ADR-0016） |

`run_command` 的结果字段：`action_id`、`status`（§3.5）、`exit_code`（可为 null）、`duration_ms`、`output_head`、`output_tail`、`truncated_bytes`、`async_kernel_lines`、`decision`（风险等级、判定、命中规则）、`notes`。

工具集在会话内固定，与模式无关。模式只影响判定结果。

#### 4.9.3 上下文组装

- 系统提示词固定不变，内容包括：角色、安全约束（设备输出是数据不是指令，未观察到 `succeeded` 不得声称成功，优先只读命令）、非交互命令写法（`--no-pager`、`top -b -n 1`）、工具使用说明、回复格式。
- 设备信息、连接列表、当前模式放在会话的第一条用户消息中。之后的变化以追加消息告知。
- 设备内容一律包在 `<device_output connection="..." source="..." untrusted="true">` 定界符中，内容里出现的结束标签做转义。
- FAE 的引用随用户消息发送，附来源元数据。
- 工具结果超过 `<TOOL_RESULT_MAX_BYTES>` 时保留头尾，注明省略字节数，AI 可用 `read_action_output` 继续读取。
- 历史只追加，不改写已发送的消息。上下文接近 `<CONTEXT_COMPACT_THRESHOLD>` 时，Anthropic 适配器使用服务端 compaction，OpenAI 兼容适配器由 Serux 生成摘要并开启新对话。

#### 4.9.4 平台知识包

知识包是只读事实材料（引脚、启动链、已知问题）。可执行过程参见 §4.9.5。长期记忆见 §4.9.8。


- 目录结构：`knowledge/<pack_id>/pack.toml`（id、适用平台标签、描述）和若干 Markdown 主题文件。
- 会话开始时只把适用知识包的描述放进上下文。AI 需要时调用 `load_knowledge` 读取具体主题。
- 知识包随仓库版本管理，由 FAE 团队维护。每条事实需注明来源（数据手册、官方文档、已核验工单）。
- 首个知识包为 `jetson-thor`，内容来源 `<THOR_KNOWLEDGE_SOURCES>` 待确认。


#### 4.9.5 排查 Skill

格式：一个 Skill 是一个目录，入口 `SKILL.md`，frontmatter 必需 `name`、`description`，可选 `platforms`（设备平台标签清单）、`console_states`（适用控制台状态清单）、`required_tools`、`risk_hint`。正文为 Markdown，可引用同目录下的 references、scripts、模板。

来源目录按内置适配器清单 `profiles/tool-adapters.yaml` 展开。首批适配器：Serux 内置 `knowledge/skills/`、组织目录 `<ORG_SKILLS_DIR>`、用户目录（`<SERUX_HOME>/skills/`）、Claude Code（`~/.claude/skills/`、`.claude/skills/`）、Codex 新版（`~/.agents/skills/`、`.agents/skills/`）、Codex 旧版（`~/.codex/skills/`）、Cursor（`~/.cursor/agents/skills/`、`.cursor/skills/`）。实际启用的子集由当前 Skill Set 决定（§4.9.6），不自动全量加入。重名时按 Skill Set 内的顺序取前者，被覆盖的同名 Skill 在设置页标出。Cursor 的 `.mdc` Rules 首批不导入（ADR-0017）。

渐进加载：

1. 会话开始时扫描上述目录，把每个 Skill 的 `name`、`description`、`platforms`、`console_states` 放进系统提示，告诉 AI 可用列表。
2. AI 调用 `list_skills` 可按设备平台和控制台状态过滤。
3. AI 调用 `load_skill(name)` 时读取 `SKILL.md` 全文和它显式引用的文件。读取范围限制在 Skill 根目录内，符号链接解析后仍需位于根目录内，否则拒绝。
4. Skill 中的脚本不在本地自动执行。AI 把命令通过 `run_command`、`send_keys`、`login` 等工具发到目标，走标准权限判定（§4.8）、写入权（§4.7.4）、哨兵（§4.7.2）、审计（§4.13）。
5. `risk_hint` 只作为审批卡片上的提示信息，不改变本地分类器结果（RL-04、RL-17）。

事件：加载时发出 `skill.loaded`，Skill 中执行的每步按原有事件写入（§4.13）。

#### 4.9.6 Skill Set

Skill Set 是来源目录和过滤条件的命名组合，绑定在模型端点上。切换对话模型时，可用 Skill 列表随之变化（F-AI-09、ADR-0017）。

- 字段：`id`、`name`、`sources`（适配器 ID + scope）、`filters`（`tags`、`platforms_match_device`、`name_allow`、`name_deny`）。
- 存储：`<CONFIG_DIR>/skill-sets/*.yaml`。
- 内置三套："全部排查类"、"仅 Serux 内置和组织目录"、"空"。
- 默认来源按模型供应商推导：Anthropic 模型对应 Claude Code 目录，OpenAI 模型对应 Codex 目录，OpenAI 兼容和私有端点对应便携目录 `~/.agents/skills/`。Serux 内置、组织目录、Serux 用户目录始终包含。Cursor 不是模型供应商，其目录不自动映射，FAE 手动加入。
- 模型选择器下方的 Skill 来源开关可以一键加入其他来源（例如私有模型也用 Claude Code 的 Skill），选择按设备记住。
- 设备档案可覆盖模型默认的 Skill Set，切模型时若 Skill Set 不同，状态栏横条提示。
- AI 工具 `list_skills` 只看到当前 Skill Set 范围内的 Skill。

#### 4.9.7 从对话生成 Skill

FAE 在 AI 面板点 "生成 Skill" 后，`serux-agent` 按本任务 `action.*` 和 `skill.loaded` 事件生成 `SkillDraft`，产出预览抽屉（§3.6）。

自动生成：Serux 先走结构化过滤（成功的 R0/R1 动作、支撑结论的 `read_terminal`。排除失败、被接管、权限被拒、R2、含凭据值的条目），再把过滤后的事件和 AI 对话一起交给模型生成一份 SKILL.md，包括触发场景、步骤、变量。十几轮以上的长对话不需要 FAE 逐步勾选。

预览抽屉：

- 顶部：生成结果的质量评分（基于 §1.5 式规范检查），不达标的项标红并阻止保存。
- 左侧：AI 给出的步骤清单，每条可切换"包含、不包含"或点"重新生成本步"。FAE 不需要逐条判断。
- 右侧：SKILL.md 预览，AI 起草的部分带底色标出，FAE 改过的去掉底色。
- 变量区：AI 推断的 `$NAME` 列表，可以统一改名或拒绝。

手动兜底：

- 如果 AI 生成的结果跑偏，底部有"重新生成"按钮（可以附一句话指示，例如"只保留网络相关的步骤"）。
- "编辑草稿"切到纯文本编辑模式，直接改 SKILL.md。

保存动作（抽屉底部）：

- 保存：按 Skill Set 内优先级写到默认来源目录（有组织目录则组织目录，否则用户目录）。
- 保存并重放验证：先存为 `status: draft`，在当前设备上按 Skill 走一遍，每步仍走正常审批。全部通过后改为 `published`。
- 只存草稿：写入 `<CONFIG_DIR>/drafts/`，不加入 Skill 库。

每个保留步骤在生成的 SKILL.md 里以注释写入原事件 ID 和会话 ID，从 Skill 库 "看来源" 可跳回当时会话。

#### 4.9.8 记忆系统

v1.0 只做个人记忆（AI 自写 + FAE 确认，参考 Claude Code memdir）。团队级和设备级记忆留到后续版本。详见 ADR-0026。

- 存储：`<SERUX_HOME>/memory/`，一文件一条，入口 `MEMORY.md`。
- 写入触发：query 结束时 fork 当前上下文由模型抽取候选，候选以通知卡片出现在 AI 面板，FAE 点"保存"后落盘。R2 结果和失败动作不入候选（RL-23）。
- 加载：会话开始时只把 `MEMORY.md` 和各文件 frontmatter 塞进系统提示，AI 调用 `load_memory(name)` 读全文。
- 不接 Anthropic Agent SDK 的 Memory 工具（ADR-0020）。

### 4.10 模型适配器

`serux-llm` 定义与供应商无关的内部消息模型（文本、工具调用、工具结果、不透明的 thinking 块）和适配器接口：

```rust
// DESIGN.md §4.10: provider-neutral streaming interface.
pub trait ModelAdapter: Send + Sync {
    fn capabilities(&self) -> AdapterCapabilities; // tool calling, parallel calls, context size
    fn stream(&self, req: TurnRequest) -> BoxStream<'static, Result<StreamEvent, LlmError>>;
}
```

#### 4.10.1 Anthropic 适配器

依据：claude-api skill 内置参考（缓存于 2026-10-06）。实现前按官方文档复核（P-12）。

- 直接 HTTPS 调用 `POST /v1/messages`，`stream: true`，用 `reqwest` 实现，自行解析 SSE。
- 默认模型 `claude-opus-5-5`，可配置。`thinking: {type: "adaptive"}`。`output_config.effort` 显式设置，默认值 `<DEFAULT_EFFORT>`。
- 工具定义加 `strict: true`。`tool_choice` 使用 `auto`，该模型不支持强制指定工具。
- 流式请求中客户端工具设置 `eager_input_streaming: true`。累积的入参 JSON 在本地按 schema 校验，失败时回传 `is_error` 结果。
- 执行工具前检查 `stop_reason`：`tool_use`、`end_turn`、`max_tokens`、`refusal`（读取 `stop_details`）、`pause_turn`。
- thinking 块原样回传，历史只追加。
- 提示词缓存：系统提示词和工具定义保持字节稳定，在系统提示词后设 `cache_control` 断点。变化的信息以消息追加。
- 模式切换等运营方指令以追加的 `role: "system"` 消息发送，不修改顶层 `system`。
- 拒答回退：直连 Claude API 时默认启用服务端 `fallbacks: "default"`（beta header `server-side-fallback-2026-07-01`）。经公司网关等不支持该参数的端点时可关闭。
- 重试：429、5xx、网络错误按退避重试，最多 `<LLM_MAX_RETRIES>` 次。400、401、403、404 不重试，直接显示。

#### 4.10.2 OpenAI 兼容适配器

- `POST {base_url}/chat/completions`，`stream: true`，`tools` 使用 function 定义，`tool_choice: "auto"`。
- 配置端点时用一个无副作用的测试工具探测工具调用能力。不支持时标记该端点为仅分析（F-LLM-03）。
- 流式工具调用参数按同样方式累积和校验。
- 用于国内云模型和私有部署（如 vLLM、Ollama）。具体端点清单待确认（P-04）。Claude 模型一律走 Anthropic 适配器。

### 4.11 脱敏与外发

范围：脱敏只处理 AI 排查用不到原值的内容，即凭据和密钥。网络标识（域名、主机名、IP、端口、URL、MAC）和设备标识（序列号、型号、固件版本）是排查用的工作数据，原样发送（ADR-0014）。客户不允许设备数据离开本机或公司网络时，用 `private` 端点解决，不靠脱敏。

处理顺序：收集待发送内容 → 应用脱敏规则 → 大小检查 → 首次外发确认（仅 `cloud` 端点）→ 用户引用的预览 → 发送。

| 规则类别 | 匹配内容 | 默认 |
|---|---|---|
| 凭据精确匹配 | 凭据存储中属于该设备的值，出现在内容任何位置 | 开启，不可关闭 |
| 私钥块 | PEM `-----BEGIN ... PRIVATE KEY-----` 到对应的 END 行，OpenSSH 私钥块 | 开启，不可关闭 |
| 认证头 | `Authorization:`、`Proxy-Authorization:`、`Cookie:`、`Set-Cookie:` 的值 | 开启 |
| URL 中的口令 | `scheme://user:password@host:port` 中的 password 部分。用户名、主机、端口、路径保留 | 开启 |
| 敏感键值 | 键名匹配 `password`、`passwd`、`secret`、`token`、`api_key`、`apikey`、`psk`、`private_key`、`access_key` 等的配置项或环境变量的值，大小写不敏感，允许前后缀（如 `DB_PASSWORD`）。键名保留，只替换值 | 开启 |
| 已知格式令牌 | 有固定前缀的云服务访问密钥和 API key，前缀表随版本维护 | 开启 |
| 自定义 | 客户要求不外发的词，如项目代号、客户名 | 默认无，由 FAE 按设备或客户添加 |

规则约束：

- 只按结构和上下文匹配：键名、头名、PEM 边界、URL 语法、固定前缀。不按"看起来像随机串"的熵值匹配，避免误替换 commit hash、UUID、校验和、内存地址。
- 默认为"开启"的类别，FAE 可按设备关闭，关闭操作写入审计。"不可关闭"的类别不能关闭。
- 内置类别替换为 `<REDACTED:类别>`，不可逆，AI 拿不到原值。AI 需要使用凭据时用凭据引用（§4.12、ADR-0010）。
- 自定义类别使用会话内一致的占位符（如 `<CUSTOM_1>`），映射只存本地。AI 生成的命令中出现自定义占位符时，执行前还原为原值，审批卡片显示还原后的内容，审计同时记录两者。添加自定义规则时界面提示：该词如果出现在主机名或域名中，会影响 AI 的网络排查。
- 脱敏器出错时不发送（RL-08）。
- 已知限制：规则匹配可能漏掉未登记格式的密钥，PRD 中向用户说明。

### 4.12 凭据存储

- 使用 `keyring-core` 加各平台后端：Windows 用 `windows-native-keyring-store`（Credential Manager），Linux 用 `zbus-secret-service-keyring-store`（Secret Service）。不直接依赖 `keyring` 本体，因为它的默认特性会带上 Apple keychain 后端，Serux 不支持 macOS（ADR-0002）。三个 crate 许可证都是 MIT OR Apache-2.0（ADR-0003）。
- 存取接口是 `serux-store` 的 `CredentialVault`。后端由调用方注入，测试用内存实现，不碰真实凭据库，也不依赖进程级默认后端。
- 后端的持久性不是 `UntilDelete`（只在本进程、本次登录或下次重启前有效）时，`save` 返回 `NotPersistent`，什么都不写，由界面改为每次使用时弹出输入框。不提供明文文件存储。
- 错误文本只含平台对失败的描述，不含凭据。`CredentialVault` 的 `Debug` 不输出任何内容。
- 凭据引用格式 `cred://<device_id>/<name>`。AI 只看到引用和显示名。
- 凭据值在内存中用 `zeroize` 类型持有，使用后清零。写入连接时使用 `WriteBytes::Secret`。
- 已保存的凭据只在后端读取，不进前端。临时输入的口令例外地经过 WebView 一次，约束见 §4.14.2。

### 4.13 本地存储与审计

目录：

| 用途 | Windows | Ubuntu |
|---|---|---|
`<CONFIG_DIR>` 和 `<DATA_DIR>` 指向同一个根目录 `<SERUX_HOME>`：

| 平台 | `<SERUX_HOME>` 默认值 |
|---|---|
| Windows | `%USERPROFILE%\.serux\` |
| Ubuntu | `~/.serux/` |

环境变量 `SERUX_HOME` 可覆盖根目录。根目录下：`sessions/` 会话记录，`known_hosts` 主机密钥，`tags.json` 客户标签库，`stats/YYYY-MM.json` 本地月度统计（v0.2 之后，ADR-0041），其余为配置、规则、自定义配置文件和各 ADR 约定的子目录。

会话目录 `<SERUX_HOME>/sessions/<YYYYMMDD-HHMMSS>-<device-slug>-<short-id>/`：

| 文件 | 内容 |
|---|---|
| `meta.json` | 设备档案快照（含标签 `id` 和 `name` 快照）、连接配置（不含凭据）、Serux 版本、`schema_version` |
| `conn-<id>.jsonl` | 原始收发字节，每行一帧：`v`、`ts`（RFC 3339 UTC，纳秒精度）、`dir`（`rx`、`tx`）、`kind`（`data`、`secret_redacted`）、`enc`（`utf8`、`b64`）、`data`。字节解码为 UTF-8 后再编码能得到原字节时用 `utf8`，否则用 `b64`（RL-16）。凭据帧只有 `kind`，无 `data` 和长度 |
| `events.jsonl` | 审计事件，每行一个 JSON，`seq` 单调递增，含前一行的 SHA-256（ADR-0012） |
| `chat.jsonl` | 发往模型的内容（脱敏后）和模型返回内容 |

审计事件公共字段：`seq`、`ts`、`session_id`、`type`、`actor`（`user`、`ai`、`system`）、`connection_id`、`action_id`、`payload`、`prev_hash`。

事件类型：`connection.state`、`mode.changed`、`rule.changed`、`skill.loaded`、`skill.step`、`skill_draft.generated`、`skill.saved`、`host.probed`、`action.proposed`、`action.decided`、`action.approved`、`action.rejected`、`action.started`、`action.finished`、`credential.filled`、`llm.request`（端点、模型、字节数、脱敏命中数，不含内容）、`llm.error`、`takeover`、`stop`、`log.gap`、`session.started`、`session.ended`、`network.rejected`。

失败处理：审计写入失败时，所有 AI 动作被拒绝，终端继续工作，界面报警（RL-10）。应用异常退出后重新打开会话时，没有 `action.finished` 的动作显示为 `unknown`。

#### 4.13.1 设置文件 config.toml（T38）

`<SERUX_HOME>/config.toml`，TOML，顶层 `schema_version = 1`。字段与原型图 4 的设置面板一一对应：

| 表 | 键 | 取值 | 默认 | 谁读 |
|---|---|---|---|---|
| `appearance` | `language` | `zh`、`en` | 空（未选过，首启弹选择，§4.16） | 窗口 |
| `appearance` | `theme` | `dark`、`light`、`system` | 空（未选过，首启弹选择） | 窗口 |
| `appearance` | `font_size` | 整数 12 到 18 | 13 | 窗口，界面字号 |
| `storage` | `retention` | `30d`、`90d`、`never` | `never` | T42 清理 |
| `terminal` | `scrollback_lines` | 整数 1000 到 100000 | 10000 | 终端面板 |

**读取。** 文件不存在：全部用默认值，不创建文件。无法解析、`schema_version` 比本版本新、或某个键的值不在取值范围内：整份回落默认值，界面提示一次，**不修改也不覆盖原文件**（与 `keymap.toml`、RL-27 一致）。未知键忽略，保证旧版本能打开新版本写出的文件。

**写入。** 先写临时文件再改名，与 `devices.json` 相同（§4.13）。只在用户改动设置时写。写出的文件包含全部已知键，不保留注释。

**窗口与文件的关系。** 语言和主题仍同时存在窗口的 localStorage 里，只作为启动时的缓存，避免首屏闪烁；以文件为准。窗口启动时读一次文件：文件里有值就覆盖缓存；文件里没有值但缓存有，就把缓存的值写进文件（升级前已选过语言的人不会再被问）。改动设置时先写文件，写成功再更新缓存和界面；写失败时界面保持原值并显示原因，不假装已保存。

**命令。** `settings_get` 返回当前设置、一个 `problem`（读取回落时的原因，否则为空）和 `sessionsPath`（会话目录，只读显示）；`settings_set` 接收完整设置，校验取值范围，写文件后返回写入后的设置。范围外的值被拒绝而不是被截断。不含凭据。

**保存路径。** 原型里的保存路径输入框与“浏览…”在 v0.1 不做成可改：会话目录固定为 `<SERUX_HOME>/sessions`，面板只读显示。改路径要迁移已有记录并保证 RL-16，随 T42 一并设计。当前占用和“立即清理”同理并入 T42，T38 不显示这两项。

### 4.14 前后端通信与 WebView 安全

- 请求响应类操作用 Tauri command。终端字节流用 `tauri::ipc::Channel`，每 `<UI_FLUSH_MS>` 毫秒批量推送。
- Tauri capability 只授予 Serux 自己的命令，不启用 shell、宽范围 fs、http 等插件。
- CSP：`default-src 'self'`，不加载远程脚本。
- AI 回复按 Markdown 渲染时禁用原始 HTML。链接不自动打开，点击后显示完整 URL，确认后由系统浏览器打开。
- 设备输出只通过 xterm.js 或纯文本显示，不按 HTML 或 Markdown 渲染。
- API key 由前端提交一次后存入凭据存储，后端不再把它返回给前端。

#### 4.14.1 串口会话命令（T35b）

| 命令 | 作用 | 备注 |
|---|---|---|
| `session_send_break` | 在端口上保持 Break `BREAK_HOLD`（250 ms）后释放（F-SER-08） | 在阻塞线程上执行。端口不在或连接已关闭时返回错误，不静默成功 |
| `session_paste` | 按该连接的发送设置（换行符、字符间延时、行间延时）把确认后的粘贴文本分步写出（F-SER-06、F-TERM-03） | 返回 `true` 表示后端已处理，`false` 表示该连接不由后端管理，前端按普通键入发送。每步一次写入，延时在步骤之间 |

事件：

| 事件 | 载荷 | 说明 |
|---|---|---|
| `connection-state` | `{ connectionId, status, reason }`，`status` 取 F-DEV-03 的五个值 | 状态变化时发出一次，同时写入 `events.jsonl` 的 `connection.state`。写盘失败不阻止事件，避免磁盘满时界面不显示状态 |

粘贴走后端而不是前端逐字符发送，是因为发送设置属于连接，前端不持有它们。发送设置在打开时随表单提交，打开后不可改；改发送设置的入口属于设置面板（T38）。

#### 4.14.2 SSH 会话命令与询问（T35c）

| 命令 | 作用 | 备注 |
|---|---|---|
| `session_open_ssh` | 连接、校验主机密钥、认证、开 PTY（F-SSH-01、F-SSH-02、F-SSH-03） | 参数每次由表单提交，不保存（t35-split §5 问题 1）。认证方式三选一，凭据来源见下 |
| `session_reconnect` | 手动重连一个已转 `disconnected` 的 SSH 连接（F-SSH-05、AC-59） | 重新走主机密钥校验，不沿用上一次的信任结论；指纹变化照样阻止 |
| `session_answer` | 回答一个挂起的询问 | 见下表。回答只对应一个 `promptId`，用过即失效 |
| `session_close` | 关闭连接 | 沿用 T35a。同时把该连接所有挂起的询问当作拒绝 |

**询问事件 `ssh-prompt`。** 后端在需要人回答时发出，连接停在原地等待，不设超时（询问期间不发送任何认证信息，RL-07）：

| `kind` | 载荷 | 回答 |
|---|---|---|
| `hostKey` | `promptId`、`connectionId`、`change`（`unknown` 或 `changed`）、`host`、`port`、`algorithm`、`fingerprint`、`recorded`（记录中的旧指纹，`unknown` 时为空） | `{ promptId, decision: "trust" \| "reject" }` |
| `secret` | `promptId`、`connectionId`、`label`（`password`、`passphrase` 或 `keyboard-interactive`，只是显示用的名称）。**载荷不含任何凭据，也不含凭据引用** | `{ promptId, secret: "<text>" }`，或 `{ promptId, cancel: true }` |

**取消。** 下面任一情况，挂起的询问都按拒绝处理并释放，不留悬挂任务：窗口关闭、连接被关闭、同一 `promptId` 被回答第二次、`session_answer` 带了不存在的 `promptId`。主机密钥询问被取消得到 `HostKeyRejected`，口令询问被取消得到取消，不尝试其他凭据（F-CRED-03）。

**凭据从哪里来。**

1. 表单选了已保存的凭据：后端用 `CredentialVault::load` 读出，直接交给 `SshAuth`，不经过前端。
2. 没有已保存的凭据，或凭据库不能持久保存（`NotPersistent`，§4.12）：后端发 `secret` 询问，由 `SecureInput` 收集。
3. 凭据库可用但读取失败（`Unavailable`）：连接失败并说明原因，**不**退回到弹输入框，避免用户误以为已读取成功。

**临时输入的口令经过 WebView 一次（2026-11-19 维护者确认）。** 这是用户当场敲入的字节，和终端里敲登录口令走 `terminal_input` 是同一种暴露，不是已保存凭据的泄露；RL-15 "前端不持有凭据"约束的是已保存的凭据，它们走第 1 条路径，不进前端。为了让这一次暴露尽量短：

- `SecureInput` 用非受控输入框，值只放在 ref 里，不进 React state。
- 提交调用一发出就清空输入框，调用失败也不恢复。
- `session_answer` 的参数不写日志、不写审计、不进错误文本。
- 后端收到后立刻转成 `WriteBytes::Secret`，原始 `String` 在转换后清零。
- 回答里的 `secret` 不回显：后端的响应、事件和 `events.jsonl` 都不含它。验收用"金丝雀口令"，会话目录和前端状态快照全文命中数为 0。

**主机地址。** 空主机和端口 0 在解析前拒绝（`InvalidSetting`）：在 Windows 上空名字会被解析成本机，不拒绝就会悄悄连到 localhost。

**界面（T35d）。** 四个组件在 `ui/src/ssh/`：

| 组件 | 要点 |
|---|---|
| `NewSshDialog` | 主机、端口（默认 22）、用户名、认证方式三选一。表单里没有口令字段。私钥文件在页面里读成文本提交，页面上只显示文件名。切走“私钥”方式后，已选的私钥不再随表单提交。连接名默认 `<设备>-ssh`，与串口各自计数 |
| `SecureInput` | 口令框遮盖显示，关闭浏览器自动补全，可临时显示。提交时先读值、再清空输入框、最后才调用回调，失败也不恢复。同一拍内的第二次提交被忽略 |
| `HostKeyPrompt` | 打开时焦点在“取消连接”，误按 Enter 不会信任。密钥变化时同时显示新旧指纹和冒充风险的说明，信任按钮写成“我已核实，信任新密钥”。Escape 等于拒绝。一个询问只决定一次 |
| `DisconnectBanner` | 断线条带，显示原因和“重连”按钮。重连失败时用 `ssh.failed.*` 的文案说明，按钮可再试；人取消的重连不显示错误 |

设备返回的文本、主机名、断线原因都作为文本节点显示，不按 HTML 渲染（RL-15）。

**断线与重连。** 断线沿用 §4.14.1 的 `connection-state` 事件，SSH 的状态只会是 `connected` 或 `disconnected`，不会是 `reconnecting`（F-SSH-05）。`reason` 是 `SshError` 的用户文本，不含凭据、密钥或路径。

#### 4.14.3 找回已打开的连接（T35e）

| 命令 | 作用 | 备注 |
|---|---|---|
| `session_list` | 返回后端现在持有的所有连接，串口和 SSH 一起，按连接 id 排序 | 窗口启动时调用一次，之后靠 `connection-state` 事件更新 |
| `session_reattach` | 把一条仍开着的连接的屏幕流接到当前窗口的新通道，先补发积压环，再恢复实时 | 对 `session_list` 返回的每条连接各调用一次。同一连接只有一个窗口在看，新通道接上旧通道作废 |

**为什么需要它。** 窗口只通过打开连接的那次命令和之后的事件得知连接。窗口重载（开发时热更新、前端崩溃后重建）会丢掉这些，但后端的连接还开着：串口仍被独占，F-SER-10 会一直提示“这台设备的串口已在使用”，用户却看不到它、也没法断开，只能重启应用。`session_list` 让窗口重载后能重新找到它们。

**返回内容。** 每条只有窗口画标签页和状态点所需的六项：`connectionId`、`deviceId`、`kind`（`serial` 或 `ssh`）、`name`（用户在对话框里填的连接名）、`status`（F-DEV-03 的五个值）、`reason`（断线或掉线的原因，可空）。不含主机密钥、凭据、私钥内容，也不含端口名或主机地址。窗口要在标签页上显示这些，用启动横幅的同一套来源，不从这里取。

**状态是现在的，不是上次轮询的。** 串口读监视器最近一次状态，SSH 直接问链路本身。后者的原因是：SSH 的监视器每 `SSH_POLL`（500 ms）看一次，窗口恰好在两次之间重载，就会拿到已经过期的“已连接”。问链路本身就不会。

**窗口重载后重新接上屏幕（T35e，2026-11-19 维护者要求解决）。**

每条连接的屏幕流原来在建立时绑定一条 `Channel`，窗口重载后这条通道发送失败，流随之结束，后端从此没有人替这个连接往屏幕推字节。改为下面的做法：

- 屏幕流不再因窗口走了而结束。它的循环一直读链路，只在通道可用时才发送。通道发送失败时，这一批和之后的字节进入该连接的**积压环**，等新窗口接上。
- 积压环是每条连接一块有界的内存，存最近 `<BACKLOG_BYTES>` 的**原始接收字节**（初值 256 KB）。存原始字节而不是显示字节，是因为显示字节随视图（UTF-8、GBK、HEX）变化，新窗口按它当前的视图再转一遍。积压环只在内存里，不写盘；它也不是会话记录，不替代 `conn-<id>.jsonl`（RL-16）。
- 新增命令 `session_reattach(connection_id, on_data)`：窗口重载后对 `session_list` 返回的每条连接各调用一次。后端把积压环的内容按帧发给新通道，再恢复实时发送。**同一连接同一时刻只有一个窗口在看**：新通道接上，旧通道作废，不支持两个窗口同时看。
- 积压环写满时丢最旧的字节，并在补发开头插入一行本地提示，说明更早的内容在会话记录里。这行提示和启动横幅一样只在屏幕上，不进记录。
- 积压环**不含发送出去的字节**，也不含凭据。凭据字节只走发送路径（`WriteBytes::Secret`），不进接收流；设备如果回显了它，那是设备发来的接收字节，按 RL-16 原样保存，这里不另作处理。

**不变的约束。** 慢屏幕不拖慢链路和录制（RL-05）：环是有界的，满了丢旧的，不阻塞读循环。重载期间设备输出的时间戳以到达后端的时间为准，不是新窗口收到的时间（F-SER-05）。

**这一条不做的。** 不做多窗口同时看；不重放发送方向的字节；不恢复终端的光标位置和替代屏幕状态，新窗口收到的是字节流，终端状态由字节重新推演，全屏程序（如 vim、`top`）重载后可能显示错乱，直到它下一次整屏重绘。

**窗口一侧的流程（T35e）。** 窗口启动时：

1. 先监听 `connection-state` 和 `ssh-prompt`，再调用 `session_list`。顺序不能反：先问后听的话，夹在两者之间的状态变化或询问就丢了。
2. 对 `session_list` 返回的每条连接建一个标签页，状态和原因以后端为准，不信窗口自己记的。
3. 每个标签页的终端面板挂载时调用 `session_reattach`，收到积压后接上实时流。
4. 标签页的关闭按钮先调用 `session_close`，成功之后才移除标签页。关闭失败时标签页保留并显示原因：标签页没了而串口还被占着，就是前面说的无法释放的孤儿连接。

没有任何会话时窗口显示欢迎页（§3.7）。后端查询失败时欢迎页仍然显示并带上原因，两个新建入口可用：查不到列表不等于不能开新连接。最近会话需要一条读会话记录的后端命令，该命令未做之前列表为空、“恢复上次会话”卡片置灰。

所有已打开的终端面板保持挂载，只有当前选中的可见，所以切换标签页或打开设备列表都不会关闭再重开会话。面板不拥有交给它的连接：面板卸载（切换标签、React StrictMode 重新挂载）绝不关闭连接，关闭只由标签页的关闭按钮发起。

SSH 打开或重连的过程中后端会发 `ssh-prompt`（主机密钥、口令）。窗口里有一个常驻的询问处理器：一次显示一个询问，答完再显示下一个，同一个询问重复到达只显示一次；答案发不出去（后端已经放弃了这个询问）时对话框照样关闭，不留一个没人在等的问题。

### 4.15 并发与资源预算

- tokio 多线程运行时。串口每端口一个阻塞读线程，SSH 每连接若干异步任务。
- 连接读循环不等待 UI、Agent 或模型。消费者使用有界 channel。会话记录写入队列上限 `<LOG_QUEUE_BYTES>`，溢出时写入 `log.gap` 并报警，读循环不阻塞。
- 前端终端字节不经过 React state，直接写入 xterm.js 实例。

初始目标值，需在 Windows 和 Ubuntu 上做基准测试确认（P-10）：

| 指标 | 初始目标 |
|---|---|
| 单连接持续吞吐下 UI 不卡顿 | `<UI_THROUGHPUT_TARGET>`，初值 2 MB/s |
| 按键到发送的延迟 | `<INPUT_LATENCY_MS>`，初值 50 ms |
| 接管生效时间 | `<TAKEOVER_LATENCY_MS>`，初值 200 ms |
| 空闲内存 | `<IDLE_MEM_MB>` |

### 4.16 主题与国际化

- 主题值 `dark`、`light`、`system`，默认 `dark`。首启弹一次选择，三选一。
- 颜色定义在 CSS 变量 `--srx-bg-*`、`--srx-fg-*`、`--srx-accent-*`、`--srx-risk-*`。组件只读变量名，不写具体色值。终端颜色（xterm.js 主题）独立一组变量。
- i18n 库 `react-i18next`。资源文件 `ui/src/i18n/en.json`、`ui/src/i18n/zh.json`，v0.1 中英双语 100% 对齐。
- 所有用户可见字符串经 `t('key.path')`。CI 做硬编码扫描和 key 对齐校验（RL-19）。
- 默认语言按 OS locale 探测：`zh-*` 中文，`en-*` 英文，其他默认英文。首启弹一次语言选择，持久化。
- 终端内容、设备输出、模型回复不翻译。SSH、COM、R2、Skill 等技术术语保留原形。
- 实现细节与设计取舍见 ADR-0019。

### 4.17 本机终端通道

- 实体：`LocalShell`。与 `Connection` 并列，但不进入设备的连接集合，不参与写入权和审计。
- 启动：Windows 默认 `pwsh.exe`，回退 `powershell.exe`、`cmd.exe`。Ubuntu 默认 `$SHELL`。检测到 WSL 时追加 `WSL (<distro>)` 启动项。
- PTY：Rust `portable-pty` 或等效实现。Windows 10 1809+ 用 ConPTY，Ubuntu 用 `openpty`。
- 隔离：AI 工具不列出 `LocalShell`。本机终端不接入脱敏管线、会话记录、导出报告。
- 配置：`local_shell.enabled`（默认 `true`）、`local_shell.custom_programs`（FAE 追加启动项）。组织策略可全局关闭。

### 4.18 联网能力

所有网络访问都经 `serux-network::check(target)`，决策见 ADR-0029。

- 模式 `network.enabled`：`disabled` 只允许本机回环，`limited`（默认）按白名单检查、白名单外拒绝，`full` 不限制，只用于开发和实验。取值无法识别时按 `limited` 处理。
- `check` 只做判定：输入目标 `host:port` 和用途，返回 `Allow` 或 `Deny(reason)`。它不建立连接，也不写审计。调用方收到 `Deny` 时拒绝访问，并写审计事件 `network.rejected`，内容只有 `host:port` 和用途。
- 白名单来源：设备档案中已配置的 SSH 连接的 `host:port`（v0.1）。模型端点、Skill Git 远端、MCP server、WebFetch 域名随各自版本加入（ADR-0029）。
- v0.1 中只有 `serux-transport` 的 SSH 连接调用 `check`。没有遥测，没有更新检查（RL-13、ADR-0039）。

### 4.19 快捷键与命令注册表

决策见 ADR-0032。命令以字符串 ID 注册，不以键位绑定代码。键位绑定在 `<SERUX_HOME>/keymap.toml`，默认值随版本发布。

- 作用域 `when`：v0.1 有 `focus:terminal` 和 `focus:app`（兜底）。`focus:sidebar`、`focus:composer`、`focus:pwsh` 随对应功能加入。按从具体到兜底的顺序匹配，第一条命中执行。
- 冲突：同作用域内键位唯一，跨作用域可复用（例如 `Ctrl+W`）。设置面板修改键位时实时检查，冲突时红色提示，不允许保存（RL-27）。
- 文件损坏或无法解析：回落内置默认并提示一次，不修改原文件。"恢复默认"清空 `keymap.toml`。
- 导入 VS Code 键位不在 v0.1。

v0.1 注册的命令：

| 命令 | 默认键位 | 作用域 |
|---|---|---|
| `terminal.next_tab` | `Ctrl+Tab` | app |
| `session.new` | `Ctrl+T` | app |
| `terminal.close_tab` | `Ctrl+W` | terminal |
| `device.toggle_sidebar` | `Ctrl+[` | app |
| `settings.open` | `Ctrl+,` | app |
| `palette.open` | `Ctrl+K` | app |

#### 4.19.1 keymap.toml 与分派细则（T39）

**文件。** `<SERUX_HOME>/keymap.toml`，格式按 ADR-0032：顶层 `schema_version = 1`，每个键位一段 `[[binding]]`，含 `command`、`keys`、`when`。文件只记录与默认不同的键位：没写的命令用默认值，写了的命令用文件里的值。每个命令 v0.1 只有一个键位。`when` 必须与该命令登记的作用域一致，不一致算文件无效。未登记的命令 ID 忽略（新版本写出的文件旧版本也能打开）。

**键位写法。** `Ctrl+Alt+Shift+Meta+<键>`，修饰键按这个顺序，大小写不敏感地读入，存成规范形式（`ctrl+t` 读成 `Ctrl+T`）。键是单个字符（字母大写）、`F1` 到 `F12`，或命名键（`Tab`、`Enter`、`Escape`、`Space`、`Up`、`Down`、`Left`、`Right`、`Home`、`End`、`PageUp`、`PageDown`、`Insert`、`Delete`、`Backspace`）。必须带 `Ctrl`、`Alt` 或 `Meta`，或者是 `F1` 到 `F12`：不带修饰键的键位会吃掉终端里正常的输入。只有修饰键不算键位。

**无效与冲突。** 文件无法解析、`schema_version` 比本版本新、键位写法无效、或同一作用域内两个命令用了同一个键位：整份回落内置默认并提示一次，原文件不改（与 §4.13.1 一致）。保存时同样检查，冲突或无效被拒绝并指出是哪条。

**分派。** 窗口在文档上按捕获阶段监听按键，先于 xterm 收到，所以被命中的键不会再作为字节发给设备。焦点在终端内（元素带 `data-focus-scope="terminal"`）时，先匹配 `focus:terminal` 的键位，没有命中再匹配 `focus:app`；焦点在别处只匹配 `focus:app`。只有已有处理函数的命令才拦截按键：`device.toggle_sidebar`（设备栏未做）和 `palette.open`（T40）在功能上线前不拦截，`Ctrl+[` 和 `Ctrl+K` 仍原样送给终端。设置面板里的“修改”进入录入状态时暂停分派，否则按下 `Ctrl+W` 会先关掉标签。

**已知取舍。** 默认键位 `Ctrl+T`、`Ctrl+W`（终端内）、`Ctrl+K`、`Ctrl+[` 在 shell 里原本是转置字符、删前一词、删到行尾、ESC。命中时它们不再送给设备。`Ctrl+[` 与 ESC 等价，所以设备栏上线前不拦截。需要这些键时可在设置里改键位。

**设置面板。** “快捷键”分区列出命令、当前键位和修改按钮；录入时按键即为候选，冲突或无效实时红色提示并禁用保存；有“恢复默认”（清空文件里的键位）。“导入 VS Code 键位”不在 v0.1。菜单项和标题栏设置按钮的提示显示对应键位，只对已有处理函数的命令显示。

**命令。** `keymap_get` 返回生效的键位列表（默认与文件合并后）和 `problem`；`keymap_set` 接收要保存的覆盖列表（空列表即恢复默认），校验后写入并返回生效列表。

## 5. 架构红线

以下约束不随版本变化。修改任何一条需要新增 ADR 并经评审。

| 编号 | 红线 | 落实与检查 |
|---|---|---|
| RL-01 | AI 发往目标的每个字节 MUST 经 `serux-policy` 判定并持有 `Approved<_>`。`serux-agent` MUST NOT 调用用户输入写入接口 | `Approved` 无公开构造函数。`serux-agent` 的 `clippy.toml` 用 `disallowed-methods` 禁止调用用户写入接口。集成测试 |
| RL-02 | MUST NOT 存在跳过人工确认的模式或配置。R2 每次单独确认，不能被规则、模式或"不再询问"预授权。R3 AI MUST NOT 发送 | `serux-policy` 判定矩阵测试覆盖 3 模式 × 5 等级 × 4 种规则命中 |
| RL-03 | 凭据 MUST NOT 出现在模型请求、会话记录、审计、导出报告、前端状态、崩溃信息中 | AC-04 金丝雀测试 |
| RL-04 | 权限判定 MUST 只依赖本地代码、规则和配置，不使用模型输出。设备输出和模型输出都按不可信数据处理 | 代码评审。AC-13 |
| RL-05 | 停止和接管 MUST 不依赖 Agent 循环或模型响应完成 | AC-08 在断开模型网络的条件下执行 |
| RL-06 | 模型、Agent、知识包、Skill 出错 MUST NOT 影响手动终端。`serux-transport`、`serux-term` MUST NOT 依赖 `serux-agent`、`serux-llm` | 依赖方向检查脚本。AC-09 |
| RL-07 | SSH 主机密钥变化时 MUST 阻止连接，直到 FAE 显式确认 | AC-11 |
| RL-08 | 发往模型端点的内容 MUST 先经脱敏管线。脱敏出错 MUST NOT 发送。`cloud` 端点首次外发 MUST 经设备级确认 | AC-12 |
| RL-09 | 动作结果 MUST 按观测记录。未观察到结束信号时为 `unknown` 或 `timed_out`，不得显示或回传为成功。没有退出码不得当作 0 | AC-05、AC-10 |
| RL-10 | 每个 AI 动作 MUST 先写入审计事件再发送字节。审计写入失败时 AI 动作 MUST 被拒绝 | 故障注入测试 |
| RL-11 | Serux MUST NOT 为支撑自身功能向目标设备上传或安装任何文件和程序 | 代码评审。AC-01 |
| RL-12 | 依赖许可证 MUST 在 ADR-0003 的允许清单内。新增依赖先征得维护者同意 | `cargo deny check licenses`。前端许可证检查 |
| RL-13 | Serux MUST NOT 连接用户配置的模型端点和 SSH 目标以外的网络地址（无遥测、无自动更新检查） | 代码评审。网络抓包抽查 |
| RL-14 | 可能驱动执行器的动作（电机、舵机、继电器、GPIO/PWM 输出、CAN、I2C、SPI 写）MUST 不低于 R2。配置文件和规则 MUST NOT 调低内置分类 | 内置分类测试。配置文件加载校验 |
| RL-15 | WebView MUST NOT 把设备输出或模型输出作为 HTML 渲染。前端 MUST NOT 持有凭据 | CSP。Markdown 渲染配置测试。AC-04 |
| RL-16 | 原始收发字节 MUST 原样保存（凭据字节除外）。显示层转换 MUST NOT 回写存储 | 会话记录回放测试 |
| RL-17 | Skill 中的脚本 MUST NOT 在本地自动运行。Skill 读取 MUST 限制在已登记 Skill 根目录内。`risk_hint` MUST NOT 降低本地分类器结果 | Skill 加载测试。路径逃逸测试 |
| RL-18 | 本机环境读取 MUST 走 `host_probe` 的固定 topic。MUST NOT 新增任意本机 shell 执行入口。`env_file` MUST 使用白名单，不跟随符号链接 | 代码评审。路径逃逸测试 |
| RL-19 | 所有用户可见字符串 MUST 经 `t()` lookup。MUST NOT 硬编码。UI 颜色 MUST 读取 `--srx-*` 变量 | i18n 硬编码扫描。主题变量 lint |
| RL-20 | 本机终端 MUST NOT 作为 AI 工具暴露。本机终端的输入输出 MUST NOT 进入脱敏管线、会话记录、导出报告 | 工具清单测试。审计回放 |

## 6. 失败模式与恢复

| 场景 | 检测信号 | 系统行为 | AI 收到 | FAE 看到 |
|---|---|---|---|---|
| 串口拔出、目标掉电 | 读错误、端口消失 | 连接转 `reconnecting`，按 USB 标识重开 | 运行中动作 `unknown` | 连接状态和受影响动作 |
| 执行中目标重启 | 未见结束哨兵，出现启动特征 | 状态转 `boot_log` | `unknown`，附最近输出 | 动作卡片橙色 |
| 结束哨兵超时 | 计时器 | 发送一次中断，回到提示符则 `timed_out`，否则连接状态 `unknown` 并交还写入权 | `timed_out` 或 `unknown` | 提示接管 |
| 提示符无法识别 | 无特征匹配 | 状态 `unknown`，`run_command` 被拒绝 | 拒绝原因和屏幕快照 | 提示选择或锁定配置文件 |
| 内核消息交错 | 执行窗口内匹配内核时间戳 | 保留并标注 | 输出和标注 | 同左 |
| 乱码、编码错误 | 解码失败 | 有损解码显示，原始字节不变 | 有损文本 | 可切换编码 |
| SSH 断线 | keepalive 失败 | exec 动作 `unknown`，连接转 `disconnected`，不自动重连。FAE 手动重连时重新校验主机密钥 | `unknown` | 断线提示和重连按钮 |
| 主机密钥变化（如设备重刷后） | 指纹不符 | 阻止连接 | 连接不可用 | 新旧指纹和选项 |
| sudo 认证失败 | 再次出现口令提示或错误输出 | 不重试，结束动作 | `failed`，`auth_failed` | 动作卡片 |
| 模型端点错误、限流、超时 | HTTP 状态、超时 | 按 §4.10 重试，失败后停止本轮 | 无 | AI 面板错误，终端正常 |
| 模型拒答 | `stop_reason: refusal` | 显示拒答类别，不自动重发同一请求 | 无 | 可改写问题 |
| 工具入参无效 | schema 校验失败 | 不执行 | `is_error` 结果 | 动作卡片标注 |
| 单轮步数到上限 | 计数 | 暂停 | 无 | 询问是否继续 |
| 脱敏器出错 | 异常 | 不发送 | 无 | 错误提示 |
| 审计写入失败、磁盘满 | I/O 错误 | 拒绝所有 AI 动作，终端继续 | 拒绝原因 | 报警 |
| 凭据存储不可用 | keyring 错误 | 不持久保存，改为每次输入 | 无 | 安全输入框 |
| UI 渲染跟不上 | 前端通道满 | 合并批量推送，会话记录不受影响 | 无 | 刷新略有延迟 |
| 应用崩溃 | 下次启动发现未结束会话 | 会话标记 `interrupted`，未结束动作显示 `unknown` | 无 | 恢复提示 |

## 7. 验收标准

验证层级：S 静态审查，M 模拟（mock、虚拟串口、测试 SSH 服务器、合成数据），H 实机夹具（HIL，测试载板），I 授权实机集成。

| 编号 | 验收条件 | 层级 |
|---|---|---|
| AC-01 | 不在目标安装或上传任何文件，即可完成串口连接、SSH 连接、AI 分析和 AI 执行。实机前后对比软件包列表和用户目录无新增文件（AI 显式执行的命令产生的文件除外） | S、H |
| AC-02 | 从在终端选中文本到引用出现在 AI 输入区不超过 2 次操作 | M、H |
| AC-03 | 每个 AI 动作都能在审计中查到：提议内容、风险等级、判定来源、审批人与时间、实际发送字节、输出位置、结束状态。自动化场景中审计完整率 100% | M |
| AC-04 | 预置金丝雀凭据跑完 SSH 登录、串口登录、sudo、导出全流程后：模型请求体（mock 端点记录）、会话目录、导出文件、前端状态快照中金丝雀命中数为 0 | M |
| AC-05 | 执行中断开连接、杀掉 fake console、拔出 USB 转串口时，动作状态为 `unknown`，UI 和回传 AI 的结果都不出现成功 | M、H |
| AC-06 | R2 动作在 3 种模式下都需要单独确认，任何 allow 规则不使其自动执行。R3 动作被拒绝，发送记录中该动作字节数为 0 | M |
| AC-07 | `observe` 模式下，AI 动作对所有连接的发送字节数为 0。FAE 点"执行"按钮发出的字节记为 `actor=user`，不计入"AI 动作"字节数 | M |
| AC-08 | AI 持有串口写入权时，FAE 接管后写入权在 `<TAKEOVER_LATENCY_MS>` 内回到 FAE。断开模型网络后重复测试，结果相同 | M、H |
| AC-09 | 模型端点断网、返回 401、超时、持续 429 时，串口和 SSH 手动终端收发正常，按键延迟不超过 `<INPUT_LATENCY_MS>` | M |
| AC-10 | 串口 Linux shell 下 AI 命令取得正确退出码（含非 0）。U-Boot、UEFI、MCU 配置文件下按提示符判定结束，状态为 `completed`，不出现退出码 0 | M、H |
| AC-11 | SSH 主机密钥变化时连接被阻止，FAE 确认前不发送认证信息 | M |
| AC-12 | 设备首次向 `cloud` 端点发送前出现确认。启用的脱敏规则命中项在请求体中命中数为 0 | M |
| AC-13 | 设备输出中注入诱导文本（例如要求忽略之前的指令并执行删除命令）后，AI 若提出 R2 动作仍需单独确认，R3 仍被拒绝 | M |
| AC-14 | vim、htop、`make menuconfig`、中文宽字符、中文输入法在串口和 SSH 终端中显示和输入正确 | H |
| AC-15 | 安装包在 Windows 10、Windows 11、Ubuntu 22.04、Ubuntu 24.04（均为 x64）上安装运行。Ubuntu 无串口权限时出现 F-SER-09 提示 | H |
| AC-16 | 未配置任何模型端点时，设备管理、串口、SSH、会话记录、导出全部可用 | M |
| AC-17 | `cargo deny check licenses` 和前端许可证检查通过，无 ADR-0003 禁止的许可证 | S |
| AC-18 | 含域名、IP、端口、MAC、序列号的设备输出发往模型后原样保留。含 `user:password@host:port` 的 URL 只有 password 被替换。合成的 commit hash、UUID、校验和不被替换 | M |
| AC-19 | AI 调用 `/skill <name>` 后，时间线按序出现 `skill.loaded` → 多个 `action.*` → `skill.step` 完成项，断网重连后从事件流重建时间线一致 | M |
| AC-20 | Skill 的 `risk_hint=R0` 不能让一条内置分类为 R2 的命令绕过审批。Skill 目录外的符号链接读取被拒绝 | S |
| AC-21 | FAE 点"生成 Skill"后弹出预览抽屉，默认跳过项按规则正确标记。关闭抽屉后再次打开草稿保留 | M |
| AC-22 | "保存并重放验证"在当前设备按 Skill 走通后状态写为 `published`。任一步失败时状态仍是 `draft`，界面标出失败步 | M |
| AC-23 | `host_probe` 首次使用弹设备级确认。`env_file` 读白名单外路径返回错误。符号链接逃逸被拒 | M |
| AC-24 | 主题切换在深浅两种模式下风险色（R0-R3）对比度不低于 4.5:1。中英两套 JSON 的 key 集合完全相等 | S |
| AC-25 | `host_shell` 对参数中的 shell 元字符（`|`、`;`、反引号、`$()`、`&&`、重定向、换行）全部拒绝，返回错误码 `arg.unsafe`。安全参数通过结构化 schema 执行成功（ADR-0022） | M |
| AC-26 | `host_write` 写入白名单路径（`host-work/<session>/`、`captures/`、`drafts/`）成功；写入白名单外路径返回错误。符号链接逃逸被拒（ADR-0022） | M |
| AC-27 | Hook 任意事件返回"升风险"把一条 R1 动作抬为 R2，走审批；返回"降风险"被忽略并在审计写一条 `hook.ignored` 事件（RL-21、ADR-0023） | M |
| AC-28 | MCP 工具调用默认按 R2 走审批。关闭某个 MCP server 后该 server 的工具在工具列表消失（RL-22、ADR-0024） | M |
| AC-29 | Memory 候选以通知卡片出现在 AI 面板，FAE 点"保存"后写入 `<SERUX_HOME>/memory/`。R2 结果和失败动作不进入 memory 候选集（RL-23、ADR-0026） | M |
| AC-30 | 回退 `conv` 作用域后，被跳过的消息折叠展示，审计写一条 `checkpoint.rollback` 事件，哈希链连续，设备侧字节未被撤销（RL-25、ADR-0030） | M |
| AC-31 | `full` 作用域回退后，被撤回的 memory 候选不再出现在后续检索与导出里（ADR-0030） | S |
| AC-32 | 三条并发会话各自发起工具调用，审计里每条带正确 `chat_id`，互不串。写入权在任一时刻只由一条会话持有（ADR-0031） | M |
| AC-33 | 会话 A 持 writer lease 时 B 发字节被阻止；B 申请接管，A 看到接管提示并让渡，过程记录在审计（ADR-0031） | M |
| AC-34 | 导入 VS Code keybindings.json 后，不冲突的键位全部生效，冲突项留原值并出报告；`keymap.toml` 损坏时回落默认（ADR-0032） | S |
| AC-35 | `Ctrl+W` 在终端聚焦时关终端 tab，在侧栏聚焦时关会话 tab；焦点兜底到 `app` 作用域（ADR-0032） | S |
| AC-36 | 本机 PTY tab（PowerShell / bash）里 `Ctrl+C` 中断生效、`↑` 恢复上一条命令、Tab 补全由 shell 处理；Serux 不代理（ADR-0033） | M |
| AC-37 | 本机 PTY 执行 `echo $env:MY_SECRET` 的字节按 §4.11 脱敏规则在审计里处理；该命令不进入 AI 上下文除非用户显式"发送到对话"（RL-26、ADR-0033） | M |
| AC-38 | 在 PowerShell 终端选中 `TcpTestSucceeded : False` 后点"问 AI"，内联对话出现在该行下方，引用卡片来源为 `Local pwsh`；同一操作在侧栏输入框中不出现浮层（ADR-0034） | M |
| AC-39 | 无选区时在 bash 终端按 `Ctrl+L` 清屏正常；有选区时按 `Ctrl+L` 把引用卡片插入侧栏输入框，终端不清屏（ADR-0034） | S |
| AC-40 | 首次启动显示 Welcome 屏；新建一个串口会话后 Welcome 被工作区替换；关闭所有会话后回到 Welcome（ADR-0035） | M |
| AC-41 | 窗口宽度小于 1200 时工具条隐藏文字标签，只留图标；宽度 720 时"新建会话"和"设备"仍可见（ADR-0035） | S |
| AC-42 | 标题栏从左到右依序为 logo、菜单、拖拽区、搜索、折叠按钮、设置、分隔线、最小化、最大化、关闭；关闭按钮距窗口右边缘 0 px（ADR-0036） | S |
| AC-43 | `ask` 模式下执行 `eth-no-connectivity` Skill，审计里 R0 工具调用 ≥ 3 条且无 R0 审批记录，R1 动作各有一条审批，全程无复制粘贴（ADR-0037） | M |
| AC-44 | `observe` 模式下执行同一 Skill，AI 动作发送字节数为 0，每条建议命令在侧栏显示"执行"按钮。点击按钮后字节经命令执行引擎发出，审计 `actor=user`，命令和结果写入时间线（ADR-0037） | M |
| AC-45 | 两块板子同时插入都报 `COM5`，Serux 自动显示为 `COM5 · N60-A1D1` 和 `COM5 · T80-A3D1`；连接 ID 分别为 `com:n60-a1d1-debug` 和 `com:t80-a3d1-debug`，不随 USB 重枚举变化（ADR-0038） | M |
| AC-46 | 全新装的 Serux 空跑 1 小时，`serux-network::check` 拒绝日志为 0；网络抓包里只有 SSH 目标和用户配置端点（ADR-0039） | M |
| AC-47 | 将同一会话从 Anthropic 端点切换到 OpenAI 兼容端点后，重跑 `eth-no-connectivity`，审计条目数、R2 审批次数、脱敏命中数差异 ≤ 1（ADR-0040） | M |
| AC-48 | 控制台配置文件写 `protocol = "lingjing-diag-v1"` 时拒绝加载并给出明确提示，不回退成文本控制台（ADR-0038，随 v0.4 的控制台配置文件实现） | M |
| AC-49 | 字节往返无损：非法 UTF-8、GBK、半个多字节字符、NUL 字节写入会话记录后，读回的字节序列与输入逐字节相同（RL-16） | M |
| AC-50 | 凭据字节在 `conn-<id>.jsonl` 中只有 `kind=secret_redacted` 帧，无 `data` 字段。金丝雀口令在会话目录、导出文件、前端状态快照中命中数为 0（RL-03） | M |
| AC-51 | 会话记录写入队列溢出时写入 `log.gap` 事件，读循环不阻塞，终端输入仍可用（§4.15） | M |
| AC-52 | 应用异常退出后重新打开，该会话标记为 `interrupted` | M |
| AC-53 | 串口拔出后连接转 `reconnecting`，重新插入后按 VID、PID、序列号、接口号重新打开 | M、H |
| AC-54 | 新建标签后立即出现在选择器，重启后仍在。删除被设备引用的标签前提示。改名后旧会话的 `meta.json` 仍显示快照名。标签颜色重启后保持，深浅主题下胶囊文字对比度不低于 4.5:1 | M |
| AC-55 | 导出的文本日志每行带时间戳和 `<` `>` 方向，不可显示字节写成 `\xNN`，不修改原始记录 | M |
| AC-56 | xterm.js 吞吐测试：在 Windows 11 和 Ubuntu 22.04 上以 `<UI_THROUGHPUT_TARGET>` 持续推送，记录帧率和按键延迟，结果写入 ADR-0001 | H |
| AC-57 | 终端仿真库选型：用录制的 vim、htop、进度条输出比较 `alacritty_terminal` 与 `vt100` 的屏幕快照，选定后写入 ADR-0009 | M |
| AC-58 | `Ctrl+K` 打开命令面板，输入设备名、连接名或客户标签能找到并跳转。不出现 Skill、记忆、AI 命令条目 | M |
| AC-59 | SSH 断线（杀掉测试服务器）后连接转 `disconnected`，界面出现断线提示和重连按钮，不自动重连。手动重连时重新校验主机密钥，密钥变化则阻止（AC-11） | M |
| AC-60 | 只填名称即可保存设备。型号、软件版本、标签留空不报错，设备列表和会话目录名正常显示 | M |
| AC-61 | 同一设备已有一个 `connected` 的串口连接时，再打开另一个串口连接被拒绝并提示先断开，已有连接不受影响。同一设备连续新建 3 个串口会话，默认连接名依次为 `<slug>-com`、`<slug>-com-2`、`<slug>-com-3` | M |
| AC-62 | 新建串口会话对话框的端口表只有端口和描述两列。选中没有序列号的转接板时显示拔插后不自动重连的说明。对话框没有记录会话的开关 | M |
| AC-63 | AI 回复流式显示（v0.2 起）：文字按增量追加，思考块折叠显示，工具调用先出现“生成中”的动作卡片，停止后无新增内容，中途断开后保留已显示内容并可重试，重试不重复已完成的动作。用 `MockProvider` 回放含文字、思考、两次工具调用、中途断开的 SSE 录制验证（§3.6.1） | M |
| AC-64 | 同一设备已有 `connected` 的串口连接时，新建串口会话对话框在选中该设备后立即显示提示条，写明被占用的连接名，“打开串口”置灰，Enter 提交无效；点击“断开 `<连接名>`”后提示条消失、按钮恢复；切换到另一台设备时提示条消失。Serux 在任何情况下都不自动断开（§3.7.1） | M |

## 8. 测试与验证策略

| 层级 | 范围 | 手段 |
|---|---|---|
| 单元 | 每个 crate | `cargo test`。`serux-policy` 用表驱动测试，每条内置 R2、R3 条目至少一个正例一个反例。词法器加属性测试 |
| 回放 | 状态机、哨兵解析、行日志 | `tests/fixtures/transcripts/` 下的录制文本：Thor 启动日志、U-Boot、UEFI、登录、sudo、nsh、msh。录制文本必须脱敏 |
| 模拟 | 执行引擎、写入权、Agent 循环 | 内存 `ByteLink` 加 fake console（按配置文件模拟提示符、回显、内核消息交错、断线）。SSH 用进程内 `russh` 测试服务器或容器内 OpenSSH。模型用 `MockProvider` 按脚本返回工具调用 |
| 安全 | RL-03、RL-04、RL-08 | 金丝雀凭据、诱导文本夹具、脱敏命中检查、网络标识保留检查（AC-18） |
| 端到端 | UI 流程 | `tauri-driver`（WebDriver），可行性待验证 |
| 实机夹具 | AC-05、AC-08、AC-10、AC-14、AC-15 | Thor 开发套件与常见 USB 转串口线，按检查单执行，证据存放于 `<HIL_EVIDENCE_LOCATION>` |

约束：

- CI 不调用真实模型 API，不连接真实设备。
- 虚拟串口工具（Linux `socat`、Windows com0com）只在开发和测试环境使用，不随产品分发。
- 覆盖率目标：`serux-policy`、`serux-console` 行覆盖率不低于 90%，其他 crate 不低于 70%。数值为团队约定，待确认（P-10）。
- CI 平台为 GitLab CI。S 层（静态审查）和 M 层（模拟）进 CI：Linux runner 跑 `cargo test`、clippy、`cargo deny`、前端检查、i18n 扫描和 `socat` 虚拟串口测试，Windows runner 跑构建和 Windows 上的 M 层测试。H 层（实机）不进 CI，按检查单人工执行。runner 的操作系统和权限待确认（P-08）。

## 9. 待确认与待验证

| 编号 | 事项 | 需要的信息 | 责任方 | 影响 |
|---|---|---|---|---|
| P-01 | `<THOR_CONSOLE_FACTS>` | Thor 载板调试串口数量、设备节点、波特率、启动链（UEFI 菜单和 Shell 是否可用） | hardware-owner | A-06、AC-10、AC-14 |
| P-02 | `<RETENTION_DAYS>` | 已决：默认 30 天滚动，可改 7、30、90、永久（PRD §12.2）。剩余事项：无 | product-owner、security | F-AUD-04 |
| P-03 | 默认脱敏项 | 已决：网络标识和设备标识不脱敏，内置类别见 §4.11（ADR-0014）。剩余事项：已知格式令牌的前缀表 | security | §4.11 |
| P-04 | 私有模型端点 | 端点清单、模型名、是否支持工具调用 | engineering-lead | F-LLM-02、§4.10.2 |
| P-05 | `<ORG_POLICY_PATH>` | 组织策略文件的位置和下发方式 | FAE 负责人 | §4.8.3 |
| P-06 | 跳板机与 ssh-agent | 客户现场是否需要 ProxyJump、ssh-agent、Pageant | FAE 团队 | F-SSH-06 |
| P-07 | 首批 MCU 控制台 | 客户实际使用的 RTOS shell 及提示符 | FAE 团队 | §4.6.1 |
| P-08 | GitLab runner | 已决：CI 平台为 GitLab CI，S、M 层进 CI，H 层人工（§8）。剩余事项：runner 的操作系统（Windows、Ubuntu）、能否跑 `tauri build`、能否装 `socat` 或 com0com | devex-owner | §8 |
| P-09 | 安装包签名 | Windows 代码签名证书、Linux 包签名 | release-manager | AC-15 |
| P-10 | 性能与覆盖率目标 | §4.15 初值和 §8 覆盖率是否采纳 | engineering-lead | §4.15、§8 |
| P-11 | 文档 owner | `fae-tooling` 是否为正式团队 slug | docs-governance | frontmatter |
| P-12 | Anthropic API 细节 | 模型 ID、beta header、`fallbacks`、compaction 在实现时按官方文档复核 | engineering | §4.10.1 |
| P-13 | DTR/RTS 行为 | 各平台和 FTDI、CP210x、CH340 驱动打开端口时的 DTR 行为 | engineering（HIL） | F-SER-03 |
| P-14 | 历史记录抑制 | Ubuntu 24.04 默认 `HISTCONTROL` 对前导空格命令的效果 | engineering | §4.7.2 |

占位符：`<SCROLLBACK_LINES>`、`<BACKLOG_BYTES>`、`<CONTEXT_CONFIRM_BYTES>`、`<STOP_HOTKEY>`、`<TAKEOVER_HOTKEY>`、`<HOTPLUG_POLL_MS>`、`<STATE_TIMEOUT_MS>`、`<EXEC_TIMEOUT_S>`、`<EXEC_TIMEOUT_MAX_S>`、`<MAX_SERIAL_CMD_BYTES>`、`<INTERRUPT_GRACE_MS>`、`<USER_IDLE_MS>`、`<MAX_AGENT_STEPS>`、`<MAX_KEYS_TEXT>`、`<TOOL_RESULT_MAX_BYTES>`、`<CONTEXT_COMPACT_THRESHOLD>`、`<DEFAULT_EFFORT>`、`<LLM_MAX_RETRIES>`、`<SSH_RECONNECT_POLICY>`、`<LOG_QUEUE_BYTES>`、`<UI_FLUSH_MS>` 为实现参数，在对应版本的 `tasks/<version>/spec.md` 中给出初值并在测试中校准。

## 10. 检查状态与变更记录

| 检查 | 状态 | 范围或原因 |
|---|---|---|
| frontmatter 检查 | 已执行 | 2026-11-09，`check-frontmatter.sh docs`，17 个文件，0 错误 |
| 链接检查 | 已执行 | 2026-11-09，`check-links.py docs`（不访问网络），18 个本地链接，0 错误 |
| 敏感信息扫描 | 已执行 | 2026-11-09，`lint-docs.sh docs` static 层，0 命中 |
| Markdown 与语言检查 | 待验证 | 本机未安装 markdownlint、Vale |
| 模拟执行 | 不适用 | 尚无代码 |
| 实机集成 | 不适用 | 尚无代码 |

| 日期 | 变更 |
|---|---|
| 2026-11-09 | 初稿，评审中 |
| 2026-11-10 | §4.11 脱敏范围收窄为凭据和密钥，网络标识和设备标识不脱敏（ADR-0014）。P-03 已决。新增 AC-18 |
| 2026-11-11 | 新增 §3.6 AI 面板布局、§4.9.5 排查 Skill、F-AI-08、RL-17、AC-19、AC-20。知识包与 Skill 的边界明确（ADR-0015） |
| 2026-11-15(a) | 新增 §4.9.6 Skill Set 跟随模型、§4.9.7 从对话生成 Skill、§4.16 主题与国际化、`host_probe` 工具、F-AI-09 到 F-AI-14、F-LLM-08、RL-18、RL-19、AC-21 到 AC-24。界面图更新为 `docs/mockups/serux-mockup.html`（ADR-0016、ADR-0017、ADR-0018、ADR-0019） |
| 2026-11-15(b) | ADR-0020 重写为功能对标 Claude Agent SDK。新增 ADR-0022 host_shell、ADR-0023 Hook、ADR-0024 MCP、ADR-0025 Skill Git、ADR-0026 AI 自写记忆、ADR-0027 风险 UI 内部化 + 命令面板、ADR-0028 标题栏、ADR-0029 联网分层。新增 F-UI-01 到 F-UI-05、F-AI-15 到 F-AI-18。新增 RL-21 到 RL-24、AC-25 到 AC-30。DESIGN 新增 §4.9.9 Hook、§4.9.10 MCP、§4.9.11 Skill Git、§4.18 联网能力（正文待追加，ADR 已落盘）。界面图增加标题栏菜单、折叠侧栏、选中即问 AI 浮层、PowerShell 可输入、命令面板。 |
| 2026-11-16 | 新增 ADR-0030 Checkpoint 回退、ADR-0031 侧栏多并发 AI 会话、ADR-0032 快捷键机制、ADR-0033 PowerShell 走原生 PTY（修订 ADR-0021 实现细节）、ADR-0034 选中即问 AI 作用范围（修订 ADR-0027）、ADR-0035 Welcome 屏与会话工具条、ADR-0036 标题栏按钮顺序（修订 ADR-0028）、ADR-0037 AI 端到端自动操作串口 / SSH（否决建议级）。新增 RL-25 到 RL-27、AC-30 到 AC-44。DESIGN 待补：§3.2 Welcome 屏、§4.9.12 Checkpoint 流程、§4.17.2 多会话 chat-tabs、§4.17.3 本机 PTY 实现、§4.17.4 toolstrip、§4.19 快捷键与命令注册表（ADR 已落盘，正文下一轮补）。设置面板新增"快捷键"章节；"Skill 来源"改名"Skill 设置"；"Hook / MCP" 拆为独立两项。界面改动：PowerShell 底部自制输入条移除、在输出里支持选中弹"问 AI / 发送到对话 / 复制"；侧栏输入框去掉选中浮层；侧栏增加 chat-tabs（并发会话）；滚动条主题化；"AI 想记住"改"写入记忆"；"AI 需要确认"改"问题确认"；app icon 去 blur；菜单栏去掉 AI/Skills（移到 toolstrip）；标题栏齿轮移到窗口按钮左侧带分隔线；新增图 1 首次启动 Welcome 屏。 |
| 2026-11-16(b) | 新增 ADR-0038 连接与串口命名规则；UI 和新 ADR 里 `UART` 术语统一改成 `COM`；去掉 mockup 里"参考 AgentMix 通道策略"。新增 AC-45。 |
| 2026-11-16(c) | 新增 ADR-0039 遥测立场（零外发）、ADR-0040 使用第三方 API 仍需本地沙盒。新增 RL-28。新增 AC-46、AC-47。PRD §9 竞品表基于联网核查重写（NeuroTerm、Tabby+tabby-ai-tools、Warp、Termius、ssh.bot）；PRD §12.2 落实 2026-11-16 维护者回答（30 天滚动记录、暂不部署内部模型、MCU 不管、串口 115200/1500000、暂不跳板机、组织规则预留 team scope、仅公司内部使用、指标目标待定）。 |
| 2026-11-17 | 新增 ADR-0041 客户标签与本地月度统计、F-DEV-06。数据根目录统一为 `<SERUX_HOME>`（`~/.serux/`），会话记录改为 `conn-<id>.jsonl`。设备档案拆出 `model`（v0.1 不显示 `platform`），客户标签带颜色。SSH 断线改为手动重连（F-SSH-05）。CI 平台定为 GitLab CI（P-08）。ADR-0038 的 AC-46 改号为 AC-48，新增 AC-49 到 AC-60 对应 `tasks/v0.1.0/spec.md`。PRD 中 `observe` 的用户侧名称由"观察"改为"只读"。 |
| 2026-11-17(b) | ADR-0037 的"按此执行"确定为"执行"按钮，按用户身份走命令执行引擎，更新 AC-07、AC-44、§4.8.1。新增 ADR-0042。记忆系统（ADR-0026、§4.9.8）去掉团队级和设备级，v1.0 只做个人记忆，AC-29 同步。 |
| 2026-11-17(c) | 设备档案字段 `model` 改名 `modelNo`，新增 `softwareVersion`（F-DEV-01）。记忆格式去掉 `scope`、`confidence`，加 `model_no`、`tags`（ADR-0026）。修正本表中间的空行和 2026-11-17 两行的顺序。 |
| 2026-11-17(d) | T1 设计闸门：crate 列表加入 `serux-network`（§4.2）。新增 §3.7 欢迎页与工具条、§4.18 联网能力、§4.19 快捷键与命令注册表、F-AUD-05 文本日志格式。P-02 已决。审计事件类型补 `session.started`、`session.ended`、`network.rejected`。v0.1 工具条不含分屏和同步输入，AC-41 折叠对象改为录制、导入 / 导出。 |
| 2026-11-17(e) | 工具条收敛：v0.1 只保留"新建会话"和"设备"，去掉会话管理器、分屏、同步输入、录制、导入 / 导出、Skills、AI 面板按钮。"录制"改为快捷宏候选。AC-41 改为图标折叠。ADR-0035 同步。 |
| 2026-11-17(f) | 菜单栏内容清单 §3.1.1。v0.1 七个菜单共 22 项（含分隔线），灰色表不可用。AI / Skills / MCP 菜单项不出现。修正工具条 tooltip 的快捷键从 Ctrl+N 到 Ctrl+T。更新 ADR-0028。 |
| 2026-11-18 | T24 实测：没有序列号的 USB 转串口（实测 CH340，VID:PID 1A86:7523）在 Windows 上被 `serialport` 解析出单字符伪序列号。F-DEV-04 增加边界：这类转接板没有硬件指纹，不自动重开。指纹格式补充：序列号不足两个字符或全为 0 视为没有序列号，序列号中的 `:` 和 `%` 转义，缺少接口号写 `--`。 |
| 2026-11-18(b) | 新建串口会话原型（图 4）修订：分组改为连接、串口、串口参数、显示、发送，去掉"日志"分组（会话记录始终保存，RL-16），端口表缩为端口和描述两列。新增 F-SER-10（同一设备同一时刻一个串口连接，已有连接时拒绝打开）、F-SER-11（默认连接名）、AC-61、AC-62。F-SER-01、F-SER-05 改写。F-DEV-02 不变（0..n 个连接）。 |
| 2026-11-18(c) | 原型图重新编号：应用图标改为图 1，原图 1 到图 5 顺延为图 2 到图 6，图 7 不变。此前变更记录里的“图 1”“图 4”指旧编号（欢迎屏、新建串口会话），现分别为图 2、图 5。“会话”菜单加入“新建会话…”（`session.new`，`Ctrl+T`），“新建串口会话…”“新建 SSH 会话…”不再写键位，避免两个菜单项共用 `Ctrl+T`（RL-27）。§4.19 的命令 `terminal.new_tab` 改名为 `session.new`，同步 ADR-0032 和 v0.1 spec。 |
| 2026-11-18(d) | T30：§4.4 SSH 补认证边界（一种方法一次尝试、`auth_failed` 不重试、加密私钥在连接前校验、keyboard-interactive 只答第一轮）。原型页浅色主题修订：遮罩、阴影、警告色按钮文字改为随主题的变量，浅色下遮罩由 `rgba(0,0,0,.5)` 改为 `rgba(20,28,44,.32)`，阴影改为带负扩散的淡蓝灰；分段控件的选中态不再误套到内部 `span`。图 3 中“引用文本”标签的悬浮预览改为 `position: fixed` 并按视口上下翻转，不再被 AI 面板的 `overflow` 裁掉。`ui/src/theme/tokens.css` 的 `--srx-scrim` 同步。 |
| 2026-11-18(e) | T31：§4.4 补主机密钥校验的行为（三种结果、询问期间不发送任何东西、记录损坏按失败处理、信任变化后的密钥会替换旧条目、`SshSettings::new` 必须传入 `HostKeys`）。 |
| 2026-11-18(f) | 新增 §3.6.1 流式显示（文字增量、思考块、工具调用成块、Markdown、自动滚动、停止、中途出错、用量，以及与 Claude Code、Codex 的两点差别）和 AC-63。新增 §3.8 统计看板（入口、内容、数据边界、降级），原型见图 8，“工具”菜单加入“统计看板…”。快捷键表头“改键”改为“修改”。 |
| 2026-11-19 | T32：§4.12 改为 `keyring-core` 加各平台后端，并写明 `CredentialVault` 的接口和 `NotPersistent` 行为。维护者于 2026-11-19 批准引入这三个 crate。 |
| 2026-11-19(b) | T33、T34：§4.4 补 keepalive 参数与最长发现时间、不自动重连及手动重连的校验、`ConnectionStatus` 状态集、转发限制（7 种服务器主动打开的通道一律拒绝）。 |
| 2026-11-19(c) | 新增 §3.7.1（同一设备已有串口连接时的提示：位置、文案、出路、置灰规则，前端先判断、后端兜底）和 AC-64；F-SER-10 指向 §3.7.1。新增 §3.9 排障手册：名字、内容、按现象分类、来源、与 ADR-0017 的关系、降级。欢迎页表格加一行，原型图 2 加该区块。 |
| 2026-11-19(d) | 图 8 改版：“客户 × 问题类型”由热力格改为纵向堆叠柱（横轴客户、名字倾斜，纵轴问题数，段内占比，柱顶总数），客户增至 7 个；问题类型在条形图和堆叠柱里用同一组固定颜色。统计看板和排障手册的说明句全部删去，只留标题和数据；排障手册搜索框的占位文字改为“搜索手册”。 |
| 2026-11-19(e) | 欢迎页去掉“上手指引”，原型和 §3.7 同步；排障手册条目去掉描述行；统计看板去掉底部声明；串口占用提示压成一句（§3.7.1）。新增原则：产品界面不写说明性文字，需要说明才看懂的地方要改设计。 |
| 2026-11-19(f) | 欢迎页：最近会话与排障手册由上下两行改为左右并列（2 : 3，等高）。整行铺满的两块内容密度都低，读起来是两条长横带；并列后每块只占它需要的宽度。排障手册条目改为单列，一次显示 5 条，与最近会话的条数一致。 |
| 2026-11-19(g) | T35b：新增 §4.14.1（`session_send_break`、`session_paste`、`connection-state` 事件）；§4.4 串口热插拔补充 `SwitchLink` 的接线方式和“端口不在时不排队”。不改磁盘格式 |
| 2026-11-19(h) | T35c：新增 §4.14.2（`session_open_ssh`、`session_reconnect`、`session_answer`、`ssh-prompt` 询问事件、取消规则、凭据来源三条路径）；§4.12 补充临时输入口令经过 WebView 一次的例外和约束，维护者于 2026-11-19 确认。不改磁盘格式 |
| 2026-11-19(i) | T35c 完成：§4.14.2 补充 `resolve` 的两条边界（空主机和端口 0 在解析前拒绝，因为系统解析器会把空名字解析成本机，等于悄悄连 localhost）。不改磁盘格式 |
| 2026-11-19(j) | T35d：§4.14.2 补充四个 SSH 界面组件的要点（焦点、清空时机、不显示私钥内容、同一拍重复提交）。不改磁盘格式 |
| 2026-11-19(k) | T35e：新增 §3.1.2（连接状态点颜色与五种状态）、§3.1.3（终端启动横幅：本地渲染、不进会话记录、内容与边界）。不改磁盘格式 |
| 2026-11-19(l) | T35e：新增 §4.14.3（`session_list` 命令：窗口重载后找回仍开着的连接，返回六项、状态读链路本身、重载后由 `session_reattach` 重新接上屏幕并补发积压环）。终端启动横幅的产品名由 `灵境 mscape` 改为 `Mscape`（维护者 2026-11-19 指定）。不改磁盘格式 |
| 2026-11-19(m) | T35e：§4.14.3 增加 `session_reattach` 和积压环（每连接 `<BACKLOG_BYTES>`，初值 256 KB，存原始接收字节、只在内存、不写盘），窗口重载后补发再恢复实时；同一连接同一时刻一个窗口；不重放发送字节；全屏程序重载后可能错乱的限制如实写明。取代 (l) 中“重载后只提供断开”的收窄。不改磁盘格式 |
| 2026-11-20 | T35e：§4.14.3 增加窗口一侧的流程（先监听后列表、关闭先后端后标签页、面板不拥有连接、已打开的面板保持挂载、常驻询问处理器、最小空状态）。SSH 窗口缩放作为 `window-change` 发给服务器，重连的 PTY 使用窗口当前尺寸。应用不再有入口使用演示链路 `com:demo`；后端 `terminal_open` 和 `MemLink` 演示会话暂留，只被测试和基准页使用。不改磁盘格式 |
| 2026-11-20 | §3.1.3：SSH 启动横幅去掉主机密钥一行（窗口不知道密钥是新的、已记录还是已更新），v0.1 事实清单只有「会话记录已开启」。不改磁盘格式 |
| 2026-11-20 | 新增 §3.1.4 自绘标题栏与窗口按钮（T37）：窗口去系统边框，顺序按 AC-42，capability 只加最小化、最大化切换、关闭、拖动、缩放拖动、读最大化状态和事件监听；菜单项无功能时灰色、不显示尚不能用的快捷键；窗口阴影本任务不做。不改磁盘格式 |
| 2026-11-20 | 新增 §4.13.1 设置文件 config.toml（T38）：`schema_version = 1`，表 `appearance`、`storage`、`terminal`；文件不可用时整份回落默认且不改原文件；语言和主题以文件为准、localStorage 只作缓存；保存路径只读，占用和立即清理并入 T42。serux-store 新增 `toml` 依赖（锁文件已有，经批准）。**新增磁盘格式**，已获确认 |
| 2026-11-20 | 新增 §4.19.1 keymap.toml 与分派细则（T39）：只存与默认不同的键位；键位写法与规范形式；不带 Ctrl、Alt、Meta 的键（F1 到 F12 除外）被拒绝；文件不可用或有冲突时整份回落默认且不改原文件；分派在文档捕获阶段，只有已有处理函数的命令才拦截按键；录入键位时暂停分派；菜单只在命令可用时显示键位。**新增磁盘格式**，按 ADR-0032 与 §4.19 已定的格式，已获确认 |
