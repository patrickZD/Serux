---
id: ARC-ADR-039
title: ADR-0039 遥测立场：零外发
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

# ADR-0039 遥测立场：零外发

## 状态

`proposed`，2026-11-16。

## 上下文

Serux 跑在 FAE 电脑上，手边是客户现场日志、未发布 BSP、客户网段信息。常规商业软件默认带匿名使用统计，Serux 复用这条路径会触碰下列问题：

- **审计追溯**：客户信息安全审计时需要证明"Serux 没把客户数据带走"。只要有一条外发链路，就要逐项解释字段、保留期、脱敏策略。
- **白名单膨胀**：允许"仅匿名统计"会随版本增加字段（型号、OS、崩溃栈、使用时长…），最终拦不住任何条目。
- **样本量不足**：公司内部 FAE 几十人，统计样本不足以支撑产品决策，收益与审计风险严重不对等。
- **替代方案已存在**：Serux 自己写本地 JSONL（M1-M5 指标），FAE 自愿导出给 PM 即可。

## 决策

Serux 不做遥测，所有版本、所有 build 一致：

- 不向任何 Serux 控制的服务器发送启动、心跳、使用时长、版本号、崩溃栈、设备信息、特性开关。
- 唯一的网络连接是 FAE 在模型端点配置里显式写下的 URL，以及 SSH 目标。这两类流量由 `serux-network::check` 拦截（ADR-0029），白名单外拒绝。
- 自动检查更新也不做。Serux 版本页面提供"手动检查"按钮，点击时才请求 release manifest（受 `serux-network::check` 控制，默认禁用）。
- 指标 M1-M5 落 `<CONFIG_DIR>/metrics/*.jsonl`：本地 JSONL、按天切片、不含凭据和客户名。FAE 想分享就自己 `--export metrics`。
- 含客户标签的本地月度统计是独立文件，只在本机展示，不外发，见 ADR-0041。M1-M5 仍不含客户名。

## 后果

- RL-13 升为显性决策。任何引入 `reqwest::get` 到非白名单主机的 PR 必须新开 ADR 推翻本决策。
- 新增 AC-46：全新装的 Serux 空跑 1 小时，`serux-network::check` 的拒绝日志中命中的目标数为 0；网络抓包里除 SSH 目标和用户端点外无其它 TCP 连接。
- "匿名使用统计"被从产品常规选项中移除，设置里不出现此开关。

## 可逆性

未来若要加入组织内可控的遥测：(a) 新 ADR 推翻；(b) 默认关闭；(c) 首次打开要单独 modal 确认；(d) 字段走 Hook 可见、可改写、可完全拦截。

## 关联

RL-13、ADR-0029、ADR-0024（MCP 作为允许外发的例外，仍受端点白名单约束）、PRD §11。