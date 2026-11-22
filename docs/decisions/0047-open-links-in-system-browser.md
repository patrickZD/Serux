---
id: ARC-ADR-047
title: ADR-0047 在系统浏览器里打开链接：窄命令、双端校验、陌生域名先确认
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

# ADR-0047 在系统浏览器里打开链接：窄命令、双端校验、陌生域名先确认

## 状态

`accepted`，2026-11-22。维护者批准新增官方插件 `tauri-plugin-opener` 和下面的设计。DESIGN.md 的对应正文是 §4.9.15，§3.6.1 的“链接只是文字”相应改写。T58 的报告提出过：应用没有经过评审的外部打开入口，需要先有 ADR。本文就是那份评审。

## 上下文

AI 回答里的链接和联网搜索的来源列表现在只显示为文字加网址。FAE 要打开时只能选中、复制、粘到浏览器。模型写的链接可以指向任何地方，WebView 里直接导航会把应用页面换成外部页面（RL-15），所以不能用带 `href` 的 `<a>`，也不能给窗口一个通用的“打开任何路径或网址”的权限。

## 决策

**D-A 只在 Rust 里打开。** 新增依赖 `tauri-plugin-opener`（`=2.7.3`，`default-features = false`），在 `src-tauri/src/lib.rs` 注册。窗口的 capability 不授予任何 `opener:*` 权限，页面不能自己调用插件。唯一入口是 Rust 命令 `open_external_url(url)`：先按下面的规则校验，通过后才调用插件。`tools/test_tauri_config.py` 断言 capability 里没有 `opener`。

**D-B 校验规则。** 只开 `http` 和 `https`（scheme 不分大小写）。其他 scheme（`file`、`javascript`、`data`、`ms-*`、自定义）一律拒绝。URL 最长 2048 字节。不允许用户信息（`user:pass@`）。主机不能是回环、私有、链路本地地址的 IP 字面量（含 IPv6 的 `::1`、`fc00::/7`、`fe80::/10` 和映射的 IPv4），`localhost` 和 `*.localhost` 同样拒绝。空白、控制字符和反斜杠一律拒绝。写成 `127.1`、`2130706433`、`0x7f.0.0.1` 这类非标准数字写法的主机拒绝，不去猜。被拒绝的链接在界面里显示为文字，不打开。

**D-C 双端校验，Rust 为准。** 前端 `ui/src/ai/externalLink.ts` 用同样的规则做校验，目的是让被拒绝的链接一开始就画成文字。`open_external_url` 在 Rust 里再校验一次，是权威判定。前端把 `URL` 规范化后的 `href` 交给 Rust，所以 IDN 主机以 punycode 显示和打开，Rust 只接受 ASCII 主机，不引入 IDNA 依赖。

**D-D 只在用户点击时打开。** 点击，或焦点在链接上按 Enter 或空格。不自动打开，不预取。链接是不带 `href` 的 `<a role="link" tabindex="0">`，所以 WebView 自己不会导航。悬停和聚焦时 `title` 显示完整网址。链接文字里没有出现主机名时，在文字后面加上括号里的主机，“点这里”遮不住去向。

**D-E 陌生主机先确认。** 来自搜索结果的来源（本对话里工具返回的来源的主机）和 `search.toml` 的 `allowed_domains`（ADR-0044）里的域名及其子域，点击后直接打开。模型自己写在回答里的链接，主机不在这两处时，先弹一个小确认框：窗口风格同其他对话框（头部图标加关闭按钮），正文是完整网址的文字，按钮“打开”“取消”，默认焦点在“取消”，`Esc` 等于取消。`search.toml` 的读取尚未实现，当前允许列表按空处理。联网工具的来源也还没有进界面，当前信任的主机集合为空，所以所有链接都先确认；数据到位后由 `ExternalLinksProvider` 的 `trustedHosts` 传入。

**D-F 不触碰网络红线。** Serux 自己不发任何请求：URL 交给系统默认浏览器，请求由浏览器发出，发生在用户点击之后。所以不经过 `serux-network::check`，RL-13（只连用户配置的端点）和 RL-24（所有联网走 `serux-network::check`）不适用于这一步，也没有被削弱。这不是向 `limited` 模式的白名单之外联网，而是把一个地址交给另一个程序。应用不记录点击。

## 后果

- 新增一个 Rust 依赖。`Cargo.lock` 只增加 `tauri-plugin-opener` 和它的直接小依赖（`open`、`is-wsl`、`is-docker`）。许可证 MIT 或 Apache-2.0，符合 ADR-0003。
- `tauri.conf.json` 的 CSP 不变，capability 不增加权限。
- `localhost` 上的本地文档链接不能点开。需要的人复制地址。这是有意的代价。
- 前端和 Rust 各有一份规则，要一起改。两边都有表驱动用例，行为不一致会被其中一边的测试发现。

## 备选

- 给窗口 `opener:allow-open-url` 并设 scope：scope 只是网址模式，不能表达“按来源决定是否确认”，且页面可以自己调用。否决。
- 带 `href` 的 `<a target="_blank">`：交给 WebView 处理，应用控制不了去向。否决。
- 所有链接都先确认：来自搜索结果的链接每次都弹框，打扰多于保护。否决。
- 在前端或 Rust 里引入 `url` crate 做解析：新增依赖，且前端已有 `URL`。Rust 侧用保守的手写规则，宁可拒绝。
