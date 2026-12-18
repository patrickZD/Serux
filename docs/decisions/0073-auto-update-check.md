---
id: ARC-ADR-073
title: ADR-0073 启动后检查更新：GitHub Releases 的 latest.json，签名校验，修订 RL-13、RL-24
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

# ADR-0073 启动后检查更新：GitHub Releases 的 latest.json，签名校验，修订 RL-13、RL-24

## 状态

`accepted`，2026-12-17，维护者已批准。2026-12-18 维护者修订 D6、D8 和“不做”：改为图 32 的流程，入口在标题栏右上角（设置图标左边），后台下载，退出时更新为默认。维护者的决定见文末“维护者决定”。红线修订已写入 `DESIGN.md` 第 5 章。

## 上下文

- 现状：RL-13 写明“无遥测，无自动更新检查（ADR-0044）”。`DESIGN.md` §4.20.2 也写“没有自动更新、没有更新检查”，该处指插件的更新（目标经 `Purpose::Plugin`，由用户点击触发），与应用自身的更新是两件事。
- Serux 当前版本 0.3.1，只有 NSIS 安装包，手工分发，用户没有办法得知有新版本。
- 参考实现：AgentMix（同一维护者）使用 `tauri-plugin-updater`，更新源是 GitHub Releases 的 `latest.json`，公钥写在 `tauri.conf.json` 的 `plugins.updater.pubkey`，`installMode` 为 `passive`。
- `serux-network` 代码里当前的用途（`Purpose`）为 `ssh`、`model`、`web_search`、`web_fetch`；§4.20.2 规划的 `Purpose::Plugin`（ADR-0045）尚未落地。RL-24 规定新增用途先改该条。
- Serux 的使用场景包含与公网隔离的现场网络。检查失败必须不影响使用。

## 决策

### 网络范围

| 编号 | 决定 |
|---|---|
| D1 | 新增用途 `Purpose::Update`，目标固定为一个地址：`https://github.com/patrickZD/Serux/releases/latest/download/latest.json`，以及它重定向到的 GitHub Releases 下载主机。地址写在代码里，不来自配置、模型输出或网页内容。 |
| D2 | 请求经 `serux-network::check`。`limited` 模式下，`Update` 用途的白名单只含 D1 的主机；其他用途不能借用它。 |
| D3 | 请求只带 HTTP 必需的头和当前版本号、平台，不带设备、用户、会话信息，不带机器标识。服务端日志之外 Serux 不收集任何数据。这不是遥测：不上报使用情况，只下载一份静态文件。 |
| D4 | 设置里有“启动时检查更新”开关，默认开（维护者 2026-12-17 决定）。关闭后不发任何更新请求；用户仍可在“关于”里手动点“检查更新”。 |

### 校验与安装

| 编号 | 决定 |
|---|---|
| D5 | 使用 `tauri-plugin-updater`。安装包的签名用 minisign 密钥校验，公钥写在 `tauri.conf.json`。签名校验失败或 `latest.json` 解析失败时中止，不安装，不提示错误给用户（静默），写一行本地日志。 |
| D6 | 启动时不弹窗。有新版本时，标题栏右上角、设置图标左边出现更新标签（“新版本 0.3.2”）。点标签在下方展开浮层：版本号、发布日期、当前版本、更新说明（纯文本）、“更新”“稍后”“跳过此版本”“查看完整说明”（在系统浏览器打开发布页）。“稍后”只关闭浮层；“跳过此版本”把版本号记在本机配置里，只跳过该版本，更高版本仍提示。“更新”开始在后台下载，终端照常使用，标签显示进度（已下载字节数或百分比）。下载并校验完成后标签变为“重启后更新”，默认在退出应用时安装（退出时安装不重启应用）；浮层里也可选“立即重启”（立即安装并重启）。下载失败不提示，标签回到“新版本”，写一行日志。 |
| D7 | 检查失败（无网、超时、404、签名错）一律静默，不显示标签，不重试风暴：每次启动最多检查一次，超时 10 秒。检查失败只在设置里的“更新”页显示。 |
| D8 | 更新标签不打断正在运行的会话（AI 一轮进行中，或命令在设备上执行）。“立即重启”会关闭所有串口和 SSH 连接，浮层里列出将被关闭的连接名；输入框里有未发送的草稿时先提示，取消则留在浮层。 |

### 红线修订（已写入第 5 章）

| 红线 | 现文 | 修订 |
|---|---|---|
| RL-13 | “……无遥测，无自动更新检查（ADR-0044）。” | “……无遥测。唯一的更新检查目标是 D1 的固定地址，设置里可关闭，只下载静态文件，不上报任何数据（ADR-0073）。” |
| RL-24 | 用途为 `ssh`、`model`、`web_search`、`web_fetch` | 增加 `update`，目标为 D1 的固定地址，不可配置。 |

## 不做

- 不做静默自动安装：下载完成后不立即安装，安装只在退出应用时或用户点“立即重启”时进行。
- 不做差分更新、回滚到旧版本、更新通道（beta/stable）。
- 不做遥测，不统计有多少用户在用哪个版本。
- 不允许在配置里改更新地址（避免成为 RL-13 的绕过口）。

## 后果与风险

- **签名私钥是单点。** 私钥泄露意味着攻击者可以向所有用户推送恶意更新。私钥不入仓库，放在 GitHub Actions secrets（维护者 2026-12-17 决定）：`TAURI_SIGNING_PRIVATE_KEY` 和 `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`，密钥本身带密码保护。公钥写进安装包后，更换密钥要发一个用旧密钥签名的过渡版本。
- **GitHub 仓库可见性。** `latest.json` 要被未登录的客户端读取，仓库或 Releases 必须是公开的。当前 `patrickZD/Serux` 是私有仓库（T193 的“公开前内容扫描”之后才会公开）。所以 T194 依赖 T193，仓库公开前这个功能无法在真实环境验证，只能用本地测试服务器验证。
- **与隔离网络的关系。** 现场隔离网络下请求会失败，按 D7 静默。`limited` 模式下 D1 要在白名单里，否则被 `check` 拒绝，同样静默。
- **新增依赖。** `tauri-plugin-updater`（Rust）和对应的前端包 `@tauri-apps/plugin-updater`，维护者 2026-12-17 批准。许可证已过 ADR-0003 的闸（`cargo deny check licenses`）。

## 维护者决定

2026-12-17：

1. 启动时检查更新默认开。
2. RL-13、RL-24 按上表修订。
3. 签名私钥放 GitHub Actions secrets，密钥带密码保护。
4. 批准 `tauri-plugin-updater` 和 `@tauri-apps/plugin-updater`。
5. D8 保留。

2026-12-18：

1. 采用图 32 的流程：启动不弹窗，后台下载，默认退出时更新，也可立即重启。
2. 更新入口放在标题栏右上角、设置图标左边（原型图 32 原画在状态栏右侧，按此决定改到标题栏；浮层在标签下方展开）。
3. 设置里的“更新”页管理自动检查、手动检查、更新来源和已跳过的版本（图 32 第 5 帧）。

## 验证（实现阶段）

- `cargo test -p serux-network update`：`Update` 用途只放行 D1 的主机，其他用途不能用它；`limited` 模式下白名单外拒绝。
- 用本地测试服务器提供 `latest.json` 和一个用测试密钥签名的包：签名正确时给出更新，签名错、JSON 损坏、超时、404 时静默且不给出更新。
- `npm test -- UpdateChip`：标签三种状态、浮层三个按钮、跳过版本只跳过该版本、下载进度、退出时更新与立即重启、连接名列表、草稿提示。
- 关闭开关后抓包确认没有更新请求（RL-13 的网络抓包抽查）。
- `GATE`：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo deny check licenses`、`npm run lint`、`npm run typecheck`、`npm test`。
