---
id: GEN-ROADMAP-001
title: Serux 版本路线
diataxis: reference
audience: mixed
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: docs/DESIGN.md
product_version: pre-v0.1
---

# Serux 版本路线

> 评审稿。本文只排定能力的先后顺序和每个版本的完成标志。版本号和边界是提议，评审通过后才生效。各版本的 `tasks/<version>/spec.md`、`plan.md`、`todo.md` 尚未创建，路线评审通过后逐个版本产出。

## 排序依据

1. 手动终端排在最前。RL-06 要求 AI 出错时终端照常可用，所以终端必须先能独立工作。
2. AI 先读后写。读取不改变设备状态，可以先在现场积累使用反馈。
3. AI 执行先 SSH 后串口。SSH exec 能直接拿到退出码，串口执行依赖控制台状态机和哨兵，复杂度更高。
4. 控制台先 Linux shell，后 Bootloader、UEFI 和 MCU。后者依赖前者建立的状态机和配置文件机制。
5. 每个版本结束时都能交给 FAE 实际使用。

## 版本总览

| 版本 | 主题 | 依赖 | 完成标志 |
|---|---|---|---|
| v0.1 | 手动终端 | 无 | FAE 能用 Serux 代替现有串口和 SSH 工具完成一次 Thor 排查 |
| v0.2 | AI 读取与分析 | v0.1 | FAE 选中日志即可得到 AI 分析，数据外发有确认和脱敏 |
| v0.3 | AI 通过 SSH 执行 | v0.2 | AI 能在 SSH 上按权限分级执行诊断命令，全程有审计 |
| v0.4 | AI 通过串口执行（Linux shell） | v0.3 | AI 能在串口 Linux shell 上执行命令并取得退出码，FAE 能随时接管，能完成重启后登录 |
| v0.5 | 多控制台与本机读取扩展 | v0.4 | AI 能在 U-Boot、UEFI Shell 和至少一种 MCU 命令行下工作 |
| v0.6 | FAE 交付 | v0.3 | 排查记录能导出为报告，Thor 知识包和首批排查 Skill 可用 |
| v1.0 | 对外发布准备 | v0.5、v0.6 | 安装包签名、组织策略下发、许可证审计和用户手册完成 |

v0.6 只依赖 v0.3，可以与 v0.4、v0.5 并行。

## 各版本内容

### v0.1 手动终端

- 设备档案与连接管理（DESIGN.md §2.1）。
- 客户标签库与胶囊选择器（F-DEV-06、ADR-0041）。
- 命令面板：`Ctrl+K` 全局搜索设备、连接、最近会话和应用命令（ADR-0027，不含 Skill、记忆和 AI 命令）。
- 欢迎屏、自绘标题栏、窗口响应式（ADR-0035、ADR-0028、ADR-0036）。
- 串口终端：参数、DTR/RTS、文本和 HEX 视图、时间戳、搜索、录制、热插拔重开（§2.2、§4.4）。
- SSH 终端：认证、主机密钥校验、凭据存储（§2.3、§4.4、§4.12）。
- xterm.js 终端与后端无头终端模型（§2.4、§4.5）。
- 会话记录与原始字节保存（§4.13 中与 AI 无关的部分）。
- 主题（默认深色、浅色、跟随系统）与 i18n 架构，中英双语 100% 对齐，CI 硬编码扫描（§4.16、ADR-0019）。
- 技术验证：ADR-0001 的 xterm.js 吞吐测试，ADR-0009 的终端仿真库选型。
- 验收：AC-11、AC-14、AC-15、AC-16、AC-17、AC-24、AC-34、AC-35、AC-40、AC-41、AC-42、AC-45、AC-46，以及 AC-49 到 AC-60（`tasks/v0.1.0/spec.md` §3.2）。

### v0.2 AI 读取与分析

- 两类模型端点适配器与端点配置（§2.10、§4.10）。
- AI 面板、引用卡片、`observe` 模式（§2.5、§2.6 中的读取部分）。`observe` 下 AI 的每条建议命令带"执行"按钮，点击后按用户身份走命令执行引擎（ADR-0037、ADR-0042）。
- 读取类工具：`list_connections`、`read_terminal`、`search_terminal`、`load_knowledge`（§4.9.2）。
- 脱敏管线、首次外发确认（§4.11）。
- 知识包与排查 Skill 加载机制（§4.9.4、§4.9.5）。内容留到 v0.6。
- AI 侧边栏布局与任务时间线（§3.6）。
- Skill Set 与模型端点绑定、`tool-adapters.yaml` 内置清单（§4.9.6、ADR-0017）。
- `host_probe` 首批 topic：`network_interfaces`、`routes`、`arp`、`serial_ports`、`os_info`、`dns_resolve`、`ping`（ADR-0018）。
- 验收：AC-02、AC-09、AC-12、AC-23（不含 `env_file`）。

### v0.3 AI 通过 SSH 执行

- 权限引擎：模式、风险分类、规则分层、判定矩阵（§2.7、§4.8）。
- 审批卡片、动作卡片、动作状态（§3.2、§3.5）。
- SSH exec 执行、sudo 代填（§4.7.1、ADR-0010）。
- 审计事件与时间线（§2.9、§4.13）。
- 停止（§4.7.5）。
- 验收：AC-03、AC-04、AC-05（SSH 部分）、AC-06、AC-07、AC-13。

### v0.4 AI 通过串口执行（Linux shell）

- 控制台状态机、`linux-posix` 配置文件（§4.6）。
- 串口哨兵执行（§4.7.2）。
- 写入权与接管（§3.3、§4.7.4）。
- `send_keys`、`wait_for`、`login`、`request_user_action` 工具。
- 重启后登录流程（§3.4 流程 E）。
- 验收：AC-05（串口部分）、AC-08、AC-10（Linux 部分）。

### v0.5 多控制台与本机读取扩展

- `host_probe` 增加 `list_dir`、`env_file`、`listen_ports`，配 FAE 可编辑的白名单（ADR-0018）。
- `u-boot`、`uefi-shell` 配置文件，首批 MCU 配置文件（类型待 P-07 确认）。
- 提示符与静默判定（§4.7.3）。
- FAE 自定义配置文件与加载校验（§4.6.1、§4.6.2）。
- 验收：AC-10（多控制台部分）。

### v0.6 FAE 交付

- 会话导出报告（F-AUD-03），格式对接团队的 FAE 问题分析报告模板。
- `jetson-thor` 知识包内容（来源待 `<THOR_KNOWLEDGE_SOURCES>` 确认）。
- 首批排查 Skill（内容由 FAE 团队提供，优先级待定）。
- 自定义脱敏规则的占位符映射：AI 命令中的自定义占位符执行前还原（§4.11）。
- 从对话生成 Skill：生成 → 预览 → 保存或重放验证（§4.9.7、ADR-0016）。依赖 v0.3 的动作事件和审计。
- 验收：AC-21、AC-22。

### v0.7 子 agent 与进阶联动

- 子 agent 多步骤自动编排。
- WebFetch 工具（域名白名单）。
- 完整 host_shell safelist 对齐团队常用 PowerShell / bash 命令。

### v1.0 对外发布准备

- Windows 代码签名、Linux 包签名（P-09）。
- 组织策略文件下发（P-05）。
- 许可证全量审计（ADR-0003，含法务意见）。
- 用户手册。

## 尚未排入的事项

| 事项 | 原因 |
|---|---|
| SSH 跳板机、ssh-agent | 待 P-06 确认是否需要 |
| 英文界面 | 对外发布对象未定 |
| macOS | ADR-0002 不支持 |
| 本地月度统计与看板、AI 提议标签 | 看板设计见 DESIGN.md §3.8，原型图 8。问题类型的 AI 提取依赖 v0.2 之后，版本待排（ADR-0041）。云端共享仅为想法，不排期 |
| 飞书插件：接入飞书 SDK，打通售后与产研 | 会向飞书服务外发工单或消息内容。需新 ADR：默认关闭、首次启用弹窗确认、字段可拦截，并说明与 RL-13、RL-24 的关系。版本待排 |
| 远程知识库共享：排查经验、Skill、SOP 跨 FAE 复用 | 需要服务端和账号体系，内容离开本机。需新 ADR：共享范围、脱敏、撤回。与 ADR-0039 零外发立场冲突，不排期 |
| 记忆系统与知识库 RAG 检索：历史案例可检索、可复用 | 本地个人记忆已有 ADR-0026（v1.0）。RAG 检索涉及向量化和索引，是否调用外部 embedding 服务待定，外部服务需新 ADR。版本待排 |

## 任务编号

任务编号跨版本连续，从 v0.1 的 T1 开始，不重置。
