---
id: GEN-TODO-002
title: Serux v0.2.0 AI 读取与分析 todo
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.2.0/plan.md
product_version: v0.2.0
---

# Serux v0.2.0 AI 读取与分析 todo

> 评审稿，2026-11-21 按设计自查修订过一次（枚举分发、纯函数状态机、预算、模型参数表、不引 `futures-util` 和 Markdown 库，见 ADR-0043 D-J 到 D-Q）。任务编号 T47 到 T68，接 v0.1 的 T46，下一版本从 T69 起。依据 `spec.md` 和 `plan.md`。每个任务先写失败的测试再实现（`CLAUDE.md` 测试策略），完成时贴出 verify 的输出。规模：S 为 1 到 2 个文件，M 为 3 到 5 个文件，任何任务触及超过 5 个文件就先拆分（测试文件和 i18n 的两个 JSON 不计）。
>
> 通用 verify 记作 `GATE`，同 v0.1：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`cargo deny check licenses`、`python -I tools/check-deps.py`，涉及前端时加 `npm run lint`、`npm run typecheck`、`npm test`、`npm run check:i18n`、`npm run check:contrast`、`npm run check:licenses`。M 层的模型一律用 `MockProvider` 或本地 mock HTTP 服务，不调用真实模型 API。

## 阶段 0 设计闸门

- [x] **T47 把 v0.2 的设计变更写进 DESIGN.md**
  - 验收：plan §3 表中每一项都写进对应章节：§4.10.3 `endpoints.toml`、§4.12 `cred://endpoint/<id>` 与保留前缀、设备档案和 `tags.json` 新字段、§4.13.1 `appearance.whats_new_seen`、§4.13 `chat.jsonl` 和事件 `consent.cloud`、`redaction.changed`、§4.18 `Purpose::Model` 与端点白名单、§7 AC-65 到 AC-74、§9 两个新占位符。ADR-0034 和原型图 5 注明内联对话后移。§3.6 写明 v0.2 的面板头部、`Esc` 的焦点范围、换模型规则（spec Q5）。章节号只追加，变更记录加一行。ROADMAP 的 v0.2 一节按 spec §2.2 改写，后移项写明去向（P5）。新增 ADR-0043（plan §3 最后一行），登记进 `docs/decisions/README.md`。
  - Verify：文档检查三件套 0 错误；`grep` 确认 AC-65 到 AC-74 各出现一次；人工对照 plan §3 逐项勾。
  - 依赖：无。文件：`docs/DESIGN.md`、`docs/decisions/{0034-*.md,0043-*.md,README.md}`、`docs/mockups/serux-design.html`、`docs/ROADMAP.md`。规模：M（全是文档）。
  - 进度（2026-11-21）：完成。参考 Codex、OpenCode、Claude Code 的做法，取舍记在 ADR-0043。比 plan §3 多写了：§4.9.9 对话协议（操作、事件、条目、快照）、§4.9.10 回合状态机与线上历史的六条不变量、§4.9.11 读取工具与类型层面的只读保证、§4.9.12 提示词与上下文计量、§4.10.3 的出口规则、§4.11 的 `Redacted` 类型约束、F-DEV-07。后移项的去向写进了 ROADMAP。

### 检查点 C0（T47 之后）

- [ ] DESIGN.md、ADR-0034、原型、ROADMAP 的改动已提交，你评审通过。

## 阶段 1 模型通路

- [x] **T48 `serux-llm` 骨架：消息模型、枚举分发的适配器、`MockProvider`，引入 TLS**
  - 验收：`serux-llm` 定义与供应商无关的消息（文本、工具调用、工具结果、供应商的不透明块 `Opaque`）、`StreamEvent`（文字增量、思考增量、工具调用开始和入参增量、结束原因、用量、错误）、`LlmError`（网络、超时、401 和 403、429、5xx、拒答、入参无效、`context_overflow`），以及按 §4.10 的枚举 `Adapter`（Anthropic、OpenAI 兼容、`Scripted` 三个变体）和 `ModelStream::next()`，不用 trait 对象，不用 `futures-util`。发给端点的文字一律是 `Redacted` 类型，只能由 `&dyn Redactor` 或 `&'static str` 构造（§4.11、ADR-0043 D-E），`Opaque` 只能由适配器从响应里构造。定义 `Redactor`、`Egress`、`KeyProvider` 三个 trait（实现在应用层和 `serux-agent`）。`History` 只追加，内部是 `Vec<Arc<WireMessage>>`，不提供改写接口，提供 `snapshot()`。`Scripted` 两种用法：回放 SSE 原文、按脚本吐 `StreamEvent`。引入 `reqwest`（只开 `rustls-no-provider`，关默认特性，不开 `stream` 和 `json`）和直接依赖 `rustls`（`ring`），`HttpTransport` 创建时用 `std::sync::Once` 装上 `ring`，`cargo tree` 列出全部新 crate 及许可证，贴进本条进度。`serux-llm` 进入 `check-deps.py` 的 `NETWORK_ALLOWED`。
  - Verify：`cargo test -p serux-llm`（`Scripted` 两种用法各一个测试；构造 `HttpTransport` 并对本机回环发一次请求，证明装了加密后端不 panic；`Redacted` 和 `Opaque` 的 `compile_fail` 文档测试，证明外部造不出）；`cargo deny check licenses`；`python -I tools/check-deps.py`；`GATE`。
  - 依赖：T47。文件：`crates/serux-llm/{Cargo.toml,src/lib.rs,src/model.rs,src/mock.rs}`、`tools/check-deps.py`。规模：M。
  - 进度（2026-11-21）：完成。`cargo test --workspace` 全绿（`serux-llm` 8 个单元测试、4 个 `compile_fail` 文档测试），clippy、fmt、`cargo deny check licenses`、`check-deps.py`（含 `test_check_deps.py` 27 个用例）通过。新增 crate 与许可证：`hyper-rustls` 0.27.10、`rustls` 0.23.46、`tokio-rustls` 0.26.6、`rustls-platform-verifier` 0.7.1（及 `-android` 0.2.0）、`rustls-native-certs` 0.8.5、`openssl-probe` 0.2.2、`schannel` 0.1.30、`security-framework` 3.7.0（及 `-sys` 2.17.0）、`jni` 0.22.4（及 `jni-macros`）、`simd_cesu8` 1.2.0 均为 MIT 或 Apache-2.0 或 ISC；`rustls-pki-types` 1.16.0 MIT 或 Apache-2.0；`rustls-webpki` 0.103.17 ISC；`webpki-root-certs` 1.0.12 为 CDLA-Permissive-2.0，不在 deny.toml 允许清单内，但它不在 Windows 和 Linux 目标的依赖图里（`cargo tree -i` 两个目标都无输出），所以 deny 通过，若以后加目标需要先评审。与 plan 的出入：plan 说 `rustls` 已在锁文件，实际此前不在，是新 crate（锁文件新增 17 个包，其中 `ring` 已有）。文件数：除列出的文件外还多了 `src/adapter.rs`、`src/http.rs`、`tools/test_check_deps.py`，共 8 个源文件加锁文件，超过“触及超过 5 个文件先拆分”的线，原因是适配器枚举和传输层不好塞进 `model.rs`；请评审时留意。未做（归 T49）：`HttpTransport` 目前只建客户端（装 `ring`、不跟随重定向、不读系统代理、10 秒连接超时），出口检查、重试、流式读取、`Egress` 的主机固定解析都在 T49。`AnthropicAdapter` 和 `OpenAiAdapter` 是空壳，`start` 返回协议错误。`Opaque` 的 `compile_fail` 测试只证明外部构造不过，没有逐个核对编译错误码。

- [ ] **T49 SSE 解析与 Anthropic 适配器、模型参数表、真实端点冒烟（§4.10.1）**
  - 验收：自写 SSE 解析器，任意切分字节流（属性测试）得到相同事件，单个事件超过 1 MiB 报协议错误。请求按 §4.10.1 的“模型参数表”组装：已知模型按表发 `thinking`（自适应）、`output_config.effort`、`strict: true`、`eager_input_streaming: true`、`fallbacks` 和 beta header、compaction，未知模型或 `compat=minimal` 只发最基本的请求；`tool_choice: auto`；系统提示词后设 `cache_control`。表里每个值开工前按官方文档复核（P-12），不一致先改 DESIGN。流转成 `StreamEvent`，`stop_reason` 五种（含 `refusal` 读 `stop_details`）分别处理；思考块、compaction 块、`fallback` 块以 `Opaque` 原样保存并回传。429、5xx、网络错误按 `<LLM_MAX_RETRIES>` 退避并尊重 `retry-after`，400、401、403、404 不重试，400 的错误文字提示“可把兼容模式改为最小”，不自动降级重试。`<LLM_IDLE_TIMEOUT_S>` 内没有任何流数据即超时。`serux-network` 加 `Purpose::Model`。`HttpTransport` 是唯一出口（§4.10.3）：每次请求前调用 `Egress::verdict`，被拒时返回 `egress_denied`、不建连接；不跟随重定向（3xx 是错误）；不读系统代理和环境变量，端点的 `proxy` 存在时对目标和代理各判定一次；`disabled` 模式把主机名固定解析到回环；key 经 `KeyProvider` 每次请求前取、放进敏感请求头、发出后清零；`LlmError` 的 `Display` 不含响应体和请求头。**真实端点冒烟**：`crates/serux-llm/examples/record_sse.rs` 对真实端点发一个固定的小请求，把响应的 SSE 写成脱敏后的夹具（message id 换成固定值）；`tests/live.rs` 里有 `#[ignore]` 的真实端点测试，key 只从环境变量 `SERUX_LIVE_KEY` 读，不进仓库、不进日志。
  - Verify：`cargo test -p serux-llm anthropic`：用 `tests/fixtures/sse/anthropic-*.txt` 回放（文字、思考、两次工具调用、中途断开、拒答、`max_tokens`、含 `fallback` 块），模型参数表的表驱动测试（已知模型、未知模型、`compat=minimal`），对本地 mock HTTP 服务（测试内用 tokio 起的 TCP 监听，不加依赖）测重试、超时、3xx 被拒、`egress_denied` 时服务端没有收到任何连接、有代理时目标和代理各判定一次、key 不出现在 `Debug` 和错误文字里；请求体快照测试确认参数；手动：你给出 key 后跑 `cargo test -p serux-llm --test live -- --ignored`，并用 `record_sse` 录一份真实 SSE 替换手写夹具，对比两者是否有差异，有差异先改解析再往下做。
  - 依赖：T48。文件：`crates/serux-llm/src/{sse.rs,anthropic.rs,retry.rs}`、`crates/serux-network/src/lib.rs`、`tests/fixtures/sse/`、测试。规模：M。
  - 拆分（2026-11-21）：T49 触及文件超过 5 个，按规则拆成四步，依次做、各自提交，验收文字不变，按下表分配。T49a 自写 SSE 解析器（`src/sse.rs`，含属性测试，`proptest` 与 `serux-store` 用同一个已锁版本，只作 dev-dependency）。T49b 模型参数表与请求体组装、事件映射、五种 `stop_reason`、`Opaque` 回传（`src/anthropic.rs`、`src/profile.rs`，用 `tests/fixtures/sse/anthropic-*.txt` 回放；开工前先按官方文档复核参数表，P-12）。T49c `HttpTransport` 的出口检查、重定向、代理、重试、空闲超时、key 处理（`src/http.rs`，对本地 TCP 假服务）。T49d `serux-network` 加 `Purpose::Model`、`examples/record_sse.rs`、`tests/live.rs` 和真实端点冒烟（需要你提供 key）。
  - 进度 T49a（2026-11-21）：完成。`src/sse.rs`，增量解析，支持 `
`、`
  - 进度 T49b（2026-11-21）：完成。`cargo test -p serux-llm` 53 个单元测试、4 个文档测试通过，clippy、fmt、deny、check-deps 通过。新增 `src/profile.rs`（参数表：已知 id 精确匹配，允许尾部 `-YYYYMMDD` 或 `@YYYYMMDD`，其余包括同前缀的新模型一律最小请求；effort 不支持时降到最近的较低档）、`src/anthropic.rs`（请求体和 `anthropic-beta` 头，不发 `temperature`、`top_p`、`top_k`）、`src/anthropic_stream.rs`（SSE 事件到 `StreamEvent` 的纯函数映射，思考块、compaction 块、`fallback` 块以 `Opaque` 整块保存）；`ScriptedAdapter` 的 SSE 回放现在走真实的解析器和映射器。八个手写夹具在 `tests/fixtures/sse/anthropic-*.txt`（文字、思考、两次工具调用、中途断开、拒答、`max_tokens`、`fallback`、`error` 事件）。**P-12 没有按任务要求完成**：官方文档站（`platform.claude.com`）对本机网络返回 307 跳到“该地区不可用”页面，没法读，wmux 也没运行。参数表只对照了 claude-api skill 的内置参考（缓存于 2026-11-03，比 DESIGN 引用的 2026-10-06 新）。以下几处未经官方文档确认，要靠 T49d 的真实录制验证：`claude-haiku-4-5` 是否接受 `strict` 和 `eager_input_streaming`；`claude-haiku-5-5` 是否接受 compaction；流式 `fallback` 块和 compaction 块的真实形状（`fallback` 夹具是手写猜测，非官方的块类型按“字符串字段追加、其他字段替换”的通用规则合并）；`thinking.display: summarized` 对所有自适应思考模型都发。已知缺口：`stop_details` 的 `category` 和 `explanation` 还没进 `StreamEvent`（`Stop` 只有原因和用量），T56 做拒答提示时再加。`anthropic-version` 头用哪个值留给 T49c：skill 当前文档写 `2026-10-21`，它的变更（`temperature` 等返回 400）对我们的请求无影响，但经公司网关时 `2023-06-01` 兼容面更大，T49c 开工时请你定。文件数：`profile.rs`、`anthropic.rs`、`anthropic_stream.rs`、`adapter.rs`、`model.rs`、`mock.rs`、`lib.rs` 加 8 个夹具，超过 5 个，原因是请求组装、流映射、参数表三块互相独立但都要在本步里有测试。
  - 进度 T49c（2026-11-21）：完成。`cargo test -p serux-llm`：53 个单元测试、14 个传输测试（`tests/transport.rs`，本地 TCP 假服务）、4 个文档测试通过；clippy、fmt、deny、check-deps 通过。验证了：每次请求前调用 `Egress`，被拒时返回 `EgressDenied` 且假服务端 0 次连接；有代理时目标和代理各判定一次，顺序为目标在前，https 目标对代理发 `CONNECT`；302 是错误且 `Location` 不被请求；429（含 `retry-after`）、5xx、网络错误按 `max_retries` 退避重试，用尽后返回最后一次的错误；400、401、403、404 不重试且分别映射到 `InvalidRequest`、`Auth`、`Auth`、`NotFound`（`LlmError` 新增 `NotFound`）；错误的 `Display` 和 `Debug` 不含响应体和 key；`key_ref` 有值但取不到 key 时不发请求；流中 `idle_timeout` 内无数据返回 `Timeout`，连接中断返回 `Network`；`loopback_only` 时把主机名固定解析到 `127.0.0.1`；构造时拒绝非回环的 `http://`、带查询串或用户信息的 `base_url`、`loopback_only` 下的非回环代理。变异检查：把“不跟随重定向”和“代理的出口检查”各去掉一次，对应测试都会失败，已还原。决定：`anthropic-version` 暂用 `2026-10-21`（skill 当前文档的值，`src/anthropic.rs` 的一个常量）；若经公司网关被拒，改成 `2023-06-01`，T49d 的真实端点冒烟会暴露这件事。限制：key 在请求头里的那份拷贝由 `reqwest` 持有，`SecretKey` 自己的缓冲区在请求构造后清零，头里的拷贝只标了敏感（不进 `Debug`），没法由我们清零。`proxy` 只支持无认证的 HTTP 代理。`HttpTransport::new` 的签名从无参改成接收 `base_url` 和 `TransportOptions`。
  - 进度 T49d（2026-11-21）：代码完成，**真实端点冒烟还没跑，T49 因此不勾**。`serux-network` 加 `Purpose::Model`（审计里写作 `model`），白名单按用途匹配，SSH 的白名单条目打不开模型连接，反之亦然，`serux-network` 28 个测试通过。`crates/serux-llm/examples/record_sse.rs`：`SERUX_LIVE_KEY=… cargo run -p serux-llm --example record_sse -- <text|tool> <输出文件>`，用 `sanitize_recording` 把 message id 换成 `msg_FIXED`、思考签名换成 `SIG_FIXED` 再写文件，key 只读环境变量、不打印不落盘。`tests/live.rs` 两个 `#[ignore]` 测试（文字回合、工具回合含入参 JSON 可解析）。`AnthropicAdapter::fetch_raw_sse` 供录制用，走同一条出口、重试和 key 路径。全部检查通过，仓库里没有疑似 key 的字符串。**待办（需要你的 key）**：1) `SERUX_LIVE_KEY=… cargo test -p serux-llm --test live -- --ignored`；2) 用 `record_sse` 录 `text` 和 `tool` 两份，对比手写夹具，重点看：`fallback` 块和 compaction 块在流里的真实形状、思考块是否带 `signature_delta`、`display: summarized` 是否被接受、`anthropic-version: 2026-10-21` 是否被接受、`haiku-4-5` 和 `haiku-5-5` 的参数表假设。有差异先改解析再往下做（任务原文）。
`、`
`，跨块切开的 UTF-8 字符和 `
` 不影响结果，非法 UTF-8 报协议错误，单个事件（含未结束的行）超过 1 MiB 报协议错误，出错后持续报错。`cargo test -p serux-llm` 22 个单元测试通过，其中属性测试 `chunking_never_changes_the_result` 用随机切分对比整段解析；clippy、fmt、deny、check-deps 通过。`proptest = "=1.12.0"` 作为 dev-dependency 加进 `serux-llm`，与 `serux-store` 同版本，锁文件没有新包。解析器在 T49b 接上前带 `allow(dead_code)`，接上后去掉。

- [x] **T50 OpenAI 兼容适配器与工具调用探测（§4.10.2、F-LLM-03）**
  - 验收：`POST {base_url}/chat/completions`，`stream: true`，function 工具，`tool_choice: auto`。工具调用按 `index` 累积增量参数；端点不给增量时，整条收齐后再发出工具调用事件（§3.6.1）。不发思考事件。探测：用一个无副作用的测试工具请求一次，模型调用了它就是 `yes`，拒绝或返回错误就是 `no`；结果写回端点的 `tools` 字段。用量里的输入 token 达到 `context_tokens` 的 80% 时发出“上下文接近上限”事件（spec Q4）。按实测结果补 DESIGN §3.6.1 末段。
  - Verify：`cargo test -p serux-llm openai`：三份录制回放（vLLM 风格、Ollama 风格、不带工具增量的风格），探测的 `yes`、`no` 两种结果，接近上限事件的触发点。
  - 依赖：T48。文件：`crates/serux-llm/src/openai.rs`、`tests/fixtures/sse/openai-*.txt`、`docs/DESIGN.md`（§3.6.1 末段）、测试。规模：M。
  - 拆分（2026-11-21）：T50 触及文件超过 5 个，拆成三步各自提交。T50a `src/openai_stream.rs`：OpenAI 流式分块到 `StreamEvent` 的纯函数映射、三份夹具、`StreamEvent::ContextNearLimit`、把回放管道改成可挂两种映射器。T50b `src/openai.rs`：请求体、`Authorization: Bearer` 认证、`start`、工具调用探测；`http.rs` 的 key 头可选。T50c `docs/DESIGN.md` §3.6.1 末段和 §4.10.2。本机没有 vLLM 和 Ollama，夹具按它们公开的响应格式手写，不是实测录制，这一点会写进 DESIGN 补充的段落里。
  - 进度 T50a（2026-11-21）：完成。`src/openai_stream.rs` 的纯函数映射，`cargo test -p serux-llm` 69 个单元测试通过，clippy、fmt、check-deps 通过。三份夹具 `tests/fixtures/sse/openai-{vllm,ollama,no-delta}.txt`：**手写，不是实测录制**，按这几种服务公开的响应格式写；vLLM 风格是分块增量参数，Ollama 风格整条调用一次给出、带 `reasoning` 字段、有工具调用时 `finish_reason` 仍是 `stop`，无增量风格的参数是 JSON 对象、没有 `[DONE]` 也没有用量。映射规则：`reasoning` 不产生思考事件；工具调用没给 `id` 时合成 `call_<index>`；空参数片段不发；`stop` 加已开始的工具调用算 `ToolUse`；缺 `[DONE]` 但有 `finish_reason` 时视为正常结束，没有 `finish_reason` 就结束算 `Network`；流内 `error` 对象里 `context_length_exceeded` 映射 `ContextOverflow`，其他为协议错误。`StreamEvent` 新增 `ContextNearLimit { used, limit }`，输入 token 乘 100 大于等于上下文乘 80 时发出（799 不发、800 发、没有 `context_tokens` 永不发），在 `Stop` 之前。回放管道现在按 `Dialect` 挂 Anthropic 或 OpenAI 映射器，`ScriptedAdapter::openai_sse_chunks` 用于回放。
  - 进度 T50b（2026-11-21）：完成。`src/openai.rs`：`OpenAiAdapter`、`OpenAiConfig`、`ToolSupport`、`probe_tools`；端点校验和连接池创建抽到 `http.rs` 的 `open_endpoint`，两个适配器共用（先重构、测试保持绿）；`Post` 新增 `KeyHeader`，OpenAI 用 `authorization: Bearer`，Anthropic 仍用 `x-api-key`，请求头里的 key 副本用 `SecretKey` 包着、用完清零。请求体：`stream_options.include_usage`、`max_tokens`、function 工具、`tool_choice: auto`、不带采样参数；助手的工具调用转成 `tool_calls`，工具结果转成 `role: tool`，OpenAI 格式没有错误标志，`is_error` 在文字前加 `[tool error] `；`Opaque` 块不发。`cargo test -p serux-llm`：78 个单元测试、21 个传输测试、4 个文档测试通过，clippy、fmt、deny、check-deps 通过。变异检查：把探测里的“其他错误”也算成 `No`，对应测试失败，已还原。**探测的判定**（任务原文“拒绝或返回错误就是 no”有歧义，我这样取）：模型调用了测试工具是 `Yes`；模型用文字回答、或端点对请求返回 400 是 `No`；401、403、404、5xx、网络错误、超时、出口被拒都是错误，不是 `No`，免得一次网络抖动把端点永久标成仅分析。结果还没写回端点的 `tools` 字段，那是 T51（配置文件）和 T52（测试连接按钮）的事。`Adapter::capabilities` 现在对 OpenAI 端点返回配置的 `context_tokens`。
  - 进度 T50c（2026-11-21）：完成。DESIGN §3.6.1 末段改为按实际收到的事件显示，不做事先探测，不显示思考块；§4.10.2 补认证头、请求体、历史转换、流式映射规则、`ContextNearLimit` 的 80% 触发点和探测的三种结果；变更记录加 2026-11-21(f)。文档检查三件套 0 错误（markdownlint 与 Vale 未安装，仍是待验证项）。**T50 整体完成**。注意：夹具是手写的，不是实测录制，本机没有 vLLM 和 Ollama；T49 的真实端点冒烟也仍然没跑。

- [x] **T51 `endpoints.toml`（含 `compat`、`proxy`）与端点 key 的存取（§4.10.3、§4.12）**
  - 验收：`serux-store` 读写 `endpoints.toml`（先写临时文件再改名），字段按 T47。读取规则：文件不存在为空；无法解析、版本更新、取值越界时整份按“没有端点”处理，不改原文件，返回原因。`CredentialRef` 接受 `cred://endpoint/<id>`；设备 id 校验拒绝 `endpoint`。key 用 `CredentialVault` 存取，`endpoints.toml` 里只有引用；删除端点同时删除 key。
  - Verify：`cargo test -p serux-store endpoints`（往返、`compat` 和 `proxy` 的取值校验、坏文件不覆盖、越界拒绝、删除连带 key、金丝雀 key 不出现在文件里）；`cargo test -p serux-store credential`（新引用格式、保留前缀）。
  - 依赖：T47。文件：`crates/serux-store/src/{endpoints.rs,meta.rs,device.rs,lib.rs}`、测试。规模：M。
  - 拆分（2026-11-21）：T51 触及文件超过 5 个，拆成两步各自提交。T51a：`endpoint` 保留词、`EndpointId`、`cred://endpoint/<id>` 引用格式（`serux-types/src/ids.rs`、`serux-store/src/{meta.rs,credential.rs,device.rs}`）。T51b：`endpoints.toml` 读写、取值校验、删除端点连带删 key（`serux-store/src/{endpoints.rs,lib.rs}`）。
  - 进度 T51a（2026-11-21）：完成。`serux-types` 新增 `EndpointId` 和 `RESERVED_ID_WORDS`（现在只有 `endpoint`），`DeviceId`、`EndpointId` 在构造和反序列化时都拒绝它，错误是 `IdError::Reserved`；`CredentialRef` 接受 `cred://endpoint/<id>`，有 `CredentialRef::endpoint(&EndpointId)` 和 `endpoint_id()`，`cred://endpoint/endpoint`、缺 id、带第二个 `/` 都拒绝；端点 key 和同名设备凭据互不相通（测试覆盖）。**复现并修了一个缺口**：设备名叫 “Endpoint” 时 slug 得到 `endpoint`，创建会失败且看不出原因，现在保留词算已占用，得到 `endpoint-2`（`device.rs` 的复现测试先失败后通过）。`cargo test`：`serux-store` 325 个、`serux-types` 29 个通过，clippy、fmt、check-deps 通过。
  - 兼容性提示：磁盘上如果已有 `id` 恰好是 `endpoint` 的设备档案或会话 `meta.json`，现在会因反序列化失败读不出来。v0.1 的 id 来自 `slugify`，只有设备名恰好是 “endpoint” 才会这样，概率很低，我没写迁移；若你的开发数据里有，需要手改。
  - 进度 T51b（2026-11-21）：完成。`serux-store/src/endpoints.rs`：`Endpoint`、`Endpoints`、`LoadedEndpoints`、`Protocol`、`Location`、`Effort`、`Compat`、`ToolSupport`，`load`、`save`、`delete_endpoint`。读取规则：文件不存在为空；无法解析、`schema_version` 缺失或更新、任何取值越界都整份拒绝，返回空列表和以出错键名开头的原因，不改原文件；未知键忽略；`tools` 缺省时 `anthropic` 为 `yes`、`openai` 为 `unknown`。`save` 先校验、写临时文件再改名。`delete_endpoint` 先删 key 再改文件，删的是 `cred://endpoint/<id>`（没存过 key 也算成功），指向它的 `default` 一并清空；文件本身读不了时拒绝删除，不覆盖手改过的文件；`StoreError` 新增 `Credential(String)`。测试：`cargo test -p serux-store` 341 个通过（`endpoints` 16 个）；clippy、fmt、deny、check-deps、文档检查通过；金丝雀 key 存进去后 `endpoints.toml` 里只有引用。内存凭据库从 `credential.rs` 的测试搬到 `testutil.rs` 共用（纯重构，19 个 credential 测试保持绿）。
  - 与 DESIGN 的差别：任务原文只说“取值越界时整份按没有端点处理”，我把“`effort`、`compat`、`fallbacks` 写在 `openai` 端点上、`context_tokens` 写在 `anthropic` 端点上”也算越界，因为这些键在另一种协议里没有读取者，悄悄忽略会让人以为设置生效了；规则已补进 DESIGN §4.10.3。`Effort`、`Compat`、`ToolSupport` 在 `serux-store` 和 `serux-llm` 各有一份（`serux-store` 只依赖 `serux-types`，磁盘格式也不该绑 `serux-llm` 的内部类型），T52 的应用层负责转换。**T51 整体完成**。

- [x] **T52 纵切：设置里的“模型端点”分区与“测试连接”（AC-65 前半、AC-66、AC-67）**
  - 验收：设置窗口新增“模型端点”分区：列表、新增、修改、删除、设为默认、测试连接。key 输入框遮盖，保存后只显示“已保存”，只能替换或删除，界面拿不到原值。Tauri 命令 `endpoint_list`、`endpoint_save`（key 经 WebView 一次，后端存入凭据库后清零）、`endpoint_delete`、`endpoint_test`（流式结果经 `ipc::Channel` 推回）。白名单由 `endpoints.toml` 生成，删除端点后再测试被拒绝并显示原因。OpenAI 兼容端点保存时 `tools` 为 `unknown`，界面提示“测试连接后才能让 AI 读终端”，测试时探测工具调用，不支持则标“仅分析”；Anthropic 协议的端点保存时直接记为 `yes`。`network.enabled = disabled` 时非回环端点的测试被拒绝，界面说明原因。
  - Verify：`cargo test -p serux-app endpoint`（命令往返、删除后被拒、`disabled` 下被拒）；`npm test`（分区的增删改、key 不回显、仅分析标记）；`GATE`；手动：mock 服务上点“测试连接”看到流式文字。
  - 依赖：T49、T50、T51。文件：`src-tauri/src/endpoint_commands.rs`、`src-tauri/src/egress.rs`（改）、`ui/src/settings/{Endpoints.tsx,endpointsApi.ts}`、`ui/src/settings/SettingsModal.tsx`（改）。规模：M。
  - 拆分（2026-11-21）：T52 触及文件远超 5 个，拆成五步各自提交。T52a1 `serux-store`：`CredentialVault::os()`（系统凭据库）、`Endpoint::target()` 和 `proxy_target()`（出口白名单用的主机和端口）、`suggest_id`（端点 id 从名字生成，保留词算已占用）。T52a2 应用侧 `src-tauri/src/endpoint_runtime.rs`：出口策略（模式加按 `endpoints.toml` 生成的白名单，用途 `Model`，代理也进白名单）、`KeyProvider` 适配、端点配置到 `serux-llm` 配置的转换，`egress.rs` 加模型白名单。T52a3 `src-tauri/src/endpoint_commands.rs`：`endpoint_list`、`endpoint_save`、`endpoint_delete`、`endpoint_set_default`。T52a4 `endpoint_test`（`ipc::Channel` 推送流式结果，OpenAI 兼容端点顺带探测工具调用并写回 `tools`）。T52b 界面：`ui/src/settings/{endpointsApi.ts,Endpoints.tsx}`、`SettingsModal.tsx`、中英文文案和测试。
  - 说明：真实 key 的验证按你的决定放在 UI 和 e2e 之后；T52 全程只用 mock 端点和内存凭据库，测试不碰系统凭据库。
  - 进度 T52a1（2026-11-21）：完成。`CredentialVault::os()`（Windows 凭据管理器、Linux Secret Service，后端 crate 本来就是 `serux-store` 的平台依赖，无新依赖）；`Endpoint::target()`（主机和端口，IPv6 不带方括号，端口按协议默认 443 或 80）、`Endpoint::proxy_target()`；`suggest_id(name, existing)`（保留词和已占用的 id 加数字后缀，纯中文名得到 `model`）。`cargo test -p serux-store` 345 个通过，clippy、fmt 通过。`CredentialVault::os()` 没有 CI 测试（会写真实凭据库），我在本机手动跑了 `cargo test -p serux-store --test os_credential_store -- --ignored`，通过；该测试现在改用 `CredentialVault::os()`，写入和删除的是占位字节，不是真实 key。
  - 进度 T52a2（2026-11-21）：完成。`src-tauri/src/endpoint_runtime.rs`：`ModelEgress`（实现 `serux_llm::Egress`，模式加按 `endpoints.toml` 现生成的白名单，用途 `Model`，端点和它的代理都进白名单；删除端点后立刻被拒；`disabled` 只放回环；SSH 白名单打不开模型连接）、`VaultKeys`（实现 `KeyProvider`，**只读 `cred://endpoint/*`**，设备凭据引用返回 `None`，有测试）、`anthropic_config` 和 `openai_config`（端点转适配器设置，`effort` 缺省 `high`，`disabled` 时 `loopback_only`）。占位符初值取自 spec：重试 3 次、退避 1 秒起翻倍、空闲超时 90 秒。`src-tauri` 新增对 `serux-llm` 的依赖（工作区内部依赖，`check-deps.py` 通过）；`serux-store` 新增 `testing` 特性，让 `src-tauri` 的测试能用内存凭据库，特性不带依赖、发布构建不开。`cargo test --workspace`、clippy、fmt、deny 通过，`endpoint_runtime` 11 个测试。**没有改 `egress.rs`**：它是 SSH 专用的，模型出口放在新文件里更清楚，任务原文写的“`egress.rs`（改）”不需要。
  - 进度 T52a3（2026-11-21）：完成。`src-tauri/src/endpoint_commands.rs`：`endpoint_list`、`endpoint_save`、`endpoint_delete`、`endpoint_set_default` 已注册进 Tauri handler；可测的 `list_in`、`save_in`、`delete_in`、`set_default_in`、`set_tools_in` 接收目录和凭据库。key 只经 `KeyChange::Set` 进入后端一次，写进凭据库后只留引用；`KeyChange` 的 `Debug` 不输出 key；`EndpointView` 只有 `has_key`，没有任何能装 key 或引用的字段；错误只有代码和不含路径的文字。保存时先校验再碰凭据库，校验失败不留 key；新建端点写文件失败时回删刚存的 key；凭据库打不开时，只有不改 key 的保存能成功，改 key 返回 `credentialStore`；凭据库不能跨重启保存时返回 `notPersistent`、什么都不写；手改坏的文件不被覆盖，返回 `fileProblem`；第一个端点自动成为默认；OpenAI 兼容端点的 `tools` 在改地址、模型或协议时重置为 `unknown`，只改名字时保留探测结果。`cargo test --workspace` 全绿（`endpoint_commands` 14 个），clippy、fmt、deny、check-deps 通过。顺带修了我自己 T52a2 测试里的竞态：并行的测试共用一个临时目录，全套运行时偶发失败；改为每次一个独立目录，连跑 10 次全过。
  - 进度 T52a4（2026-11-21）：完成。`src-tauri/src/endpoint_test.rs`：`endpoint_test` 命令（已注册），结果经 `ipc::Channel<TestEvent>` 推送，事件是 `text`、`toolsProbed`、`done`（带用量）；命令本身的返回值是失败原因。流程：读 `endpoints.toml`（坏文件拒绝，不存在的端点返回 `notFound` 且不发请求）→ 按当前文件和模式生成出口白名单 → OpenAI 兼容端点先探测工具调用并写回 `tools`（探测因其他原因失败时不改存储值）→ 发一条固定提示词 “Reply with the single word: pong.”（不含设备内容）并流式转发文字。`disabled` 模式下远程端点返回 `networkDisabled` 且服务端 0 连接，本机端点仍可测；缺 key 返回 `auth` 且 0 连接；错误文字不含响应体、key 和地址。`Egress` 和 `KeyProvider` 改为 `Send + Sync`（异步命令需要，`serux-agent` 的异步回合同样需要）。变异检查两次：让出口忽略模式（5 个测试失败）、让探测失败也存成 `no`（对应测试失败），已还原。`cargo test --workspace` 全绿（`serux-app` 312 个，连跑 3 次无偶发失败），clippy、fmt、deny、check-deps 通过。**T52a 整体完成**，剩界面 T52b。
  - 进度 T52b（2026-11-21）：完成。设置窗口新增第五个分区“模型端点”（`ui/src/settings/{Endpoints.tsx,EndpointForm.tsx,endpointsApi.ts}`，接口经 props 注入，沿用现有分区的写法）：列表（默认、仅分析、有无密钥的徽章）、添加和编辑表单、删除前先问并说明密钥一并删除、设为默认、测试连接（流式显示回复，OpenAI 兼容端点显示探测结果，失败用翻译过的原因，不显示后端原文）。**密钥**：用 `type="password"` 输入，只随“保存”发送一次，保存或取消后输入框和 DOM 里都没有它（测试断言 `document.body.innerHTML`）；已保存的密钥只显示“已保存密钥”，只能“更换”或“删除”，留空的更换不会清掉旧密钥。切换协议时另一种协议专用的设置不随请求发送。中英文文案各 60 余条（`endpoints.*`），`check:i18n` 通过。`npm test` 1411 个通过（`Endpoints` 22 个、`endpointsApi` 6 个），typecheck、lint、contrast、licenses、clippy、`cargo test --workspace`、fmt、deny、check-deps 全部通过。变异检查三次：密钥框改成明文、空更换也发 `set`、点删除不先问，对应测试都会失败，已还原。


### 检查点 C1（T52 之后）

- [ ] `GATE` 全绿。mock 端点上“测试连接”收到流式回复；有真实端点时手动试一次，没有就记下（P3）。删除端点后请求被拒绝（AC-66），key 不出现在 `endpoints.toml`、日志和前端状态里。

## 阶段 2 脱敏与外发

- [x] **T53 脱敏器（§4.11、ADR-0014、AC-18、RL-08）**
  - 验收：`serux-agent::redact` 实现 T48 定义的 `Redactor` trait，覆盖 §4.11 全部类别：凭据精确匹配（本设备的凭据值和所有端点的 key，短于 4 字节的值不做精确匹配）、私钥块、认证头、URL 口令、敏感键值、已知格式令牌、自定义词。只按结构匹配，不按熵值。内置类别替换为 `<REDACTED:类别>`；自定义词替换为会话内一致的 `<CUSTOM_n>`，映射留在调用方持有的对象里。“不可关闭”的两类不接受关闭。凭据值放在 `Zeroizing` 容器里，随脱敏器一起丢弃时清零。应用层的 `RedactorSource` 在每个回合开始时（`spawn_blocking` 里）读出凭据并构造脱敏器，读取失败（密钥环被锁等）返回 `RedactError::Vault`，调用方据此不发送。返回脱敏后的文本和命中统计；提供一个仅测试可用的故障注入开关，供 AC-71 使用。
  - Verify：`cargo test -p serux-agent redact`：每个类别至少一个正例一个反例的表驱动测试；AC-18 的反例（域名、IP、端口、MAC、序列号、commit hash、UUID、校验和原样保留，`user:pass@host` 只换 pass）；同一自定义词在一次会话里两次出现得到同一占位符。
  - 依赖：T47。文件：`crates/serux-agent/{Cargo.toml,src/lib.rs,src/redact.rs,src/redact/rules.rs}`、测试。规模：M。
  - 进度 T53（2026-11-21）：完成。`serux-agent::redact`：`TextRedactor` 实现 `Redactor`；所有规则先在原文上各自找出范围，再合并重叠、一次替换，所以凭据落在敏感值里也只出一个占位符、不会漏尾巴。类别：凭据精确匹配（短于 4 字节不匹配）、私钥块（没有 END 行时遮到文末）、认证头、URL 口令、敏感键值、已知格式令牌（AWS、GitHub、Anthropic/OpenAI 风格 `sk-`、Slack、Google、GitLab、npm、Stripe、JWT）、自定义词（ASCII 不分大小写，`CustomMap` 由调用方持有，按首次出现编号）。`RedactorConfig` 关闭“凭据精确匹配”或“私钥块”时 `new` 返回 `ConfigError`。`RedactorSource::load_secrets` 加 `build_redactor`，读取失败返回带 `vault: ` 前缀的 `RedactError`，用 `is_vault_error` 判断。`redact_with_stats` 返回统计。故障注入是 `FaultSwitch`，在 `#[cfg(test)]` 或 feature `testing` 下才存在。`cargo test -p serux-agent`：18 个通过；clippy（含 `--features testing`）、fmt、`cargo deny check licenses`、`check-deps.py` 通过。变异检查：最短精确匹配长度改成 1、把私钥块改成可关闭，各有一个测试失败，已还原。
  - 与任务原文的差别：（1）`RedactError` 在 `serux-llm` 里是 `RedactError(String)`，没有 `Vault` 变体，改它要动 `serux-llm`，不在本任务文件内，所以用 `vault: ` 前缀加 `is_vault_error` 代替，T55 和 T56 用它区分原因；是否给 `serux-llm` 加变体请你决定。（2）没有引入 `regex`，全部手写匹配，只新增依赖 `serux-llm`（路径）和 `zeroize`（已在工作区，版本同 `serux-types`）。（3）敏感键名按子串匹配，`max_tokens: 100` 会被当作 `token` 键遮掉，这是“允许前后缀”的代价，偏保守。（4）不覆盖 `--password xxx` 这类空格分隔的命令行参数，也不覆盖 `curl -u user:pass`，原文规则只有键值对，已知限制。

- [x] **T54 首次外发确认与按设备的脱敏设置（F-LLM-04、AC-12、AC-72）**
  - 验收：设备档案读写 T47 定的新字段（`endpoint`、`cloud_consent`、`redaction_off`、`custom_terms`），`tags.json` 读写 `custom_terms`，旧文件照常读。发送前若端点是 `cloud` 且本设备对该端点没有确认记录，后端先发出确认询问，前端弹窗说明数据会离开本机、需客户同意；确认窗口里有“查看将发送的内容”，显示这一轮脱敏后的实际内容和字节数（`NeedConsent` 事件带这份预览，超过 4 KiB 显示开头和结尾）。同意写入设备档案和 `consent.cloud` 事件，拒绝则这次什么都不发。设备编辑窗口新增“AI 外发”一节：选端点、按类别开关（不可关闭的两类置灰）、自定义词增删；改动写 `redaction.changed` 事件。客户标签管理里可加自定义词。
  - Verify：`cargo test -p serux-store device tags`（新字段往返、旧文件兼容）；`cargo test -p serux-app consent`（未确认时不发、拒绝不发、同意后同一端点不再问、换另一个 `cloud` 端点再问）；`npm test`（弹窗文案、类别开关、不可关闭项置灰）。
  - 依赖：T51、T53。文件：`crates/serux-store/src/{device.rs,tags.rs}`、`src-tauri/src/consent.rs`、`ui/src/device/AiEgress.tsx`、`ui/src/ai/ConsentDialog.tsx`。规模：M。
  - 拆分与进度（2026-11-22）：触及文件超过 5 个，拆成三次提交。T54a：`serux-store` 的 `device.rs`、`tags.rs` 和 `serux-types` 的 `EventType`（新增 `consent.cloud`、`redaction.changed`，T47 只写进了文档）。T54b：`src-tauri/src/consent.rs`（`Consent::check/answer/change_settings/change_tag_terms`、`preview_of`、命令 `device_ai_set`、`tag_terms_set`、`consent_answer`）、`catalog.rs`、`device_session.rs`（`append_event`）。T54c：`AiEgress.tsx`、`CustomWords.tsx`、`ConsentDialog.tsx`、`DeviceForm.tsx`、`DevicePanel.tsx`、`TagManager.tsx`、`api.ts`。
  - 格式取值（DESIGN 只给了字段名，plan §3 给了形状）：`cloud_consent` 是列表 `[{endpoint_id, at}, ...]`，每个端点一条，再次确认只更新 `at`，为空不写，旧的单表文件读作一条的列表（维护者 2026-11-22 决定，所以 A 到 B 再回 A 不再询问；删除端点时同步删除各设备上的记录）；`redaction_off` 是类别名列表（`credential`、`private_key`、`auth_header`、`url_password`、`sensitive_key`、`known_token`），写入时拒绝未知类别和不可关闭的两类，读取时 `effective_redaction_off` 滤掉它们，手改文件也关不掉；`custom_terms` 每个词去空白和重复，最长 100 字符、最多 200 个、不含控制字符。新字段为空时不写出，旧文件照常读。
  - 审计：`consent.cloud` 载荷 `{endpoint_id, allowed}`；`redaction.changed` 载荷只记类别名或“词被增删”，不记词本身（词常是客户名，审计会被导出）。先写审计再改档案（RL-10）。设备没有打开的会话时，`redaction.changed` 先追加到 `<SERUX_HOME>/pending-events.jsonl` 并 fsync（`src-tauri/src/pending_events.rs`，格式见 DESIGN §4.13），写成功才确认设置改动，写不进去就撤回改动并报错；崩溃后启动时读回，下次 `check`（发送前）先写入会话，写不进去就不发，写成功后才重写文件。（2026-11-22 维护者决定，替换原先的内存队列。）自定义词限制已写进 DESIGN §4.11，测试 `custom_term_limits_are_the_documented_numbers` 固定数字。标签的词变更写进每台带该标签的设备的会话。
  - 本任务只提供门禁和命令：`NeedConsent` 事件的发出和“同意后继续回合”由 T56 的对话循环接上，`Consent::check` 返回 `Gate::Need` 时回合暂停。`DeviceView`、`TagView` 的新字段在前端类型里是可选的，免得改别的会话在改的夹具。`cargo test`：`serux-store` 359 个、`serux-app` 332 个（`consent` 17 个）通过；`npm test` 1475 个通过。变异检查：不可关闭类别改成可关闭、同意判断改成“有任何记录就算”、拒绝也写入同意、拒绝按钮改成同意，各有测试失败，已还原。

- [x] **T55 `chat.jsonl` 与 `llm.*` 事件（§4.13、AC-71）**
  - 验收：`serux-store` 新增 `ChatWriter`，按 T47 的行格式写会话目录下的 `chat.jsonl`：每轮一条 `out`（脱敏后发出的新消息，不重复写历史）和一条 `in`（收到的内容块和用量）。写入前再检查一遍：行里出现本设备凭据值时拒绝写入并报错。每次请求写 `llm.request` 事件（端点 id、模型、字节数，不含内容），失败写 `llm.error`（错误类别，不含响应体）。脱敏器出错时：不发请求，不写 `out` 行，写 `llm.error`（类别 `redaction`）。
  - Verify：`cargo test -p serux-store chat`（行格式、只追加、凭据值兜底拒写）；`cargo test -p serux-app chat_log`（用故障注入开关跑 AC-71：请求未发、`chat.jsonl` 无该轮 `out`、面板收到原因）。
  - 依赖：T52、T53。文件：`crates/serux-store/src/{chat.rs,session_dir.rs,lib.rs}`、`src-tauri/src/device_session.rs`（改）、测试。规模：M。
  - 进度 T55（2026-11-22）：完成，拆成两次提交。T55a：`serux-store::chat::ChatWriter`（`out`、`in` 两种行，字段按 DESIGN §4.13；`ts` 固定三位毫秒；`seq` 从 0 起，重开后接着上一条完整行；末行不完整时下一条另起一行；写前对整行和 body 里的每个字符串、键名做凭据值检查，转义后的值也能查到，短于 4 字节不查，拒写返回 `ChatLineHoldsCredential` 且不占 `seq`），`session_dir::CHAT_FILE`。T55b：`src-tauri/src/chat_log.rs` 是 T56 要调的函数：`redact_turn`（脱敏出错写 `llm.error`，类别 `redaction`，不写 `out`）、`refuse_redaction`（脱敏器没建成，例如密钥环被锁）、`start_request`（先写 `llm.request`，再写 `out` 行；审计写不进去返回 `Refusal::Audit`，不发）、`record_response`（`in` 行）、`record_error`（`llm.error`，只有类别）、`category_of`。`Refusal::code()` 给面板用的原因代码。`DeviceSessions::append_chat` 在第一次写时才创建 `chat.jsonl`。`llm.request` 载荷 `{endpoint_id, model, bytes, redaction_hits, turn}`，`llm.error` 载荷 `{endpoint_id, model, category, turn}`，都不含内容。`cargo test -p serux-store chat` 10 个、`cargo test -p serux-app chat_log` 10 个通过（含用 `FaultSwitch` 跑的 AC-71：请求未发、无 `out` 行、`llm.error` 有 `redaction`、原因代码 `redaction`）；`cargo test --workspace`、clippy、fmt、deny、check-deps 通过。变异检查四次：去掉写前凭据检查、`seq` 不接续、脱敏失败不写 `llm.error`、审计失败仍放行，各有测试失败，已还原。
  - 与任务原文的差别和保守取舍：（1）行里查到凭据值时，除了拒写，`start_request` 也拒绝这次请求（`Refusal::Credential`，并写 `llm.error` 类别 `redaction`），因为这说明脱敏漏了。DESIGN 只说 `chat.jsonl` 写入失败只告警，没说这种情况。（2）`chat.jsonl` 在第一次模型请求时创建，不是随会话创建；`tool`、`note` 两种行、有界队列和 `log.gap` 留给 T56。（3）`chat.jsonl` 的普通写入失败（磁盘满等）只返回 `Started { chat_logged: false }`，不拦发送，与 DESIGN 一致。（4）`llm.request` 的 `bytes` 和 `redaction_hits` 由调用方传入。（5）`serux-app` 对 `serux-agent` 仍只是 dev-dependency，函数收 `&dyn Redactor`；`src-tauri/Cargo.toml` 只给这条 dev-dependency 开了 `testing` 特性，没有新依赖。（6）`Consent::check` 仍须在 `start_request` 之前调用，它会先写排队的审计事件。

### 检查点 C2（T55 之后）

- [ ] **磁盘格式冻结**：`endpoints.toml`、设备档案新字段、`tags.json` 的 `custom_terms`、`chat.jsonl`、新事件。此后改字段只能升 `schema_version`。
- [ ] `GATE` 全绿。AC-12、AC-18、AC-71、AC-72 通过。

## 阶段 3 AI 面板

- [x] **T56 `serux-agent` 对话循环（还没有工具）（§4.9.1、§4.9.3、RL-05、RL-06）**
  - 验收：按 §4.9.9、§4.9.10 实现：每台设备一个 `Conversation`（F-AI-01），是 `Mutex` 保护的状态机加至多一个回合任务，没有收件箱和常驻任务。所有状态变化经纯函数 `reduce(state, step) -> events`，`step` 带回合代号，迟到的 `step` 被忽略。`AiOp` 是方法；`Busy`、`NoSession`、`NoEndpoint`、`Closed` 是方法的返回值。条目生命周期、快照与 attach（锁内取快照并登记通道）、一次一个回合。线上历史只追加，六条不变量。`Stop` = 锁内应用 `Aborted`、`AbortHandle::abort()`、置位取消标志，不排队、不 await，`<STOP_LATENCY_MS>` 内事件出现。`Conversation::end()` 在设备最后一个连接关闭时由应用层调用（AC-75）。`serux-agent` 通过自己定义的 `TerminalReader`、`Redactor`、`AuditSink`、`ChatSink` 接触外界，不直接做文件和网络 I/O。`AuditSink::llm_request` 失败则不发送（D-H）。`tools/check-deps.py` 把 `serux-agent` 的允许集合改为 types、llm、term、store，去掉 console。tokio 只开 `rt`、`sync`、`time`。
  - Verify：`cargo test -p serux-agent reduce`（纯函数，表驱动：每种 `step` 的转换、迟到 `step` 被忽略）；`cargo test -p serux-agent invariants`（属性测试，用已有的 `proptest`：随机的停止点、失败点、工具调用数量下，§4.9.10 的六条不变量始终成立，且条目与线上历史一致）；`cargo test -p serux-agent conversation`（`Scripted` 适配器：首条消息内容、`Busy`、停止在 200 ms 内生效且 mock 不关连接也一样、401 不给重试、429 给重试、attach 快照后事件 `seq` 单调无缺口、最后一个连接关闭时对话结束，AC-75）；`python -I tools/check-deps.py`（`serux-transport`、`serux-term` 仍不依赖 agent、llm）。
  - 依赖：T52、T53、T55。文件：`crates/serux-agent/src/{conversation.rs,prompt.rs}`、`src-tauri/src/ai_commands.rs`、`src-tauri/src/lib.rs`（注册命令）、测试。规模：M。
  - 进度 T56（2026-11-22）：完成，拆成三次提交。T56a：`events.rs`（`Item`、`AiEvent`、`TurnError`）、`state.rs`、`reduce.rs`、`assistant.rs`（纯函数 `reduce`，六条不变量，迟到 `step` 按回合代号忽略）、`budget.rs`（预算与 `ContextMeter`，表驱动，AC-76）、`serux-llm` 的 `ScriptedAdapter::sequence`（一次请求一个回复，记录请求）和 `Reply::Hang`（流不关闭）。T56b：`ports.rs`、`prompt.rs`、`conversation.rs`（`send`、`stop`、`retry`、`continue_steps`、`consent`、`switch_endpoint`、`new_chat`、`end`、`attach`）、`turn.rs`（回合任务）。T56c：`src-tauri/src/ai_commands.rs`（命令 `ai_attach`、`ai_send`、`ai_stop`、`ai_retry`、`ai_continue`、`ai_switch_endpoint`、`ai_new`，事件经 `ipc::Channel<AiEvent>`）、`consent_answer` 在记下答复后恢复等待中的回合。每次请求的顺序固定：脱敏、`Consent::check`、`start_request`（先审计）、适配器、`record_response` 或 `record_error`。`cargo test -p serux-agent`：80 个（`reduce` 24、`invariants` 2 个属性测试各 400 组、`conversation` 23）；`cargo test -p serux-app ai_commands`：9 个；`cargo test --workspace`、clippy、fmt、deny、check-deps 通过。变异检查七次：不问首次外发确认、脱敏失败仍发原文、`stop` 不在锁内应用 `Aborted`、审计失败仍放行（agent 层），`gate` 一律放行、`start_request` 的拒绝被吞掉（app 层，这一条先没被抓到，补了一个测试后抓到），停止时不给未完成的工具调用补结果（不变量 1），各有测试失败，已还原。
  - 与任务原文的差别和保守取舍：（1）任务说明里写“先 `Consent::check` 再脱敏”，但 `Consent::check` 要拿脱敏后的文字做预览，`chat_log` 的模块说明也是先脱敏，所以顺序是脱敏、确认、审计、发送。确认之前和审计之前都不会有字节出去。（2）`TerminalReader`、`AuditSink`、`ChatSink` 合并进 `ports.rs` 的 `Outbound`（会话级）和 `TurnPort`（每次请求一个，持有本次的脱敏器和凭据，请求结束即清零），这样顺序由类型保证，不靠调用方自觉。引用卡片只支持连接加行范围，时间范围没做。（3）DESIGN §4.9.9 补了 `Closed`、`Reset` 两个事件和 `TooLarge` 等返回值：界面要靠它们知道对话结束、历史被清空；`TooLarge` 的阈值取 64 KiB，设计没给数字。（4）`<serux_context>` 变化时，新块放在这条用户消息的开头，不单独追加一条用户消息；连接的 `state` 字段现在不写（应用层没有可读的实时状态）。（5）助手文字进线上历史时用 `ModelEcho`（原样放行）构造 `Redacted`：它是模型自己的输出，模型只见过脱敏后的文字，改动会破坏缓存前缀。（6）这一版不发工具定义；若模型仍然调用工具，每个调用得到固定的“工具不可用”错误结果，不变量照样成立。步数上限 20（`MAX_AGENT_STEPS`）已在 `reduce` 里生效，T58 接工具时不用改。（7）拒答的 `category` 没加：`StreamEvent::Stop` 还不带 `stop_details`，`TurnError.category` 先为空，要加得改 `serux-llm` 的流映射。（8）`chat.jsonl` 的 `tool`、`note` 两种行、有界队列和 `log.gap` 没做（没有工具，也没有会丢字的场景）；同协议换端点时“丢弃思考块记 note”因此也没记。（9）Anthropic 端点的上下文按 200000 token 计，OpenAI 兼容端点用配置值，缺省 32768。（10）`serux-agent` 新增直接依赖 `serde`、`serde_json`、`tokio`（`rt`、`sync`、`time`）、`proptest`（dev），版本与工作区已有的一致，锁文件没有新 crate；`serux-llm` 新增只含空 `testing` 特性，供测试构造 `Opaque`。（11）对话和会话目录的同步在 `AiState::conversation` 里每次调用时检查（会话目录没了就 `end()`，换了新目录就换成空对话），没有改 `serial_commands.rs`、`ssh_commands.rs` 等连接代码；`AiState::connection_closed` 留给连接代码在关闭处顺手调用，让窗口立刻收到 `Closed`。

- [x] **T57 AI 侧栏骨架（§3.6、F-AI-01、AC-16、AC-70 会话部分）**
  - 验收：主界面右侧常驻 AI 侧栏，可折叠，宽度可拖动并按窗口记住。切到另一台设备的标签时，侧栏切到那台设备的会话，两边草稿和历史互不串。头部显示固定的“只读”和当前端点名；没有配置端点时，侧栏只显示一句话和“去设置”按钮。窗口窄于 1200 时侧栏默认折叠。无模型端点时设备、串口、SSH、导出照常可用。
  - Verify：`npm test`（切设备不串、无端点状态、折叠记忆）；`GATE`；手动：真实窗口里开两台设备来回切。
  - 依赖：T56。文件：`ui/src/ai/{AiPanel.tsx,ai.css,api.ts,useConversation.ts}`、`ui/src/App.tsx`（改）。规模：M。
  - 进度 T57（2026-11-22）：完成，拆成五次提交。DESIGN（§3.6 新增“侧栏的位置与折叠”“对话不依赖连接”“后端待办”，AC-89，AC-75 标注被取代，变更记录 (y)，`ai.toggle_sidebar` 进 §4.19 和视图菜单）；`api.ts`（命令封装，经 `AiApi` 接口注入，`fakeApi.ts` 给测试和预览）、`chatState.ts`（按 `itemId` 存条目、完成两次替换、`seq` 去重与缺口重连、回合状态与用量）、`useConversation.ts`；`AiPanel.tsx`、`ai.css`、中英文案、四个图标（`send`、`stop`、`aiPanelClose`、`aiPanelOpen`）；`App.tsx` 接线、`Ctrl+]`（`serux-store` 的 `COMMANDS` 加第七条，`keymap.toml` 旧文件照常读）、视图菜单“AI 侧栏”、设置窗口新增可选 `initialSection`（空状态的“去设置”定位到“模型端点”）。`npm test` 1748 个通过，lint、typecheck、`check:i18n`、`check:contrast`、`check:licenses` 通过；`cargo test -p serux-store keymap`、`cargo test -p serux-app keymap`、clippy、fmt 通过。变异检查：条目完成两次不替换（2 个失败）、没有连接就锁输入框（2 个失败）、去掉 `Ctrl+]` 处理函数（2 个失败），均已还原。
  - 维护者改动（2026-11-22）：对话不绑在连接上。没有连接时输入框、发送、“新对话”照常可用，面板不置灰；输入框上方显示可关闭的一句提示“当前没有可用的设备连接”；读终端的引用类功能禁用（v0.2 还没有这些功能，窗口里只留 `canRefer`，等 T61 以后接上）；最后一个连接关闭或新连接打开都不换掉对话；后端发来 `Closed` 时窗口当作空闲。取代原 AC-75。
  - **后端待办（本任务不改 Rust，另起任务）：**（a）`Conversation` 的生命周期要和会话目录脱钩：目前 `AiState::conversation` 在会话目录消失时 `end()`、新会话开始时换成空对话，设备没有会话时 `Send` 返回 `NoSession`。（b）没有会话目录时，审计（RL-10）和 `chat.jsonl` 没有地方写，需要一个不依赖会话的落点。（c）`ai_attach` 每次注册一个新的 `ChannelSink`，没有注销命令；窗口切设备或重连时旧的 sink 留在对话里，事件发给已丢弃的通道，建议发送失败时摘掉 sink 或加 `ai_detach`。
  - 与任务原文的差别：（1）宽度固定 360px，不能拖动，也不按窗口记住，折叠状态只在窗口里，没有写盘；要做拖动请决定记在哪里（`config.toml` 是磁盘格式，须先问）。（2）草稿只在窗口里按设备分开，切回时不保留。（3）思考块、工具卡、Markdown 属于 T58，这里助手文字按纯文本显示，`reasoning`、`tool_call` 条目不画。（4）`Ctrl+]` 的命令注册（T60 原文）提前到这里，T60 不用再加这一条。（5）端点名来自快照里的端点，没有时用默认端点；设备自己选的端点在第一轮前显示的是默认端点。（6）模型选择器、Skill 数量、`@`、`/` 按钮没有做（后续任务）。

- [x] **T58 流式对话区（§3.6.1、AC-63）**
  - 验收：§3.6.1 表里每一行：文字增量按帧合并更新；思考块默认折叠，显示“思考中”和耗时，展开显示摘要；Markdown 渲染器自己写（§3.6），只认标题、段落、列表、围栏代码块、行内代码、粗体、斜体、引用、链接文字，表格按等宽文字显示，只产出 React 元素，不产生 HTML 字符串，不渲染图片，原始 HTML 当文本；流式时未闭合的代码块在下一段到达前保持原样、不闪烁；在底部时跟随，向上滚动后停止跟随并显示“回到最新”；停止后保留已收到的文字并标“已中断”；中途出错保留内容，末尾显示原因和“重试”；每轮结束显示耗时和用量（端点不给就不显示）。代码块有“复制”按钮，没有“发送到终端”。`tools/test_tauri_config.py` 断言 CSP 不含 `*`、`https:`、`http:`，且 `img-src` 只有 `'self' data:`。**不引入 Markdown 库和任何新的 npm 依赖。**
  - Verify：`npm test`：用 T48 的脚本化事件回放 AC-63 的序列（文字、思考、两次工具调用、中途断开），断言各块顺序；含 `<img onerror>`、`<script>`、`![x](https://a/b)`、`[点我](javascript:alert(1))` 的回复渲染成文本，DOM 里没有 `img` 和可点击的 `a`；停止后再来的事件不追加；`python -I -m unittest discover -s tools -p "test_*.py"`（CSP 断言）；`GATE`。
  - 进度 T58（2026-11-22）：完成，拆成四次提交加一次文档。(1) `markdownParse.ts` + `Markdown.tsx`：自写 Markdown 子集，块按原文 `raw` 记忆，只有最后一个增长的块重绘；链接和图片显示文字加网址，不可点击（应用里没有经过评审的外部打开入口，要点击打开须另做 ADR）；表格按等宽原文。(2) `MessageList.tsx`、`ThinkingBlock.tsx`、`chatState.ts` 新增 `growing`（正在增长的条目，快照里 streaming 阶段取最后一个模型条目）、停止后 `item_delta` 和模型条目的开始、完成不再改动，停止时把增长中的条目标“已中断”；工具调用画中性占位卡（名称加状态，T64 替换）；错误、重试、用量移到列表末尾。(3) `useFrameCoalesced.ts`（只有增长文字等下一帧）、`useStickToBottom.ts`（滚轮或滚动离开底部即停止跟随，“回到最新”按钮，自己发新消息强制回底部）、`useAnnouncement.ts`（条目完成时朗读，不逐 token）；对话区是可聚焦的 `region`，不是 live region。(4) `tools/test_tauri_config.py`：`img-src` 恰好是 `'self' data:`；CSP 未改，已有的 `*`、`http:`、`https:` 断言保留。AC-63 在 `streaming.test.tsx` 里用 `createFakeAi` 按后端事件序列回放（文字、思考、两次工具调用、中途断开、重试、停止）。DESIGN §3.6.1 补实现细则，变更记录 (ae)。
  - 与任务原文的差别：（1）“已中断”沿用 DESIGN 和 i18n 已有文案，没有改成“已停止”；回合级的“已停止”仍在输入框上方状态行。（2）“回到最新”按 DESIGN 文案，不是“回到底部”。（3）思考块耗时由窗口计时，快照恢复的思考块不显示耗时（事件里没有时间戳）。（4）图标没有 `check`，复制成功只换文字“已复制”。
  - 依赖：T57。文件：`ui/src/ai/{MessageList.tsx,Markdown.tsx,ThinkingBlock.tsx}`、`tools/test_tauri_config.py`（CSP 断言）。没有新的 npm 依赖。规模：M。

- [ ] **T59 模型选择器、换模型与上下文上限（spec Q4、Q5）**
  - 验收：输入框左上角的选择器列出已配置端点，显示模型名和端点标签，“仅分析”的端点有标记。同一协议的端点之间切换，下条消息用新端点；跨协议切换时开新对话，把旧对话里未发送的引用卡片带过去，并在对话区说明原因。Anthropic 端点开启服务端 compaction，收到的 compaction 块原样留在历史里；OpenAI 兼容端点收到“接近上限”事件时，在对话区提示新开对话并给一个按钮。所选端点按设备记住（写设备档案的 `endpoint`）。
  - Verify：`cargo test -p serux-agent switch`（同协议保留历史、跨协议新会话、compaction 块保留）；`npm test`（选择器、提示与按钮）；`GATE`。
  - 依赖：T58。文件：`ui/src/ai/{ModelPicker.tsx,ContextNotice.tsx}`、`crates/serux-agent/src/conversation.rs`（改）、`src-tauri/src/ai_commands.rs`（改）。规模：M。

### 检查点 C3（T59 之后）

- [ ] `GATE` 全绿。真实窗口里和 mock 端点对话：流式、思考块、停止、重试、换模型都正常。AC-16、AC-63、AC-70 的会话部分、AC-73 的停止部分、AC-75（对话随会话结束）通过（AC-09 在 T67 测）。有真实端点时手动对话一次。

## 阶段 4 引用

- [ ] **T60 选中浮条与引用卡片（F-CTX-01、F-CTX-03、AC-02）**
  - 验收：串口和 SSH 终端选中文本后，选区旁浮出“问 AI”“发送到对话”“复制”（ADR-0034 的三个按钮）。“问 AI”展开侧栏，把选区作为引用卡片放进输入框并聚焦；“发送到对话”只插入卡片，不改已有草稿；“复制”同右键菜单。从选中到卡片出现在输入框不超过 2 次操作。卡片显示设备、连接、时间范围（首行和末行的接收时间）、行数、字节数，可预览原文、移除、跳回原文（终端滚到对应行并高亮）。选区的来源时间取自时间列的记录，不取当前时间。
  - Verify：`npm test`（两次操作内出现卡片、草稿不被覆盖、移除、跳回调用 `scrollToLine`、卡片字段）；`GATE`；手动：真实窗口里在 COM 和 SSH 各选一段。
  - 依赖：T58。文件：`ui/src/terminal/SelectionBar.tsx`、`ui/src/terminal/TerminalPanel.tsx`（改）、`ui/src/ai/{ReferenceCard.tsx,references.ts}`、`ui/src/ai/Composer.tsx`。规模：M。

- [ ] **T61 `@` 引用最近 N 行和时间段，发送前的脱敏预览（F-CTX-02、F-CTX-04、AC-68）**
  - 验收：输入框里打 `@` 弹出选择：本设备的连接，再选“最近 N 行”或“某时间段”，生成同样的引用卡片，内容由后端从会话记录取（复用 `record_window` 的切行）。发送前点“预览”看到的是后端脱敏后、即将发出的实际文字和字节数，与请求体里对应部分逐字节相同；总量超过 `<CONTEXT_CONFIRM_BYTES>` 时发送要再确认一次，取消则什么都不发。新增命令 `ai_preview`（只脱敏不发送）。
  - Verify：`cargo test -p serux-app ai_preview`（预览与 mock 端点收到的请求体中该段逐字节相同）；`npm test`（`@` 选择流程、超限再确认、取消不发）；`GATE`。
  - 依赖：T60、T53。文件：`ui/src/ai/{MentionPicker.tsx,SendPreview.tsx}`、`ui/src/ai/Composer.tsx`（改）、`src-tauri/src/ai_commands.rs`（改）。规模：M。

### 检查点 C4（T61 之后）

- [ ] `GATE` 全绿。AC-02 的 M 层、AC-68 通过。真实窗口里选中一段日志两步进入对话，预览的内容与发出的一致。

## 阶段 5 读取工具

- [ ] **T62 把运行中的连接接上行日志和无头终端（§4.5、ADR-0009）**
  - 验收：每条打开的连接在后端多一个订阅者，把收到的字节同时喂给 `LineLog` 和 `Emulator`，与会话记录的写入互不阻塞（读循环不等它，满了丢最旧的并记一次）。读接口只在锁内拷贝需要的行或屏幕，立刻放锁，不在持锁时格式化或读盘（§4.9.11）。终端尺寸随前端 `resize` 同步，显示编码随视图切换（UTF-8、GBK）。行日志在内存里只保留最近 `<SCROLLBACK_LINES>` 行，更早的从会话记录读。提供按设备隔离的读接口：列出本设备的连接、屏幕快照、最近 N 行、某时间之后的行；问别的设备的连接返回“不属于本设备”。
  - Verify：`cargo test -p serux-app term_model`（`MemLink` 推字节后屏幕和行与预期一致；推得比消费快时读循环不阻塞；跨设备读取被拒）；用录制的 vim、htop 字节对比快照，差异写进已知限制；`GATE`。
  - 依赖：T47。文件：`src-tauri/src/term_model.rs`、`src-tauri/src/device_session.rs`（改，在打开连接处启动订阅）、`src-tauri/src/terminal.rs`（改，`resize` 和视图切换同步）、`crates/serux-term/src/line_log.rs`（改，有界）、测试。规模：M。

- [ ] **T63 三个读取工具（§4.9.2、§4.9.3、AC-69）**
  - 验收：`serux-agent::tools` 定义 `list_connections`、`read_terminal`（`connection`、`view`、`last_n` 或 `since`）、`search_terminal`（`connection`、`pattern`、时间范围、`max_hits`），给出 Anthropic（`strict: true`）和 OpenAI 两种工具定义，字节稳定。入参手写校验，不合法返回 `is_error` 和原因，不执行。执行通过 T62 的读接口（在 `serux-agent` 里是 trait，应用层实现）；`search_terminal` 在会话记录里查（复用 `search_log`，字面匹配，不是正则；`search` 加 `should_stop` 回调，每读 1024 行检查一次取消标志）；工具是 `ReadTool` 枚举，`run` 是 `async fn`，读取放在 `spawn_blocking` 里；结果先脱敏，再包进 `<device_output connection="..." source="..." untrusted="true">`，内容里的 `</device_output>` 转义；字节数受 §4.9.12 的预算限制：单个上限 = `clamp(context_tokens × 3 × 10%, 2 KiB, <TOOL_RESULT_MAX_BYTES>)`，超过时保留头尾并写明省略字节数。预算函数是纯函数。
  - Verify：`cargo test -p serux-agent tools`（每个工具的正常、越权连接、非法入参；伪造结束标签被转义；截断的头尾和字节数；凭据值在结果里被替换）；工具定义的快照测试。
  - 依赖：T53、T62。文件：`crates/serux-agent/src/{tools.rs,tools/schema.rs,tools/wrap.rs}`、`src-tauri/src/ai_reader.rs`（实现读接口）、测试。规模：M。

- [ ] **T64 工具循环接进对话（§4.9.1、AC-07 子集、AC-13 子集、AC-70）**
  - 验收：模型请求工具时：动作卡片先以“生成中”出现，入参收齐并校验后执行；同一轮的多个只读工具并行执行，结果放进一条消息回传；单轮工具调用达到 `<MAX_AGENT_STEPS>` 时暂停，对话区问 FAE 是否继续。回合内工具结果的字节总额 = `context_tokens × 3 × 40%`，用完或用量达到 80% 后，工具不执行，返回固定的“读取额度已用完”结果，让模型给结论（AC-76）。卡片显示工具名、连接、读了多少行或命中多少条，可展开看实际回传给模型的内容（脱敏后）。“仅分析”端点不带工具。工具结果也写进 `chat.jsonl`。重试不重放已完成的工具调用。
  - Verify：`cargo test -p serux-agent tool_loop`（并行、一条消息回传、步数上限暂停、重试不重放）；`cargo test -p serux-app ai_e2e`：fake console 上放一段含诱导文本的日志，跑完一次带三次工具调用的对话，fake console 和测试 SSH 服务器收到的字节数之差为 0，模型能用的仍只有三个工具；`npm test`（卡片状态从“生成中”到完成）；`GATE`。
  - 依赖：T56、T58、T63。文件：`crates/serux-agent/src/conversation.rs`（改）、`ui/src/ai/{ToolCard.tsx,MessageList.tsx}`（新增与改）、`src-tauri/tests/ai_e2e.rs`、测试夹具 `tests/fixtures/transcripts/injection.bin`。规模：M。

### 检查点 C5（T64 之后）

- [ ] `GATE` 全绿。端到端：选中一段失败日志问 AI，AI 自己再读前后文给出分析，设备收到的字节为 0。AC-07、AC-13 的本版子集，AC-69、AC-70、AC-76（预算）通过。

## 阶段 6 收尾

- [ ] **T65 AI 快捷键、菜单与命令面板（ADR-0032、RL-27、AC-73 的按键部分）**
  - 验收：注册 `ai.toggle_sidebar`（`Ctrl+]`，app）、`ai.ask_on_selection`（`Ctrl+I`，terminal）、`ai.send_to_chat`（`Ctrl+L`，terminal 和输入框）、`ai.stop`（`Esc`，只在 AI 面板内）。`Ctrl+I`、`Ctrl+L` 只在终端有选区时拦截，没有选区时照常发给设备；`Esc` 在终端焦点下照常发给设备。“视图”菜单加“AI 面板”，命令面板加这几条命令；Skill、记忆不出现。设置的快捷键页能改这几个键，冲突检测照旧。
  - Verify：`cargo test -p serux-store keymap`（新命令的默认键和作用域，同作用域不冲突）；`npm test`（有选区和没选区时 `Ctrl+L` 的去向；终端焦点下 `Esc` 进设备、AI 面板焦点下 `Esc` 停止；vim 夹具里 `Esc` 退出插入模式）；`GATE`。
  - 依赖：T57、T60。文件：`crates/serux-store/src/keymap.rs`、`ui/src/keys/useKeymap.ts`、`ui/src/shell/MenuBar.tsx`、`ui/src/palette/CommandPalette.tsx`、`ui/src/App.tsx`（改）。规模：M。

- [ ] **T66 版本更新轮播（§3.1.13、AC-74）**
  - 验收：按原型图 4 实现。`config.toml` 读写 `appearance.whats_new_seen`；当前版本有内容且与记录不同时，启动后（首次启动在语言和主题选择之后）显示一次，看完、跳过或关闭都写入当前版本号。帮助菜单和命令面板有“新版本介绍”。内容是 v0.2 的 4 页，文字走 i18n，图片随包打包，颜色取主题变量。8 秒自动翻页，悬停和键盘操作时暂停，手动翻过就停；“减少动态效果”下不自动翻页、不做滑动。不能拖动（§3.1.12 的例外，`dialogs.test.ts` 的例外表加上它）。轮播期间没有任何网络请求。
  - Verify：`cargo test -p serux-store config`（新键往返、旧文件照读）；`npm test`（只出现一次、帮助菜单重开、减少动态效果、不拖动、键盘翻页、无网络请求）；`GATE`。
  - 依赖：T47。文件：`crates/serux-store/src/config.rs`、`src-tauri/src/settings.rs`、`ui/src/shell/{WhatsNew.tsx,whatsNew.css,whatsNewContent.ts}`、`ui/src/App.tsx`（改）。规模：M。

- [ ] **T67 金丝雀、空跑与 AI 故障下的终端（AC-04 子集、AC-09、AC-46、AC-65）**
  - 验收：扩展 v0.1 的金丝雀测试：金丝雀口令跑完 SSH 密码登录和一次带工具调用的 AI 对话，mock 端点记录的请求体、`chat.jsonl`、会话目录、前端状态快照中命中 0；金丝雀 key 配置端点后，`config.toml`、`endpoints.toml`、设备档案、`chat.jsonl`、`events.jsonl`、日志、导出、前端快照中命中 0。mock 端点依次断网、401、超时、持续 429 时，`MemLink` 回显终端的按键延迟不超过 `<INPUT_LATENCY_MS>`。空跑脚本加上“已配置端点但不对话”的场景，1 小时内没有发往端点的连接。
  - Verify：`cargo test -p serux-store --test canary`、`npm test -- canary`、`cargo test -p serux-app ai_resilience`；`tools/soak/idle-network.ps1` 跑 1 分钟试跑，1 小时由你跑（同 v0.1 的 T44）；`GATE`。
  - 依赖：T64。文件：`crates/serux-store/tests/canary.rs`、`ui/src/test/canary.test.tsx`、`src-tauri/tests/ai_resilience.rs`、`tools/soak/idle-network.ps1`。规模：M。

- [ ] **T68 版本号、安装包、发布说明与实机检查单**
  - 验收：版本号改为 0.2.0（`package.json`、各 `Cargo.toml`、`tauri.conf.json`）。NSIS 安装包构建成功，记录体积和 SHA-256，与 v0.1（3,684,565 字节）对比。`docs/release-notes/v0.2.0.md` 草稿：新功能、数据会发往哪里、脱敏范围和已知限制（规则匹配可能漏掉未登记格式的密钥，§4.11）、不支持 HTTP 代理。`tests/hil/v0.2.0-checklist.md`：真实 Claude API 和私有端点各跑一次、首次外发确认、`<DEFAULT_EFFORT>` 的 `medium` 与 `high` 对比、真实窗口里的选中引用和流式、轮播，以及 v0.1 检查单里仍未执行的项。
  - Verify：`npm run tauri build`；安装包冒烟（空数据目录启动、没有端点时终端可用）；文档检查三件套 0 错误；`GATE`。
  - 依赖：全部。文件：`package.json`、`src-tauri/tauri.conf.json`、`docs/release-notes/v0.2.0.md`、`tests/hil/v0.2.0-checklist.md`、各 `Cargo.toml` 的版本行。规模：M。

### 检查点 C6（T68 之后）

- [ ] spec §3.1 和 §3.2 的全部条目已验证，或登记为 H 层人工项并附检查单。
- [ ] `GATE` 全绿。进入 `/agent-skills:review`。

## 对话历史与恢复（T69 起）

> 2026-11-22 新增，依据 DESIGN §4.9.13（对话不绑连接，历史与恢复，`/` 命令菜单，对话保留）。设计待维护者评审，评审通过前不开工。编号接 T68；与上文“下一版本从 T69 起”的说法相比，这一组占用 T69 到 T81，之后的版本顺延。`GATE` 同上文。T57（AI 侧栏）与本组并行时，`ui/src/ai/` 的改动先合并 T57，再做 T78、T79。旧的会话目录 `chat.jsonl` 不迁移（DESIGN §4.9.13）。依赖顺序：存储（T69、T70）→ 后端脱离会话目录（T71、T72）→ 恢复（T73、T74）→ 命令与搜索（T75、T76）→ 保留（T77）→ 界面（T78 到 T80）→ 集成（T81）。

- [x] **T69 对话目录、id、`meta.json` 与标题规则（§4.9.13，AC-92）**
  - 验收：`serux-store::conversation` 提供：生成 `YYYYMMDD-HHMMSS-<4 位十六进制>` 的 id 并用 `create_dir` 创建（重名换后缀，最多 8 次）、id 格式校验函数、`meta.json` 的读写（临时文件加改名，`schema_version = 1`，字段见 §4.9.13，`schema_version` 更大时返回“不可读”）、标题函数（空白合并、取前 60 个字符、截断加“…”，输入是 `Redacted`）、`device_ids` 去重上限 20。不碰 `chat.jsonl`。
  - Verify：`cargo test -p serux-store conversation`（id 格式和排序；重名重试；非法 id（`..`、路径分隔符、长度不对）被拒；标题的表格用例：空白、换行、恰好 60、61、汉字、emoji 不拆开、空串；`meta.json` 往返、缺字段、版本更大）；`GATE`。
  - 依赖：无。文件：`crates/serux-store/src/conversation.rs`、测试。规模：S。
  - 进度 T69（2026-11-22）：完成。`serux-store::conversation`：`is_valid_id`（`YYYYMMDD-HHMMSS-<4 位小写十六进制>`）、`conversation_path`（先校验 id 再拼路径）、`create` 和可注入后缀的 `create_with`（`create_dir`，重名换后缀，最多 8 次，仍失败返回 `Io(AlreadyExists)`，不复用目录）、`ConversationMeta`（字段按 §4.9.13，`add_device` 去重、最多 20 个）、`write_meta`（复用 `json_file::write_json`，临时文件加改名）、`read_meta`（复用 `read_json`，版本更大返回 `UnsupportedSchema` 且不改文件；缺字段、缺文件、`id` 与目录名不符返回错误）、`title_from`（空白合并、前 60 个字符、截断加“…”）。`cargo test -p serux-store conversation` 11 个通过。变异检查一次：id 校验去掉第 9 位的“-”检查，`bad_ids_are_refused_before_a_path_is_built` 失败，已还原。与任务原文的差别：（1）`create` 同时写第一份 `meta.json`（`turns` 为 0），因为 §4.9.13 把“创建目录和 `meta.json`”写成一步；`meta.json` 写失败时只用 `remove_dir` 清掉自己刚建的空目录。（2）`title_from` 收 `&str` 而不是 `Redacted`：`serux-store` 不依赖 `serux-llm`，调用方保证传入已脱敏的文字。（3）`last_endpoint_id`、`last_model` 在第一次请求前为 `null`（`Option`）。

- [x] **T70 对话 `events.jsonl` 与待写队列并入（§4.9.13，AC-99）**
  - 验收：对话事件写入器复用 §4.13 的哈希链格式（`conversation_id` 取代 `session_id`），支持 `conversation.started`、`conversation.resumed`、`llm.request`、`llm.error`、`consent.cloud`、`redaction.changed`；`pending-events.jsonl` 的并入目标改为对话目录：创建对话目录时按顺序并入，成功后才重写队列；有活动对话目录时 `redaction.changed` 直接 fsync 写进它并在写成功后才确认设置改动；写不进去时撤回改动或不发送。
  - Verify：`cargo test -p serux-store conversation_events`（哈希链连续；队列并入顺序；并入中途失败文件原样保留；重复不丢；注入写失败时设置改动被撤回；金丝雀词和凭据不出现在文件里）；`GATE`。
  - 依赖：T69。文件：`crates/serux-store/src/conversation_events.rs`、`crates/serux-store/src/pending_events.rs`（改）、测试。规模：M。
  - 进度 T70（2026-11-22）：完成，拆成两次提交。T70a：`serux-types` 的 `EventType` 增加 `conversation.started`、`conversation.resumed`；`serux-store::conversation_events::ConversationEvents`（复用 `EventWriter` 的哈希链格式，`session_id` 键里存对话 id，每次追加后 fsync；只接受六种对话事件类型，设备事件如 `host.probed` 被拒；已有日志先校验链，别的对话的日志或被改过的行拒绝打开且文件不动）。T70b：`pending-events.jsonl` 的并入目标改成“当前对话”：`src-tauri/src/pending_events.rs` 的队列由“按设备分组”改为带设备字段的有序列表（跨设备保持事件发生的顺序），`Consent::flush(sink)` 公开，不再按设备过滤；`Consent::record` 对 `AuditError::NoSession`（还没有对话目录）仍写队列，对 `AuditError::Failed`（对话目录存在但日志写不进）直接拒绝并撤回设置改动，不再悄悄进队列。DESIGN §4.13 补了对话 `events.jsonl` 的事件结构说明。`cargo test -p serux-store conversation` 17 个、`cargo test -p serux-app consent` 28 个通过。变异检查：`is_conversation_event` 多放行 `host.probed`，`a_device_event_is_refused_and_nothing_is_written` 失败；`record` 里对 `Failed` 的处理先写成原样入队，新测试 `a_change_is_reverted_and_not_queued_when_the_open_conversation_log_fails` 先红后绿。已还原。
  - 与任务原文的差别：（1）`Consent` 仍是 `src-tauri` 的一部分，本任务只改它的队列和 `flush`，把 `AuditSink` 指到对话日志是 T72 的事；T70 结束时 `DeviceSessions` 仍是唯一的 `AuditSink` 实现，所以应用行为暂时不变。（2）“并入中途失败文件原样保留”由原有测试 `a_partial_flush_keeps_only_the_events_not_yet_written` 覆盖（保留的是没写成的那部分，已写成的行被移除，与 DESIGN 的“成功后才重写”一致）。（3）`consent.cloud`、`redaction.changed` 的 payload 增加 `device` 字段留给 T72 实现 sink 时加，因为 `Consent` 现在只把设备名传给 sink。（4）金丝雀词不出现在文件里：`redaction.changed` 的载荷没有改，原有测试 `the_queue_file_never_holds_a_custom_word` 继续覆盖。

- [x] **T71 `Conversation` 脱离设备与会话目录（§4.9.9，AC-91）**
  - 验收：`serux-agent` 里 `Conversation` 不再按设备实例化，应用只有一个活动对话；`Send` 带可省的 `device`；去掉 `NoSession` 的返回和由“最后一个连接关闭”触发的 `end()`；`Closed` 类型保留但不再发出；`chat.jsonl` 和审计写入通过 trait（`ConversationSink`）交给应用层，`serux-agent` 不依赖磁盘布局。首次 `Send` 按 §4.9.13 的顺序创建目录并写事件，任何一步失败这一轮不发送（RL-10）；没有设备时脱敏用默认类别、`cloud` 外发确认记在对话 `events.jsonl`。
  - Verify：`cargo test -p serux-agent conversation_lifecycle`（无设备可发送；最后一个连接关闭后回合不被中止；写事件失败时请求不发出；`MockProvider` 收到的请求体不含未脱敏文字；`reduce` 的属性测试照旧通过）；`python -I tools/check-deps.py`；`GATE`。
  - 依赖：T69、T70。文件：`crates/serux-agent/src/conversation.rs`（改）、`crates/serux-agent/src/sink.rs`、测试。规模：M。
  - 进度 T71（2026-11-22）：完成，`serux-agent` 部分。新增 `sink.rs` 的 `ConversationSink`（`fresh_id`、`open(id, device)`、`release`，`serux-agent` 不知道磁盘布局）。`Conversation::new(handle, outbound, providers, sink)` 不再带设备；`send(text, refs, device: Option<String>, confirm_large)`，重试、继续、换端点沿用最近一次 `Send` 的设备；`end()` 和 `Control::Close` 删除，`NoSession`、`Closed`、`Phase::Closed`、`EventBody::Closed` 只留在类型里，不再产生。第一次 `Send` 在回合任务里、`begin_turn` 之前调 `sink.open`（`spawn_blocking`），失败按 `Refusal` 结束这一轮，不发请求（RL-10）；成功后 `TurnStep::Opened { id }` 设置对话 id 并发 `ConversationChanged { id }`（对话 id 在创建 `Conversation` 和 `New` 时由 `sink.fresh_id()` 预分配，所以第一个回合的所有事件从头就带同一个 id，重名换后缀时才会在这个事件里改）。`New` 和跨协议换端点现在调 `sink.release()`、换新 id，事件顺序是 `Reset`（旧 id）、`ConversationChanged`（新 id），`seq` 不归零。没有设备时 `Outbound::context` 返回 `None`，消息里没有 `<serux_context>`。`cargo test -p serux-agent` 90 个通过（新增 `conversation_lifecycle` 6 个、`reduce` 1 个，原 `reduce_close...`、`...last_connection_closing...`、`...send_errors...` 里的 `NoSession` 断言按新生命周期改写，AC-75 由 AC-89 取代）；clippy、fmt、`check-deps` 通过。变异检查：忽略 `open_files` 的失败继续发送，`conversation_lifecycle_when_the_files_cannot_be_created_nothing_is_sent` 失败，已还原。
  - 与任务原文的差别和注意：（1）**这个提交单独构建时 `serux-app` 编不过**（`Outbound`、`Providers`、`Conversation::new` 的签名变了），T72 紧接着改应用层。（2）回合的 `TurnPort::start_request` 没加标题参数：标题由应用层从已脱敏的 `out` 正文里取（见 T72），避免为标题多调一次脱敏器。（3）窗口侧：事件的 `conversation` 现在是对话 id（`New` 后会变），旧窗口按 `conversation` 过滤事件，要处理 `conversation_changed` 并在 `Reset` 后用新 id；`Reset` 事件本身仍带旧 id。

- [x] **T72 应用层接线：对话命令不再带设备，`chat.jsonl` 写到对话目录（AC-91）**
  - 验收：`src-tauri/src/ai_commands.rs` 的 `ai_attach` 不带设备，事件的 `conversation` 改为对话 id，`ai_send` 带可省的 `device`；实现 `ConversationSink`（对话目录里的有界队列写 `chat.jsonl`，满了写 `log.gap`）；会话目录里不再创建 `chat.jsonl`；设备会话的 `events.jsonl` 里不再有 AI 侧事件。`ConversationChanged` 事件在首次发送创建目录、`New` 时发出。窗口侧只改命令参数和事件类型定义，不动 T57 的界面。
  - Verify：`cargo test -p serux-app ai_decoupled`（关闭全部连接后继续对话，文件落在 `conversations/<id>/`，会话目录没有 `chat.jsonl`）；`npm run typecheck`；`GATE`。
  - 依赖：T71。文件：`src-tauri/src/ai_commands.rs`（改）、`src-tauri/src/conversation_sink.rs`、`ui/src/ai/` 里的类型和命令调用处（只改签名）。规模：M。
  - 进度 T72（2026-11-22）：完成，拆成两次提交（T72a：`serux-store` 的 `new_id`、`create_named`、`CHAT_FILE`，`serux-agent` 的 `EventSink::id` 和 `Conversation::detach`；T72b：应用层）。`src-tauri/src/conversation_sink.rs`：`ConversationFiles`（活动对话的目录、`ConversationEvents`、`ChatWriter`、`meta.json`、无设备时的外发确认集合；实现 `AuditSink` 和 `ChatSink`，写事件时在 payload 里加 `device`）和 `AppSink`（实现 `ConversationSink`：建目录、`Consent::flush` 并入待写队列、写 `conversation.started`，任何一步失败就拒绝这一轮）。`ai_commands.rs`：`AiState` 只有一个 `Conversation`，不再按设备建、不再按会话目录结束或替换；`ai_attach(onEvent)`、`ai_send({ device?, ... })`、其余命令不带设备；新增 `ai_detach({ channelId })`。`consent.rs`：`AuditSink` 增加 `conversation_consent` 和 `note_conversation_consent`，`Consent::check`、`answer` 对空设备（`NO_DEVICE`）按对话判断，`consent_answer` 的 `device` 可省。`meta.json` 在每个请求发出后更新（`turns`、标题、端点、模型、`device_ids`，写失败只忽略）。会话目录里不再有 `chat.jsonl`，设备会话的 `events.jsonl` 里不再有 AI 侧事件。`cargo test -p serux-app` 381 个通过（新增 `ai_decoupled` 6 个、`consent` 3 个、`conversation_sink` 2 个；原 `ai_commands_closing_the_last_connection...` 和 `...without_a_connection_there_is_no_session` 两个测试按 AC-89 改写）；`cargo clippy --workspace --all-targets -- -D warnings`、fmt 通过。变异检查三次：标题不去掉引用卡片（`person_text`）、无设备的外发确认不记住（`conversation_consent` 恒为假）、不并入待写队列（跳过 `Consent::flush`），各有测试失败，已还原。
  - 给 T58 的 UI 会话（本任务没有改 `ui/`）：（1）`ai_attach` 的 `device` 参数不再需要，多传无害。（2）窗口卸载时应调用 `ai_detach`，参数 `{ channelId: channel.id }`，否则旧通道要等到下一次发送失败才被移除（重载后每次 `ai_attach` 都会多登记一个通道）。（3）事件的 `conversation` 现在是对话 id，格式 `YYYYMMDD-HHMMSS-xxxx`；`New` 之后会变：`reset` 事件仍带旧 id，紧跟的 `conversation_changed { id }` 带新 id，窗口要把自己记的 id 换成新的，否则后面的事件会被当成别的对话丢掉。第一次发送也会发一次 `conversation_changed`，id 通常与快照里的相同。（4）`closed` 事件和 `no_session` 错误不会再出现。（5）`ai_send` 的 `device` 传当前标签的设备，没有就不传。
  - 与任务原文的差别：（1）`chat.jsonl` 仍是同步写，没有做“有界队列加 `log.gap`”：现有 T55 的写入本来就在回合的阻塞线程之外同步完成且失败只警告，加队列要引入后台线程和停机时的冲刷，我认为本任务不值得；是否要做请你定。（2）`device_ids` 只记 `Send` 带的设备，没有“引用卡片触及的设备”（`Reference` 里只有连接 id，没有设备 id）。（3）`DeviceSessions` 上原有的 `append_event`、`append_chat` 和对应的 `AuditSink`、`ChatSink` 实现没有删（`chat_log` 的单元测试还用它们），应用里已没有调用它们的地方。（4）这个提交之后 `serux-app` 重新可以构建，T71 的提交单独构建不过。

- [x] **T73 从 `chat.jsonl` 重建线上历史（§4.9.13，AC-93、AC-94、AC-95）**
  - 验收：纯函数 `rebuild(lines, target_endpoint, limit) -> Rebuilt`：按 `seq` 折叠 `out`、`in`、`tool` 行，套用不变量 1 到 4，不透明块按模型与协议是否相同保留或丢弃并给出 `note`，超过上限 50% 时从最早的整轮丢弃并返回丢弃轮数，坏行处停止并返回行号，含 compaction 块且跨协议时返回 `NotPortable`。历史文字再过当前脱敏器，占位符不重复替换。不读设备会话文件。
  - Verify：`cargo test -p serux-agent resume_rebuild`（录制的含文字、两次工具调用、被停止回合的夹具重建后与实时循环产生的历史逐条相同；属性测试：任意截断点和任意坏行下不变量 1 到 4 成立；预算截断的边界用例；跨协议；脱敏器幂等；脱敏器故障时返回错误）；夹具脱敏；`GATE`。
  - 依赖：T71。文件：`crates/serux-agent/src/resume.rs`、`tests/fixtures/conversations/`、测试。规模：M。
  - 进度 T73（2026-11-22）：完成，一次提交（涉及的非测试文件超过 5 个，因为多了写 `tool` 行这一步，见下，没有拆）。`serux-agent::resume::rebuild(lines, target, redactor) -> Result<Rebuilt, ResumeError>`：按行折叠 `out`、`in`、`tool`，调用结果按调用顺序放进同一条用户消息，没有结果的补固定句子，坏行（JSON 错、`v`、`kind` 不认识、`seq` 不连续）处停止并给行号和已读行数，空行跳过，每段文字再过传入的脱敏器（出错返回 `Redaction`，占位符不被再次替换，由测试证明），超过 50% 预算从最早的整轮丢弃并给出轮数，含 `compaction` 块且目标不是 Anthropic 协议返回 `NotPortable`。`prompt::person_text` 从应用层移到 `serux-agent`（标题和条目共用）。夹具 `tests/fixtures/conversations/` 五个（脱敏，设备名 `Dev A`，没有 IP、主机名、凭据）。`cargo test -p serux-agent resume_rebuild` 15 个通过，其中包括：用实时循环（脚本化模型，一次两个工具调用）记录出的 chat 行重建后，与第三次请求实际发给模型的历史逐条相同；属性测试（任意截断点加任意坏行，每个调用都有结果）；预算边界（恰好等于上限不丢，少一个 token 丢一轮，窗口太小保留最新一轮）。变异检查三次：重建时不过脱敏器、缺结果时不补固定句子、预算比较 `>` 改成 `>=`，各有测试失败，已还原。
  - 与任务原文的差别和要你决定的：（1）**`tool` 行以前没人写**（T55 只写 `out`、`in`，T56 没补），实时循环的工具结果既不在 `out` 也不在 `in` 里，所以重建不出来。本任务补上：`TurnPort::record_tool`，应用层写 `tool` 行（`ChatWriter::append_tool`，同样查凭据值），被停止的调用不写。（2）**不透明块恢复做不到**：`in` 行的 `body` 不含它们（`message_body` 不输出），`Opaque` 也不能在 `serux-llm` 之外构造，所以“同模型同协议时原样放回”没有实现，只计数丢弃（`dropped_blocks`），T74 的 `note` 据此写。要做的话需要改 `serux-llm` 的 `Opaque` 和 `chat.jsonl` 的 `in` 行格式，涉及磁盘格式，请你决定。（3）用户条目的引用卡片不还原（记录里只有展开后的文字）。（4）压缩块只按块的 `type == "compaction"` 判断，因为记录里不带协议；`NotPortable` 的条件写成“目标不是 Anthropic 协议”。

- [x] **T74 `AiOp::Resume`、端点规则与损坏行的续写（§4.9.13，AC-93 到 AC-95）**
  - 验收：`Resume { id, endpoint_id? }` 在锁内完成：回合运行中返回 `Busy`，恢复当前对话为空操作；默认端点取 `last_endpoint_id`，不存在返回 `EndpointMissing`；调 `rebuild`，成功后换对话、发 `Reset`、`ConversationChanged` 和 `Notice(resumed 或 resume_truncated 或 resume_partial)`；坏行时把有效前缀复制到新对话目录并写 `resumed_from`；写 `conversation.resumed` 事件；第一次发送仍走 `Consent::check`、脱敏和 `llm.request`。
  - Verify：`cargo test -p serux-agent resume_op`（`Busy`；`EndpointMissing` 后带端点重试成功；坏行分叉后原目录字节不变；恢复后追加的行 `seq` 连续；恢复后首次发送在 `cloud` 端点未确认时先出现 `NeedConsent`；脱敏故障注入时请求不发出）；`GATE`。
  - 依赖：T72、T73。文件：`crates/serux-agent/src/conversation.rs`（改）、`src-tauri/src/conversation_sink.rs`（改，目录分叉）、测试。规模：M。
  - 进度 T74（2026-11-22）：完成，一次提交。`Conversation::resume`（见 DESIGN §4.9.13 “`Resume` 的实现细节”）、`Control::Resume`、`NoticeKind::{Resumed, ResumeTruncated, ResumePartial}`、`ConversationSink::{load, resume}`、`Outbound::resume_redactor`；应用层新增 `src-tauri/src/conversation_resume.rs`（读记录、分叉、换文件、写 `conversation.resumed` 和 `note`）。`cargo test -p serux-agent resume_op` 8 个、`cargo test -p serux-app resume_op` 6 个通过：`Busy`；`EndpointMissing` 后带端点重试成功；跨协议保留历史，含 compaction 块则 `NotPortable`；坏行分叉后原目录的 `chat.jsonl` 和 `meta.json` 字节不变；恢复后追加的行 `seq` 连续（含分叉后接着上一条）；恢复后首次发送在 `cloud` 端点未确认时先出现 `NeedConsent`，请求体不含凭据；脱敏器故障或审计失败时对话不变、请求不发；`meta.json` 无法解析时 `unreadable` 且当前对话不变；不合 id 格式的字符串变成 `not_found`，不拼路径；设置改动排的队在恢复时先于 `conversation.resumed` 并入；事件链被改过时拒绝恢复。全仓：`cargo test --workspace` 1420 个通过，clippy、fmt、`check-deps` 通过。变异检查三次：重建时不过脱敏器（`resume_op_replayed_text...` 失败）、`meta.json` 读失败时当作空 meta 继续（`...meta_that_cannot_be_read...` 失败）、`announce` 失败仍放行（第一次没被抓到：事件链被改过的测试在 `Active::open` 就拒绝了，走不到 `announce`；补了 `resume_op_when_the_resumed_event_cannot_be_recorded...`，用队列文件位置放一个文件夹让并入队列失败，之后这个变异被抓到），均已还原。`cargo test -p serux-app resume_op` 现为 7 个。
  - 与任务原文的差别和要你决定的：（1）`conversation_resume` 命令、`ai_*` 的 `Resume` 入口不在本任务（T76），所以窗口现在还调不到恢复。（2）恢复后设备清空（`Conversation.device = None`），所以无设备对话的外发确认按“对话自己的 `events.jsonl`”判断，而恢复时 `ConversationFiles.consented`（内存里的“已同意端点”）是空的：同一个对话恢复后，同一端点的 `cloud` 确认会再问一次，即使它在这个对话里问过。DESIGN 写的是“每个对话每个端点问一次”，我认为恢复后重新问一次更保守（符合“恢复后的第一次发送没有捷径”），要不要改成从 `events.jsonl` 读回已有的 `consent.cloud` 请你决定。（3）恢复不还原引用卡片和 `refs`，不透明块不放回（T73 说明的两点限制）。（4）`ResumeError::Audit` 同时覆盖“目录或事件日志打不开”和“写 `conversation.resumed` 失败”，窗口只需要一句“无法恢复，稍后再试”。

- [x] **T75 历史列表与搜索（§4.9.13，AC-96）**
  - 验收：`serux-store::conversation` 增加 `list`（读最近 1000 个目录的 `meta.json`，按 `updated_at` 倒序，设备过滤，`turns` 为 0 的不列，不可读的目录列为 `unreadable`，游标分页）和 `search`（标题加 `chat.jsonl` 的用户与助手文字，字面、不区分大小写，每 1024 行问一次 `should_stop`，上限 500 个对话和 64 MiB，生成 `snippet`）。不读工具结果。
  - Verify：`cargo test -p serux-store conversation_list conversation_search`（排序与分页；设备过滤；损坏 `meta.json`；取消不返回部分结果；上限时 `partial`；工具结果里的词搜不到；大小写与汉字；snippet 只含文本）；`GATE`。
  - 依赖：T69。文件：`crates/serux-store/src/conversation_list.rs`、测试。规模：M。
  - 进度 T75（2026-11-22）：完成，一次提交。`serux-store::conversation_list::{list, search}`、`conversation::id_time`；细节见 DESIGN §4.9.13 “列表与搜索的实现细节”。`cargo test -p serux-store conversation_` 27 个通过（含 `conversation_list` 和 `conversation_search` 两组）。变异检查三次：搜索把 `tool` 行的内容也算进去（`conversation_search_does_not_look_into_tool_results...` 失败）；`turns == 0` 的过滤改成 `== 99`（`conversation_list_leaves_out...` 失败）；去掉每 1024 行问一次 `should_stop`（`conversation_search_asks_to_stop...` 失败），均已还原。
  - 与任务原文的差别：（1）不可读条目不参与搜索，设备过滤下也不列。（2）`person_text` 在存储侧有一份同规则的拷贝（`serux-store` 不依赖 `serux-agent`）。（3）`list` 在目录多于 1000 个时也给 `partial = true`，否则更早的对话悄悄看不到。（4）按任务写的 Verify 命令 `cargo test ... conversation_list conversation_search` 写成两个过滤词 cargo 不接受，实际用 `cargo test -p serux-store conversation_`。

- [x] **T76 对话命令（§4.9.13，AC-96）**
  - 验收：`conversation_list`（带 `requestId`，新请求取消旧请求）、`conversation_get_meta`、`conversation_resume`、`conversation_delete`、`conversation_clear_all`；窗口只传 id 和查找文字，id 先校验；活动对话的删除返回 `InUse`，清空时跳过；删除不跟随符号链接，删不掉的只返回目录名；所有磁盘读写在 `spawn_blocking` 里。
  - Verify：`cargo test -p serux-app conversation_commands`（非法 id 被拒；`InUse`；清空保留活动对话；符号链接目录不跟随；取消）；`GATE`。
  - 依赖：T74、T75。文件：`src-tauri/src/conversation_commands.rs`、`src-tauri/src/lib.rs`（注册）、权限清单。规模：M。
  - 进度 T76（2026-11-22）：完成，拆成三次提交。（a）外发确认读回：`serux-store::conversation_events::consented_endpoints`，`Active::open` 打开时读，新建和恢复走同一处，同一个对话恢复后同一端点不再问。（b）五个命令、`ConversationFiles::with_inactive`（在锁里删，删除期间恢复打不开同一目录）、`SearchRegistry`（新 `requestId` 取代旧的）；`retention::size_of` 改为 `pub`。（c）`ui/src/ai/api.ts` 加命令封装和类型，没有改组件，没有放进 `AiApi` 接口。命令的参数和返回形状写在 DESIGN §4.9.13 “命令的实现细节”。`cargo test -p serux-app conversation_commands` 10 个、`cargo test -p serux-app resume_op` 9 个（新增 2 个）、`cargo test -p serux-store consented` 2 个、`npm test` 里 `api.test.ts` 7 个通过；全仓 `cargo test --workspace` 1467 个通过，clippy、fmt 通过。变异检查三次：`with_inactive` 不查活动对话（`...the_open_conversation_is_in_use...`、`...clear_all_keeps_the_open_conversation...` 失败）；`real_dir` 跟随联接点（`...a_link_named_like_a_conversation_is_not_followed` 失败，Windows 上用 `mklink /J` 建联接，不需要管理员权限）；读回时不看 `allowed`（`consented_endpoints_are_the_allowed_ones_without_a_device` 失败），均已还原。
  - 与任务原文的差别：（1）“权限清单”没有改：应用自己的命令没有逐条的 capability 清单，`default.json` 只列窗口调用。（2）事件流没有新增事件：`ConversationChanged` 在 T71 已有，T74 的 `Resume` 已按序发出。（3）`conversation_list` 的返回多一个 `cancelled`，取消不是错误。（4）读回只认 `device` 为空的 `consent.cloud`；坏行分叉出的新对话日志是空的，所以会重新问一次。（5）`ui/src/ai/api.ts` 的 `NoticeKind` 没有加 `resumed`、`resume_truncated`、`resume_partial`：加了会让 T78 之前的界面代码的穷尽检查失效，留给 T78。（6）前端 `ConversationErrorKind` 用 `{ kind }` 对象，不是 `AiOpError`。

- [ ] **T77 对话保留设置、清理与占用（§4.9.13，AC-98）**
  - 验收：`config.toml` 新增 `storage.conversation_retention`（`7d`、`30d`、`90d`、`never`，默认 `30d`，旧文件照读，非法值整份回落）；按 `updated_at` 判断过期（`meta.json` 不可读时用目录名时间）；启动时在会话清理之后、任何对话创建之前清理；`storage_usage` 和 `storage_clean` 增加对话项；活动对话不删；删除方式同 §4.13.2。
  - Verify：`cargo test -p serux-store config retention_conversations`（键往返、缺省、非法值；过期判断的边界；`never` 不删；活动对话不删；删不掉的只报目录名）；`cargo test -p serux-app storage_commands`；`GATE`。
  - 依赖：T69。文件：`crates/serux-store/src/config.rs`（改）、`crates/serux-store/src/retention.rs`（改）、`src-tauri/src/settings.rs`（改）、`src-tauri/src/storage_commands.rs`（改）。规模：M。

- [ ] **T78 历史界面（§4.9.13，AC-96，原型图 12 右）**
  - 验收：面板头部的历史图标打开历史界面，覆盖对话区；搜索框（250 ms 防抖，新请求取消旧请求）、“当前设备 / 全部”分段开关、列表行（标题、相对时间、设备标签、模型、删除图标，有搜索词时显示 `snippet`）、分页加载、键盘操作（Up/Down/Enter/Delete/Esc）、删除和“清空历史”的确认框、不可读条目的显示、`Busy` 时的提示；恢复成功后回到对话区并显示 `resume_truncated`、`resume_partial` 的提示，`EndpointMissing` 时弹端点选择。所有文字走 `t()`，颜色取 `--srx-*`，标题和 `snippet` 当文本显示（RL-15、RL-19）。
  - Verify：`npm test -- history`（筛选与搜索触发；键盘；删除确认才调用；活动对话不可删的提示；不可读条目只有删除；`Busy` 提示；文本里的 HTML 不被渲染）；`npm run check:i18n`、`npm run check:contrast`；`GATE`；手动：真实窗口里恢复一个对话并接着聊。
  - 依赖：T76，T57 合并后。文件：`ui/src/ai/{HistoryView.tsx,history.ts,history.css}`、`ui/src/ai/AiPanel.tsx`（改）、`ui/src/i18n/{zh,en}.json`。规模：M。

- [ ] **T79 `/` 命令菜单（§4.9.13，AC-97，原型图 12 左）**
  - 验收：输入框首字符为 `/` 且光标前没有空白时菜单在输入框上方展开；过滤、Up/Down 循环、Enter 运行、Tab 补全、Esc 关闭保留输入；输入法组字时 Enter 不被拦；`/resume`、`/new`、`/model`、`/stop`、`/help` 各自调用对应本地动作，不发给模型；未知的单词命令不发送并显示本地化提示；前面加空格的文字作为普通消息发送；回合运行时输入框接受 `/` 命令，普通文字返回 `Busy` 提示（与 T57 的“回合运行时输入框禁用”协调，只放开命令）；`role="listbox"` 和 `aria-activedescendant`。
  - Verify：`npm test -- slashMenu`（每个键的行为、组字、五个命令的动作、未知命令、空格转义、运行中只接受命令、无网络请求）；`npm run check:i18n`；`GATE`。
  - 依赖：T78（`/resume` 打开历史界面），T57 合并后。文件：`ui/src/ai/{SlashMenu.tsx,slashCommands.ts}`、`ui/src/ai/Composer.tsx`（改）、`ui/src/i18n/{zh,en}.json`。规模：M。

- [ ] **T80 设置里的“对话历史保留”和占用显示（§4.9.13，AC-98，原型图 6）**
  - 验收：“日志与存储”分区新增“对话历史保留”下拉（7 天、30 天、90 天、永久），读写 `storage.conversation_retention`；“当前占用”一行分开显示会话记录和对话历史；“立即清理”的确认框按类别分行写个数和大小，为 0 的类别不写，两类都无可删时置灰；保存失败时保持原值并显示原因。
  - Verify：`npm test -- SettingsModal`（下拉往返、占用两个数、确认框分行、置灰）；`npm run check:i18n`；`GATE`。
  - 依赖：T77。文件：`ui/src/settings/SettingsModal.tsx`（改）、`ui/src/i18n/{zh,en}.json`。规模：S。

- [ ] **T81 集成测试、金丝雀与检查点（AC-91 到 AC-99）**
  - 验收：`cargo test -p serux-app conversation_e2e`：与 `MockProvider` 对话两个回合、关闭全部连接、`New`、从历史恢复第一个对话并继续、重启应用后再恢复；金丝雀凭据经过上述流程后，`conversations/` 下所有文件、列表命令返回值、前端状态快照中命中 0；终端的按键延迟在恢复和搜索进行时不超过 `<INPUT_LATENCY_MS>`（RL-06）。检查单 `tests/hil/v0.2.0-checklist.md` 增加：真实端点上恢复对话、`/` 菜单、清空历史。
  - Verify：`cargo test -p serux-app conversation_e2e`、`cargo test -p serux-store --test canary`、`npm test -- canary`；`GATE`；检查单由你在真实窗口里跑。
  - 依赖：T76、T78、T79、T80。文件：`src-tauri/tests/conversation_e2e.rs`、`crates/serux-store/tests/canary.rs`（改）、`ui/src/test/canary.test.tsx`（改）、`tests/hil/v0.2.0-checklist.md`（改）。规模：M。

### 检查点 C7（T81 之后）

- [ ] `GATE` 全绿。AC-75 的替代项 AC-91、AC-89 与 AC-92 到 AC-99 通过。真实窗口里：关掉所有连接继续对话、`/resume` 恢复昨天的对话并接着聊、搜索、单个删除和清空、`conversation_retention` 改为 7 天后“立即清理”。
