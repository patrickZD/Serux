# Serux

运行在 FAE 电脑上的串口 / SSH 终端，内置 AI Agent。Agent 跑在 FAE 电脑端，经串口或 SSH 间接操作目标设备，目标设备上不部署任何东西。

## 文档地图

- 产品：`docs/PRD.md`。工程：`docs/DESIGN.md`。路线：`docs/ROADMAP.md`。决策：`docs/decisions/`（一文件一条，索引在 `README.md`）。
- `DESIGN.md` 章节号、`F-*`、`RL-*`、`AC-*` 编号是稳定引用：只追加，不重排，不复用。代码注释引用写 `// DESIGN.md §4.8.4`。
- 版本工作放在 `tasks/<version>/`：`spec.md` → `plan.md` → `todo.md`，每步评审通过再进下一步。任务编号跨版本连续。
- 版本 spec 不复制本文件已有的命令、结构、风格、测试策略，引用即可。

## 当前状态

v0.1.0 阶段 1 已完成（T1 到 T6）：Cargo workspace、Tauri 外壳、`ui/` 骨架、i18n、主题。进度以 `tasks/v0.1.0/todo.md` 为准。

## 命令

```bash
# frontend deps (root package.json, UI source in ui/)
npm install
# run the app in dev mode / build installers
npm run tauri dev
npm run tauri build
# Rust checks
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
# license gate, ADR-0003
cargo deny check licenses
# frontend checks
npm run lint
npm run typecheck
npm test
# gates (also run in CI)
npm run check:contrast
npm run check:i18n
npm run check:licenses
```

文档检查（规范目录 `F:\灵境智源\技术支持\技术文档撰写\tech-doc-writing-standard`）：

```bash
DOC_OWNER_ALLOWLIST=fae-tooling bash <standard>/scripts/check-frontmatter.sh docs
PYTHON_BIN=python LINK_CHECK_NETWORK=false bash <standard>/scripts/check-links.sh docs
bash <standard>/scripts/lint-docs.sh docs
```

## 目录结构

```text
Cargo.toml : workspace
crates/
    serux-types/ : shared domain types, no deps
    serux-transport/ : serial + SSH byte links
    serux-term/ : headless terminal model, line log
    serux-policy/ : risk classification, rules, modes; pure, no I/O
    serux-console/ : console profiles, state machine, executor, writer lease
    serux-llm/ : Anthropic + OpenAI-compatible adapters
    serux-agent/ : agent loop, tools, context, redaction, knowledge packs
    serux-store/ : config, device profiles, sessions, audit, keyring wrapper
    serux-network/ : single egress check and whitelist for all network access
    serux-pty/ : local terminal PTY (ByteLink); only serux-app may depend on it
src-tauri/ : serux-app, Tauri wiring only, no business logic
ui/ : React + TypeScript + Vite frontend
profiles/ : built-in console profiles (TOML)
knowledge/ : platform knowledge packs (read-only facts) and skills/ (troubleshooting procedures)
tests/fixtures/ : sanitized transcripts, SSE recordings
tools/ : dev-only helpers (fake console, virtual serial scripts)
docs/ : PRD, DESIGN, ROADMAP, decisions/
tasks/<version>/ : spec.md, plan.md, todo.md
```

crate 依赖方向见 `DESIGN.md §4.2`，由 CI 脚本检查。

## 代码风格

- Rust：rustfmt 默认配置。clippy `-D warnings`。函数、变量、模块 `snake_case`，类型、trait、枚举 `PascalCase`，常量 `SCREAMING_SNAKE_CASE`。
- 错误：库 crate 定义自己的错误枚举。只有 `serux-app` 可以用通用错误类型。非测试代码不用 `unwrap()` / `expect()`，确实不会失败时加注释说明。
- 不写 `unsafe`，除非有 ADR。
- 函数不超过 50 行，超过就拆。
- 注释用英文，写意图和约束，不复述代码。
- TypeScript：strict 模式。变量、函数 `camelCase`，组件、类型 `PascalCase`。不用 `any`。终端字节直接写 xterm.js，不进 React state。

```rust
// DESIGN.md §4.8.4: no rule or mode can lower R2; R3 is never sent.
pub fn decide(action: &AiAction, ctx: &PolicyContext) -> Verdict {
    if ctx.mode == Mode::Observe {
        return Verdict::Deny(DenyReason::ObserveMode);
    }
    let risk = classify(action, ctx.profile);
    if risk == Risk::R3 {
        return Verdict::Deny(DenyReason::Forbidden);
    }
    match ctx.rules.matching(action) {
        RuleHit::Deny(id) => Verdict::Deny(DenyReason::Rule(id)),
        _ if risk == Risk::R2 => Verdict::AskStrong,
        RuleHit::Ask(_) => Verdict::Ask,
        RuleHit::Allow(_) => Verdict::Allow,
        RuleHit::None => default_for(risk, ctx.mode),
    }
}
```

## 测试策略

- TDD：先写失败的测试再实现。修 bug 先写复现测试。
- 层级：单元 → 回放（录制的控制台文本）→ 模拟（内存 `ByteLink` + fake console、测试 SSH 服务器、`MockProvider`）→ 实机（Thor，按检查单，人工执行）。细节见 `DESIGN.md §8`。
- CI 不调用真实模型 API，不连真实设备。
- 改 `serux-policy`：每条受影响的分类条目或规则补表驱动用例。内置 R2、R3 条目各至少一个正例一个反例。
- 测试夹具必须脱敏：不含真实 IP、主机名、序列号、凭据、客户名。这是仓库数据要求，和产品运行时的脱敏范围（`DESIGN.md §4.11`）是两回事。
- 声称完成前跑 `cargo test --workspace`、`cargo clippy`、相关前端测试，并贴出结果。

## 架构红线

完整表见 `DESIGN.md §5`。改动其中任何一条都要先新增 ADR 并经评审。

- RL-01 AI 发往目标的字节只走 `serux-policy` 判定 + `Approved<_>`。`serux-agent` 不能调用用户输入写入接口。
- RL-02 没有跳过人工确认的模式。R2 每次单独确认，不能被规则预授权。R3 AI 不发送。
- RL-03 凭据不进模型请求、日志、审计、导出、前端状态、崩溃信息。
- RL-04 权限判定不使用模型输出。设备输出和模型输出都是不可信数据。
- RL-05 停止和接管不等待 Agent 循环或模型。
- RL-06 AI 侧出错不影响手动终端。`serux-transport`、`serux-term` 不依赖 `serux-agent`、`serux-llm`。
- RL-07 SSH 主机密钥变化时阻止连接，等 FAE 确认。
- RL-08 发往模型的文字内容先脱敏，脱敏出错不发；图片不能脱敏，只在 FAE 对这条消息里的这一张图片确认后发送，且只发给用户配置的端点（ADR-0063 I6）。（原“`cloud` 端点首次外发要设备级确认”已由 ADR-0048 取消。）
- RL-09 结果按观测记录：没看到结束信号就是 `unknown` / `timed_out`，没有退出码不当作 0。
- RL-10 先写审计再发字节。审计写不进去就拒绝 AI 动作。
- RL-11 不向目标上传或安装任何东西。
- RL-12 依赖许可证按 ADR-0003。
- RL-13 只连用户配置的模型端点、SSH 目标、搜索服务和用户批准的网页读取域名，无遥测。用户在同意屏上逐个批准的插件声明地址，登记进 `serux-network` 白名单后视为用户配置，范围限于该插件声明的用途，停用或卸载时移出。
- RL-14 可能驱动执行器的动作不低于 R2。配置文件和规则不能调低内置分类。
- RL-15 WebView 不把设备输出或模型输出当 HTML 渲染。前端不持有凭据。
- RL-16 原始收发字节原样保存（凭据字节除外）。
- RL-17 Skill 里的脚本不在本地自动运行。Skill 只能读已登记根目录内的文件。`risk_hint` 不能降低本地分类结果。已启用插件的目录是已登记根目录，规则同其他根目录；插件携带的 Skill 的 `risk_hint` 同样不降低本地分类。
- RL-18 本机环境读取只走 `host_probe` 的固定 topic，不新增任意本机 shell。目录和文件读取走白名单，不跟符号链接。本条约束 AI 读取本机环境的路径，FAE 自己驱动的本机终端不在其内，AI 看不到它。
- RL-20 本机终端不暴露给 AI 工具、`<serux_context>`、Hook、MCP。键入和输出不写 `SERUX_HOME`，不进审计、会话记录、导出。只有 FAE 选中发送的选区，作为用户消息脱敏后发出（ADR-0049）。
- RL-19 用户可见字符串必须走 `t()`。颜色读 `--srx-*` 变量，不写死色值。

## 边界

- Always：改行为前先改 `DESIGN.md`（保留编号）。重要决策新增 ADR。跑测试和 clippy 后再说完成。
- Ask first：新增任何 Rust 或 npm 依赖。修改内置风险分类、默认判定矩阵、默认权限模式。修改会话记录、审计、配置文件、控制台配置文件的磁盘格式。涉及凭据处理的改动。调整 `DESIGN.md` 章节结构。
- Never：提交凭据或真实客户日志。削弱任何 RL。增加用户配置端点以外的网络请求。未经确认 `git push`。用 `git checkout` / `git restore` 撤回改动。

## 实现提示

- 改 `serux-llm` 的 Anthropic 适配器前，先加载 `claude-api` skill，按其中 raw HTTP 的约定实现（Rust 无官方 SDK），并对照官方文档复核模型 ID 和 beta header（`DESIGN.md P-12`）。
- Git：commit message 用英文，格式 `type(scope): description`。

- RL-21 Hook 只能升风险不能降。
- RL-22 MCP 工具默认 R2，不绕过权限引擎。
- RL-23 记忆不含凭据，R2 结果和失败动作不入记忆候选。v1.0 只有个人记忆（ADR-0026）。
- RL-24 所有联网走 `serux-network::check`，`limited` 模式白名单外拒绝。用途为 `ssh`、`model`、`web_search`、`web_fetch`，新增用途先改本条。直连的 `web_fetch` 请求在解析后的地址上再检查一次并钉住连接，回环、私网、链路本地地址在建立连接前拒绝，除非该 `host:port` 在用户配置的 `allow_private_hosts` 里。经用户在 `search.toml` 配置的代理出去的请求，不在本机解析目标域名，这一道检查交给代理；代理地址和目标各过一次 `check`。
- RL-25 Checkpoint 回退不撤销已发出的设备字节、不改审计。审计只追加。
- RL-26 本机 PTY（PowerShell / bash tab）的键入不进 AI 上下文；输出仅在用户选中并点“问 AI”或“发送到对话”后，作为文字引用进入用户消息，来源标 `human-pty`，先脱敏。`human-pty` 指对话记录里的来源标记，本机终端自己没有审计事件。
- RL-27 快捷键按作用域分派。同作用域内键位唯一；跨作用域可复用。`keymap.toml` 损坏时回落默认。
- RL-28 模型适配器只做协议转换，禁止直接触碰执行器、审计、脱敏。供应商托管的执行、搜索、网页读取能力一律不启用，联网只能经客户端工具 `web_search`、`web_fetch`（ADR-0044）。
- RL-29 插件和工作流不在 Serux 进程内运行第三方代码。插件包只含声明式文件和静态资源，步骤类型是 Serux 定义的封闭集合。
- RL-30 工作流中的设备命令只由字面文本和经类型校验的 clean 变量拼成。来自设备输出、模型输出、MCP 返回的值不进设备命令，违反的工作流加载时拒绝。
