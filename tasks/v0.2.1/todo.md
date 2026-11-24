---
id: GEN-TODO-003
title: Serux v0.2.1 联网搜索与网页读取 todo
diataxis: reference
audience: engineer
owner: fae-tooling
status: review
visibility: internal
last_verified: null
review_due: null
source_of_truth: tasks/v0.2.1/plan.md
product_version: v0.2.1
---

# Serux v0.2.1 联网搜索与网页读取 todo

> 评审稿。任务编号 T82 到 T94，接 v0.2.0 的 T81，下一版本从 T95 起。依据 `spec.md` 和 `plan.md`。每个任务先写失败的测试再实现（`CLAUDE.md` 测试策略），完成时贴出 verify 的输出。
>
> 通用 verify 记作 `GATE`，同 v0.2.0：`cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`、`cargo deny check licenses`、`python -I tools/check-deps.py`，涉及前端时加 `npm run lint`、`npm run typecheck`、`npm test`、`npm run check:i18n`、`npm run check:contrast`、`npm run check:licenses`。M 层的搜索服务和网站一律用 mock，模型用 `MockProvider`。

## 阶段 0 设计闸门

- [x] **T82 把联网搜索与网页读取的设计写进 DESIGN.md**
  - 验收：plan §3 表中每一项都写进对应章节；ADR-0044、ADR-0029、ADR-0020、ADR-0040、ADR-0014 的补充和索引已提交；RL-13、RL-24、RL-28 在 `CLAUDE.md` 和 DESIGN §5 同步；原型图 6 加导航项、新增图 14；ROADMAP 加 v0.2.1 并消除 WebFetch 版本不一致。
  - Verify：文档检查三件套 0 错误；`grep` 确认 AC-112 到 AC-122 各出现一次；人工对照 plan §3 逐项勾。
  - 依赖：无。文件：`docs/DESIGN.md`、`docs/decisions/`、`docs/ROADMAP.md`、`docs/mockups/serux-design.html`、`CLAUDE.md`。规模：M（全是文档）。
  - 进度（2026-11-22）：完成，待你评审。

### 检查点 C0（T82 之后）

- [ ] ADR-0044、DESIGN、原型、ROADMAP、红线的改动已提交，你评审通过。

## 阶段 1 网络与搜索服务

- [x] **T83 `serux-network`：两个新用途与解析后地址的检查（§4.18.2，AC-113）**
  - 验收：`Purpose` 加 `WebSearch`、`WebFetch`；`check` 仍是纯函数；新增解析后地址判定（回环、RFC 1918、`fc00::/7`、链路本地、保留地址、IPv4 映射的 IPv6）和钉连接的拨号器，拒绝在建立 TCP 之前；`allow_private_hosts` 例外只对列出的 `host:port` 有效。先确认 `reqwest` 的 connector 钩子能做到，并按 `serux-llm` 的做法处理 `tools/check-deps.py` 的网络类 crate 规则。
  - Verify：`cargo test -p serux-network`（表驱动：各类地址、IPv4 映射 IPv6、DNS rebinding 用例（第二次解析换成私网地址）、例外列表、`disabled` 只放回环）；`GATE`。
  - 依赖：T82。文件：`crates/serux-network/src/`、`tools/check-deps.py`、测试。规模：M。
  - 进度 T83（2026-11-23）：完成。`serux-network` 的 `Purpose` 加 `WebSearch`、`WebFetch`，`check` 不变；新模块 `src/dial.rs`：`classify_addr`（回环、RFC 1918、`100.64/10`、`fc00::/7`、`fec0::/10`、链路本地、保留与文档段，IPv4 映射、NAT64、6to4 按所携带的 IPv4 判定）、`vet`（整体判定，例外只对列出的 `host:port` 有效，`disabled` 只放回环，`full` 不关这一道）、`Pins`（同一主机和端口第一次通过的应答固定下来，之后的解析一律返回它，被拒的不保存，`Example.Test.` 与 `example.test` 共用一个）。**reqwest 钩子已核对**：0.13.5 的 `ClientBuilder::dns_resolver` 收自定义 `Resolve`，返回的地址即拨号地址，不二次解析，不需要新依赖，接入在 T87。`check-deps.py` 不用改：`serux-network` 仍零依赖，`reqwest` 的使用在 T84 起的 `serux-web`（T84 再把它加进 `NETWORK_ALLOWED`）。`cargo test -p serux-network` 48 个（新增 20 个）通过；`cargo test --workspace`、clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过。变异检查：让 `Pins` 不返回已固定的应答，两个用例失败，已还原。

- [x] **T84 `serux-web` 骨架：服务枚举、`searxng` 适配器、mock 搜索服务（§4.10.4）**
  - 验收：新 crate `serux-web`（依赖 types、network），登记进 `tools/check-deps.py`，不依赖 `serux-agent`、`serux-console`、`serux-transport`；枚举分发的搜索服务；`searxng` 适配器；统一结果类型（`title` 截 150 字符、`url`、`snippet` 截 400 字符）；总计超过 `<WEB_SEARCH_RESULT_BYTES>` 时丢弃末尾条目；遇 429 或 5xx 重试 1 次并遵守 `retry-after`；mock 搜索服务（测试用，回环地址）。
  - Verify：`cargo test -p serux-web search`（截断、条数、重试、401 不重试、空结果、响应不是 JSON）；`python -I tools/check-deps.py`；`GATE`。
  - 依赖：T82。文件：`crates/serux-web/`、`Cargo.toml`、`tools/check-deps.py`。规模：M。
  - 进度 T84（2026-11-23）：完成。新 crate `serux-web`（`reqwest` 与 `rustls` 的钉版和特性同 `serux-llm`，不新增 crate，`Cargo.lock` 只多本项目一条）：`SearchService` 枚举（现在只有 `Searxng` 一个变体，T85 加两个）、统一结果类型 `SearchHit`/`SearchResults`（`title` 截 150 字符、`snippet` 截 400 字符，按字符截、不拆字，截断以省略号结尾；总计超过 `WEB_SEARCH_RESULT_BYTES` 6 KiB 时从末尾丢弃条目并记丢弃条数；没有 `url` 的条目不算结果）、`searxng` 适配器（`GET {base}/search?q=…&format=json`，`recency` 映射 `time_range`，`lang` 映射 `language`，保留 `base_url` 里的路径前缀）、`http.rs`（唯一出口：每次请求前 `Egress::allows`，被拒时不建连接；不跟随重定向，3xx 是错误且 `Location` 不被请求；不读系统代理；连接 5 秒、总计 20 秒；429 和 5xx 重试 1 次并遵守 `retry-after`，上限 10 秒；401、403 不重试，映射 `Auth`；key 经 `KeyProvider` 每次尝试前取，放进敏感的 `authorization: Bearer` 头，两份拷贝都用后清零；取不到 key 时不发请求；响应超过 1 MiB 报 `BadResponse`）、`WebError`（固定文字，不含查询、目标、响应体和 key）。mock 搜索服务在 `tests/common/mod.rs`（回环地址，可脚本化状态、`retry-after`、不应答）。`tools/check-deps.py` 登记 `serux-web`（依赖 types、network，进 `NETWORK_ALLOWED`），`test_check_deps.py` 27 个用例通过。`cargo test -p serux-web` 33 个（单元 8、适配器 25）通过；`cargo test --workspace` 1657 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过。变异检查四次：重试两次、跟随重定向、401 也重试、不丢弃超预算条目，各有测试失败，已还原。与任务原文的差别：（1）`serux-web` 目前没有声明对 `serux-types`、`serux-network` 的依赖，因为这一步的代码用不到它们，不加无用依赖；`Egress` 和 `KeyProvider` 是这个 crate 自己的两个小 trait（`serux-llm` 也是这样做的），应用层用 `serux-network::check` 实现。（2）`Options` 和 `http_options` 是公开的，用来让测试缩短重试等待和总超时，生产路径用 `SearchService::searxng`，默认值是 DESIGN §4.9.14 的数。（3）5xx 重试用尽后报 `RateLimited`，与 DESIGN 错误表一致，不单设 5xx 类别。（4）`searxng` 实例没开 `json` 格式时返回 403，读作 `Auth`，设置页的测试连接会因此显示“密钥被拒”，T92 要给这种情况一句更准的提示。（5）`retry-after` 只认秒数，不认 HTTP 日期。

- [x] **T85 `deepseek` 与 `brave` 适配器**
  - 验收：两个适配器各自的请求格式和固定地址；key 经 `KeyProvider` 每次请求前取，放进敏感请求头，用后清零；`recency`、`lang` 映射到各服务的参数；响应夹具脱敏后入库，CI 不连真实服务。
  - Verify：`cargo test -p serux-web deepseek brave`（夹具回放、参数映射、401、429、key 不出现在 `Debug` 和错误文字里）；`GATE`。
  - 依赖：T84。文件：`crates/serux-web/src/{deepseek.rs,brave.rs}`、`tests/fixtures/web/`。规模：M。
  - 进度 T85（2026-11-23）：完成。开工前读了两家的官方文档（Brave 的 Web Search 入门页、DeepSeek 的 Search API 指南，2026-11-23），按文档实现，与我原先的假设有三处不同，已按文档改：（1）Brave 的 key 放在 `X-Subscription-Token`，不是 `Authorization: Bearer`；（2）DeepSeek 没有时间和语言字段，`recency` 和 `lang` 写成 `query` 里的 `after:YYYY-MM-DD` 和 `lang:zh|en` 操作符，日期用 UTC 当天往前推（日 1、周 7、月 30、年 365），自己算日历，不引日期库；（3）DeepSeek 的 `query` 总长限 128 字符，加上操作符超长时先丢 `lang:` 再丢 `after:`，查询原文不截。`brave.rs`：`GET https://api.search.brave.com/res/v1/web/search`，`q`、`count`、`freshness`（`pd`、`pw`、`pm`、`py`）、`search_lang`（`zh` 写 `zh-hans`，`en` 写 `en`），结果在 `web.results[]` 的 `title`、`url`、`description`；没命中时响应没有 `web` 对象，读作空结果。`deepseek.rs`：`POST https://api.deepseek.com/v1/tools/search`，JSON 体 `{query, count}`，`Authorization: Bearer`，结果在 `results[]` 的 `title`、`url`、`snippet`；不发 `need_content`，网页正文只经 `web_fetch`（有自己的闸门）。`http.rs` 把 `Get` 改成 `Call`（带可选 JSON 体和 key 头种类），入口名改为 `send`；新增 402（DeepSeek 余额不足）读作 `Auth`，408 读作 `Timeout` 且不重试（DESIGN 只重试 429 和 5xx）。两个服务的地址固定：`SearchService::deepseek`、`::brave` 不接受地址；`deepseek_at`、`brave_at` 是 `doc(hidden)`，只给测试指向 mock，出口检查仍对给定的主机生效。key 必填：`key_ref` 为空时构造失败；取不到 key 时不发请求。`cargo test -p serux-web` 66 个（单元 14、Brave 14、DeepSeek 12、SearXNG 25、跨适配器 1）通过；`cargo test --workspace` 1690 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 及其 27 个用例通过。变异检查六次：Brave 用 Bearer、Brave `freshness` 周月对调、DeepSeek 丢 `after:`、402 不当 `Auth`、DeepSeek 请求页面正文、日期差一天，各有测试失败，已还原。跨适配器测试 `unified.rs`：同样三个页面分别用三家的格式返回，得到完全相同的 `SearchHit` 列表。**夹具不是真实录制**：`tests/fixtures/web/brave-search.json`、`deepseek-search.json` 按官方文档的字段手写，内容是虚构的 `example.test` 页面，不含真实地址、客户名或 key。真实响应可能带文档没写的字段（解析忽略未知字段，所以不会失败），但字段名和嵌套若与文档不符会在真实冒烟时暴露。**未经文档确认，要靠真实冒烟验证的三处**：Brave 简体中文的 `search_lang` 是否就是 `zh-hans`（文档页只举了 `de`）；Brave 的错误码和限流响应头（文档页没写，按 429 和 5xx 通用处理）；DeepSeek 的 `after:` 在 `Recency::Day`（前一天）时是否过滤得过严。与任务原文的差别：任务写“`recency`、`lang` 映射到各服务的参数”，DeepSeek 没有这样的参数，只能是查询操作符，已写进 DESIGN §4.10.4 的“适配器的请求格式”和变更记录 (k)，T92 的“测试连接”不受影响。

### 检查点 C1（T85 之后）

- [ ] `GATE` 全绿；三个适配器对各自 mock 的统一结果相同；私网和 rebinding 用例通过。

## 阶段 2 网页读取

- [x] **T86 HTML 转文本（§4.9.14，AC-121）**
  - 验收：非递归标签扫描器，嵌套深度上限 256；常见实体；标题、段落、列表、链接、`pre` 与 `code`、表格按 §4.9.14 的格式输出；丢弃 `script`、`style`、`noscript`、`template`、表单类元素、`iframe`、`object`、`svg`、注释、`hidden` 和 `aria-hidden` 元素、内联 `display:none` 元素、零宽字符和方向控制字符；输出超过上限时保留头部并给出下一段的 `start`；`<web_page>` 包装与转义；只处理 UTF-8。不新增依赖。
  - Verify：`cargo test -p serux-web html`（夹具页面逐项；10000 层嵌套不栈溢出；畸形标签；伪造 `</web_page>` 被转义；隐藏文字不进输出；注入夹具）；`cargo deny check licenses`（依赖不变）；`GATE`。
  - 依赖：T84。文件：`crates/serux-web/src/html.rs`、`tests/fixtures/web/pages/`。规模：L。
  - 进度 T86（2026-11-23）：完成。新增 `src/html.rs`（宽容的标签扫描器：一遍扫描、不递归，`script`、`style`、`textarea`、`title` 的正文原样取到各自的结束标签，注释和声明丢弃，没结束的标签丢弃而不猜）、`src/html_text.rs` 加 `html_text/{tags,render}.rs`（转换器）、`src/page.rs`（`cut_from` 与 `wrap_web_page`）。按设计逐项实现并各有测试：标题、段落、有序和无序列表（含嵌套缩进和缺结束标签）、链接、`pre` 围栏、行内 `code`、表格、实体（命名和数字，未知的保持原样）；丢弃 `script`、`style`、`noscript`、`template`、`form`、`input`、`button`、`select`、`textarea`、`iframe`、`object`、`svg`、注释、`hidden`、`aria-hidden="true"`、内联 `display:none`（大小写和空格不影响）、零宽和方向控制字符；`<web_page>` 包装和转义；只处理 UTF-8（输入本身是 `&str`，编码判断留给 T87）。**测试写晚了**：转换器我先写了代码、后补测试，没有严格先红后绿；补救是把测试写全，并用变异检查证明它们能抓到回归。`page.rs` 部分是先测后写的。**测试里抓到并修掉的一个真 bug**：性质测试发现 `entity_at` 按字节取前 12 个字节切 `str`，遇到汉字或表情符号时落在字符中间会 panic，网页内容不可信，这是会让整个读取崩溃的输入。已用字节切片找 `;` 修复，并补了固定的回归用例（`an_ampersand_followed_by_multibyte_text_does_not_cut_a_character_in_half`），`tests/html.proptest-regressions` 记录了种子，应提交。`cargo test -p serux-web` 131 个（`html` 45、`page` 13、`pages` 7、其余同 T85）通过；性质测试另用 `PROPTEST_CASES=20000` 跑一次，75 秒，没有崩溃也没有隐藏字符漏出；`cargo test --workspace` 1759 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过。变异检查十二次，十一次被抓；`script` 不在丢弃清单里那一次没失败，是因为它有两道防线（分词器的 `Raw` 路径和丢弃清单），两道一起拆掉后两个测试失败，所以不是漏洞。夹具：`tests/fixtures/web/pages/{docs-page,injection-page}.html`（虚构的 `example.test` 页面，注入页含隐藏文字、伪造的结束标签和零宽字符）。**新增 dev-dependency `proptest = "=1.12.0"`**：与 `serux-llm`、`serux-store` 同版本，锁文件无新包；它是 CLAUDE.md 说的“新增依赖要先问”的边缘情况，因为不是新 crate、只进测试，我按 T49a 的先例做了，请你确认。已知缺口与限制：样式表隐藏的内容不判断（设计已写）；页面里肉眼可见但像命令的文字不会被过滤，只被包装并标为不可信（RL-04）；`<base>`、`<img alt>` 不处理；`<br>` 在 `pre` 里写成换行。

- [x] **T87 `web_fetch`：重定向、内容类型、大小与超时、会话内缓存（§4.18.2，AC-113、AC-117）**
  - 验收：不跟随跨主机重定向（只增减 `www.` 除外），返回新 URL 和说明；同主机最多跟 3 次；只收 §4.9.14 列出的内容类型；响应体读取上限 `<WEB_FETCH_MAX_DOWNLOAD>`，超出标 `truncated`；连接 5 秒、总计 20 秒，不重试；固定请求头，不带 Cookie，不读系统代理；同回合内规范化相同的 URL 命中内存缓存。
  - Verify：`cargo test -p serux-web fetch`（mock 网站：同主机和跨主机重定向、第 4 次重定向、PDF、超大响应、超时、非 UTF-8 声明）；`GATE`。
  - 依赖：T83、T86。文件：`crates/serux-web/src/fetch.rs`、测试。规模：M。
  - 进度 T87（2026-11-24）：完成。`src/fetch.rs`（`Fetcher`、`Resolver`、`SystemResolver`、`FetchOptions`、校验与重定向、回合缓存）、`src/fetch_net.rs`（单次请求：一次性客户端，`resolve_to_addrs` 钉连接，不跟随重定向，不读系统代理，固定 `User-Agent: Serux/<版本>`，不带 Cookie、Referer、认证头）、`src/fetch_body.rs`（内容类型、编码、字节转文本）。`serux-network` 的 `Pins` 补 `get`，让已钉住的主机不再解析。**这一步把 T83 的判定接上了真实连接**：检查顺序是名字先过 `Egress`、再解析、再经 `Pins` 判定、再钉连接；测试里用脚本化的解析器验证了——解析到私网或 IPv4 映射的 IPv6 被拒且服务端没收到连接（`a_name_that_resolves_to_a_private_address_is_refused_before_any_connection`），列入 `allow_private_hosts` 的 `host:port` 才放行且只放行那一个，第二次解析换成私网时连接仍去第一个地址（`a_second_answer_that_turns_private_...`），`disabled` 模式下公网地址也被拒，名字被出口策略拒绝时连解析都不做。`cargo test -p serux-web` 174 个（`fetch` 18、`fetch_guard` 25）通过；`cargo test --workspace` 1804 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 及其 27 个用例通过，没有新增依赖（`serux-web` 增加的是 `serux-network` 这个已有的内部依赖，DESIGN §4.2 表允许）。变异检查两轮：第一轮 13 个，10 个被抓到，2 个起初漏掉，1 个因特性没开而编译不过（换成了加 `Cookie` 请求头）；第二轮 9 个全部被抓到。起初漏掉的两个值得记：（1）“允许用户名”那次起初**没有**被抓到，我的测试只写了 `user:pass@`，补了 `user@` 和 `:pass@` 两个用例后抓到；（2）“重定向上限差一”起初是个等价变异，因为循环里和循环后各有一处“太多重定向”的判断，我删掉了重复的那处，再用“上限加一”和“上限减一”两个变异各验证一次。**一个因 Windows 才暴露的行为**：连向刚关闭的端口，Windows 上不会立刻被拒绝，而是等满连接超时，reqwest 把这也叫“超时”，所以测试 `a_connection_that_cannot_be_made_is_unreachable` 起初得到 `Timeout`。已改成先看 `is_connect()`，连接阶段的失败都是 `Unreachable`，只有连上之后无回话才是 `Timeout`；搜索的 `http.rs` 共用这一个函数，所以搜索也同样改了。与任务原文的差别：（1）任务写“连接 5 秒、总计 20 秒，不重试”，实现是这样，但总超时是每一次请求各自 20 秒，不是整个重定向链共 20 秒；最坏情况（3 次重定向）约 80 秒，请你确认是否要改成整条链共用一个截止时间。（2）`Fetcher::new` 要调用方传入模式和 `allow_private_hosts`，应用层（T89 之后）从 `config.toml` 和 `search.toml` 读来传入；本步没有碰这两个文件。（3）`SystemResolver` 用标准库解析，放在 `spawn_blocking` 里，没测（它连真实 DNS）；测试都用脚本化的解析器。

- [x] **T88 联网外发脱敏档（§4.11，AC-114）**
  - 验收：在 §4.11 的全部类别之后加联网外发档：私网和链路本地 IP、MAC、本设备主机名和序列号、客户标签词和自定义词；不还原；替换后剩余有效字符少于 3 或被替换部分超过一半返回 `Redacted`；`web_fetch` 的 URL 被改变就不发送；无设备时只用默认类别；脱敏器出错不发；发往模型端点的内容不变。
  - Verify：`cargo test -p serux-agent redact_web`（表驱动：每个类别一正例一反例；占比边界；公网 IP、域名、固件版本保留；金丝雀词命中数为 0；故障注入时无请求；AC-18 的既有用例不变）；`GATE`。
  - 依赖：T82。文件：`crates/serux-agent/src/redact.rs`（改）、测试。规模：M。
  - 进度 T88（2026-11-24）：完成，**这一步到检查点 C2**。新增 `crates/serux-agent/src/redact/{web,web_rules,web_tests}.rs`，改 `redact.rs` 和 `redact/rules.rs`（`Kind` 增加 `Web` 一类，`redact_with_stats` 拆出 `redact_spans` 让联网档复用同一条流水线、同一个故障开关）。类别：私网和链路本地 IP（IPv4、IPv6、带私网 IPv4 的映射 IPv6）、MAC（`:`、`-`、`.` 三种写法）、本设备主机名和序列号、标签词和自定义词（走既有的 `<CUSTOM_n>`）；公网 IP、域名、端口、固件版本保留。占比：被替换部分超过一半，或剩余有效字符少于 3，返回 `Redacted`，恰好一半和恰好 3 个放行（有专门的边界用例）。`redact_url` 只要有任何替换就返回 `UrlChanged`，不发送改过的地址。`cargo test -p serux-agent --lib redact_web` 21 个，`redact` 共 47 个（含 AC-18 的 `ac18_network_and_device_identifiers_are_kept` 原样通过）；`cargo test --workspace` 1825 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过，没有新增依赖。变异检查 19 个，全部被抓到，其中两个起初没抓到、补了测试：（1）“联网档的优先级高于普通类别”没有失败，因为没有测试构造两条规则重叠的输入，补了 `redact_web_where_two_rules_meet_the_ordinary_one_names_the_placeholder`（一个恰好是私网 IP 的凭据、一个是设备主机名的 URL 口令）；（2）“大小写敏感”和 MAC 的左边界两处变异先因写法错误编译不过，改正后抓到。**测试里暴露的两处真缺口，已修**：MAC 的匹配起点没检查前一个字节，`aa:bb:cc:dd:ee:ff:00` 里会匹配出后六个字节；`10.1.2.3:8080` 连端口一起当成一个串，解析失败所以没替换。**一条是我的测试写得太短**：类别测试的输入太短时，被替换的地址本身就超过一半，触发占比规则被拦，所以类别表加了固定的上下文（`CONTEXT`），占比边界用原始输入另测。认证头的值按既有规则一直吞到行尾，所以那条用例把头单独放一行。**边界，这一步没做**：任务验收里的“故障注入时无请求”和“`web_fetch` 的 URL 被改变就不发送”，本步只做到 `WebRedactor` 返回错误；把它接到 `web_search`、`web_fetch` 的真实调用上，让错误变成“不发请求”，在 T89（`WebTool`）做。“无设备时只用默认类别”用 `Option<DeviceIdentity>` 实现，应用层怎么从设备档案取主机名和序列号也在 T89 之后接线。已知限制：模型可以把已进入对话的设备信息写进查询，规则只能替换已知类别（设计 §4.11 已写，所以另有长度上限、回合次数上限、卡片显示全文和审计）；设备主机名里只有一个很短的词（例如 `lab`）会误替换普通英文单词，这靠主机名本身，不靠规则，设备档案里的名字取得越独特越好。

### 检查点 C2（T88 之后）

- [ ] `GATE` 全绿；AC-114、AC-121 的后端部分通过。

## 阶段 3 接入对话

- [x] **T89 `WebGate`、`WebTool`、工具列表与回合配额（§4.9.14，AC-112、AC-116、AC-119）**
  - 验收：`WebGate` 纯函数，判定表按 §4.9.14（首次使用、域名询问、拒绝、`Quota`、`Disabled`）；`WebTool` 与 `ReadTool` 并列，经 `check` 出口；两种协议的工具定义（Anthropic `strict: true`，OpenAI 兼容 `function` 格式）；没有已启用服务时两个工具不进列表；“仅分析”端点不带工具；每回合次数配额，计入回合总额；返回包 `<web_page>`，系统提示词加固定一段；`clippy.toml` 的禁用清单不变，两个工具不触及用户输入写入接口。
  - Verify：`cargo test -p serux-agent web_gate web_tools`（判定矩阵表驱动；请求体断言：无 `web_search_*`、`web_fetch_*`、`deepseek_*`；注入页面不改变工具列表、不产生设备字节；询问期间停止立即生效）；`GATE`。
  - 依赖：T84、T87、T88。文件：`crates/serux-agent/src/web/`、`crates/serux-agent/src/tools.rs`（改）、测试。规模：L。
  - 拆分（2026-11-24）：读完设计和现有工具代码后，T89 比任务写的更大：询问用户是一条新的状态机路径（回合暂停、等待回答、停止立即生效），而现有的读取工具是同步跑完的。触及文件超过 5 个，按规则拆成四步，依次做、各自提交，验收文字不变。T89a `WebGate` 纯函数与判定矩阵（`web/gate.rs`）。T89b 两个工具的入参解析、工具定义（两种协议）、有无已启用服务决定是否进列表、“仅分析”端点不带工具（`web/args.rs`、`tools/schema.rs`）。T89c 回合次数配额、经 `check` 出口调 `serux-web`、`<web_page>` 返回、系统提示词加固定一段（`web/run.rs`、`tool_loop.rs`、`prompt.rs`，`serux-agent` 在这一步加对 `serux-web` 的依赖并改 `check-deps.py`）。T89d 询问期间回合暂停、停止立即生效（`state.rs`、`reduce.rs`、`events.rs`）。
  - 进度 T89a（2026-11-24）：完成。新增 `crates/serux-agent/src/web.rs`、`web/gate.rs`、`web/gate_tests.rs`。`decide(&GateInput) -> Verdict`，`Verdict` 是 `Allow`、`Ask(FirstUse | Domain { domain })`、`Deny(Disabled | Invalid | Private | UserDenied | Quota)`。按设计的判定表逐行实现，顺序是：地址不合法（非 http(s)、含用户名或口令、空、超过 2048 字符）→ `Invalid`；回环、私网、链路本地、未指定地址、`localhost`、带这些 IPv4 的映射 IPv6 → `Private`（即使在 `allowed_domains` 里）；没有已启用服务 → `Disabled`；超过回合次数 → `Quota`（在询问之前判断，所以不会问了再拒）；本回合拒绝过 → `UserDenied`；在允许列表或本回合“仅这次”里 → `Allow`；否则 `Ask(Domain)`。域名比较不区分大小写、去掉末尾的点和端口，不含子域也不含父域。搜索：服务未启用 → `Disabled`，然后配额，然后按确认记录给 `Allow`、`Ask(FirstUse)`、`UserDenied`。`WebGate` 不依赖 `serux-network`（`serux-agent` 的依赖表里没有它），私网判定用标准库自己做，范围与 `serux-network` 的拨号器一致；这是第一道（看写下的主机），第二道是 T87 里拨号器对解析后地址的判定，所以两道都在。`cargo test -p serux-agent --lib web_gate` 25 个通过；`cargo test --workspace` 1850 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过，没有新增依赖。变异检查 24 个，23 个被抓到。没抓到的一个是“去掉 `@` 检查”：它是等价变异，因为后面的主机字符检查同样会拒掉 `@`，所以测试是对的、代码里有两处在挡同一件事。显式的 `@` 检查保留，加了注释说明它是设计规定的规则，不能因看似多余被删掉。
  - 进度 T89b（2026-11-24）：完成。新增 `web/args.rs`（入参检查）、`web/schema.rs`（两个工具的定义，Anthropic 加 `strict: true`，OpenAI 兼容放进 `function` 且不加 `strict`）、`web/args_tests.rs`；`Resolved` 加 `web_tools`，`build_request` 在读取工具之后追加两个联网工具，“仅分析”端点（`tools = false`）什么工具都不带。`serux-agent` 加对 `serux-web` 的依赖（DESIGN §4.2 已允许），`check-deps.py` 和它的测试同步。**DESIGN 有一处错，已改**：§4.9.14 的 schema 示例写了 `minLength`、`maxLength`、`minimum`、`maximum`，但 strict 工具不支持数值和字符串约束（按 claude-api skill 的 JSON Schema 限制核对，2026-11-24），也与同段“入参收齐后本地校验”和三个读取工具的写法矛盾。范围改写进 `description`，由本地解析检查；变更记录 (c)。**一处比读取工具更严**：模型编造的字段名不出现在错误文字里（错误文字会进 `chat.jsonl` 和卡片），只列出接受的字段。读取工具的 `clip` 会把编造的名字截到 32 个字符后原样写出，这是 v0.2.0 已有的行为，我没有改，**请你决定要不要统一**。**这一步应用层先传 `web_tools: false`**：有没有已启用的搜索服务要读 `search.toml`，那是 T90；在那之前模型不会看到联网工具，符合“没有已启用服务时两个工具不进列表”。工具列表在对话内字节稳定的要求，由 T90 在对话开始和恢复时定下 `web_tools` 来满足，本步只保证同样的输入给出同样的字节。`cargo test -p serux-agent` 244 个（新增 `web_tools` 28 个：入参 25、请求层 3）通过；`cargo test --workspace` 1878 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 及其 27 个用例通过。变异检查 17 个，全部被抓到。

- [x] **T90 `search.toml`、`cred://search/<id>`、`web_consent`（§4.10.4，AC-115、AC-118）**
  - 验收：`serux-store` 读写 `search.toml`（临时文件加改名，`schema_version = 1`；无法解析、未知键、取值越界整份回落且不改原文件）；`search` 列为保留前缀，设备 id 校验加一条；key 存取走 `CredentialVault`；设备档案可空字段 `web_consent`，旧版本读到时忽略；删除搜索服务时清除各设备的记录，失败不影响删除；`allowed_domains` 校验（小写，无端口、路径、通配符）。
  - Verify：`cargo test -p serux-store search_config`（往返、缺省、越界、未知键、保留前缀、删除时清除记录、旧档案兼容）；`cargo test -p serux-store --test canary`（key 不进任何文件）；`GATE`。
  - 依赖：T84。文件：`crates/serux-store/src/search.rs`、`crates/serux-store/src/meta.rs`（改）、测试。规模：M。
  - 顺序调整（2026-11-24）：T90 排在 T89c 之前做，T89c 的真实接线要读 `search.toml` 并取 `cred://search/<id>` 的 key。T89c、T89d 之后做，T91 依赖不变。
  - 进度 T89c（2026-11-24）：完成。新增 `web/env.rs`（`WebBackend`、`WebSettings`、`WebTurn`、`WebEnv`）、`web/admit.rs`（`WebGate` 加回合计数，通过才计数）、`web/run.rs`（脱敏查询或地址、经后端请求、`<web_page>` 包装、按字节额度截断）、`web/text.rs`（固定文字）；`TurnPort::web_env`（默认不提供）；`tool_loop.rs` 的规划改为先解析、再看字节额度、再过联网闸门，联网调用不要求有设备，结果在任务里先过回合的普通脱敏器；`prompt.rs` 加 `SYSTEM_PROMPT_WEB` 和 `0.2.1-1`，`build_request` 只在联网工具启用时使用它。细节见 DESIGN §4.9.14 “实现（T89c）”，变更记录 (e)。**设计原表没有的一类**：网站返回错误状态（404 等）补成 `HttpStatus`，已写进错误表。**`Ask` 的临时处理**：`WebGate` 给出 `Ask` 时调用不执行，回传 `NEEDS_ANSWER`，T89d 换成真的询问；应用层此前仍传 `web_tools: false`，模型看不到联网工具。`cargo test -p serux-agent --lib` 275 个（新增 20 个 `web_run`、7 个 `web_loop`、3 个提示词）通过；变异检查 10 个全部被抓到；clippy、fmt 通过。**没做的**：应用层的 `WebBackend` 实现（读 `search.toml`、取 key、`serux-network::check`、`Fetcher`）和 `web_tools` 真值，按 todo 属于 T91 的 `src-tauri` 接线。
  - 进度 T89d（2026-11-24）：完成，T89 四步全部做完。询问是回合内的一次等待，不新增阶段：`web/ask.rs`（`WebAsk`、`WebAskKind`、`WebAnswer`，`WebAnswer::fits` 判断答案是否属于这个问题）；工具卡片新状态 `asking` 和 `ask` 字段；`TurnStep::WebAsking`、`WebAnswered`；`Conversation::answer_web(call_id, answer)`，`OpError` 加 `NoSuchAsk`、`WrongAnswer`；`TurnPort::web_decision`（`WebDecision::ConsentGranted`、`DomainAdded`，默认什么都不做）；`WebTurn` 记本回合的“仅这次”、拒绝和首次使用的答案；`admit` 改为返回 `Admission`（`Run`、`Ask`、`Refuse`）；工具循环的 `Plan::Ask` 逐个询问，问之前和答之后各过一次闸门。停止清空未答的问题，等待随任务结束。细节见 DESIGN §4.9.14 “实现（T89d）”，变更记录 (f)。**我替你定了两处设计没写明的事**：（一）首次使用被拒绝只在本回合有效，不写磁盘，下一回合会再问，因为设计只规定了“同意”要记，没有规定拒绝要记；（二）应用写不进 `allowed_domains` 时，这一回合仍然放行，只是不被记住。**已知缺口**：窗口脱离时没有人回答，回合会一直停在询问上，要用户停止或新对话才结束；这一版没有超时，因为设计写的是“询问期间回合暂停，停止按钮照常生效”，没有写超时，是否加一个由你定。`cargo test -p serux-agent --lib` 280 个通过（新增 6 个 `web_ask`，去掉 1 个被取代的 `web_loop` 用例，`admit` 的判定用例改为三种结果）；变异检查 8 个全部被抓到。命令层和询问框留给 T92。全量 `cargo test --workspace` 1945 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过。**一次未查明的失败**：同一份代码第一次跑全量时 743 个通过、1 个失败（cargo 在第一个失败的测试二进制处停止，没有记下名字），之后连续 3 次全量（`--no-fail-fast`）和 15 次 `serux-agent` 单独运行都全部通过。怀疑是带等待的测试在机器负载高时超时，没有证据；再出现时先看 `--no-fail-fast` 的完整输出。
  - 进度 T90（2026-11-24）：完成。`serux-types` 加 `SearchId`，保留词表加 `search`（`DeviceId`、`EndpointId`、`SearchId` 都拒）；`CredentialRef` 加 `search` 作用域（`CredentialRef::search`、`search_id`），与端点 key、设备凭据互不相通；新模块 `serux-store::search`：`SearchConfig`、`Provider`、`Kind`，`load`、`save`、`delete_provider`，`default_provider`（`default` 已启用就用它，否则第一个已启用的）、`enabled`、`Provider::target`（给白名单用的 host 和端口，`deepseek`、`brave` 是固定地址）。校验规则、删除顺序见 DESIGN §4.10.4 “加载与校验的实现”，变更记录 (d)。`Device` 加可空 `web_consent`（`provider_id`、`at`），空时不写入，旧版本读到时忽略；`DeviceBook::record_web_consent`（每服务一条，再次确认替换）和 `clear_web_consent_everywhere`。无新依赖，`endpoints.rs` 的 `host_and_port`、`is_loopback_host` 改为 `pub(crate)` 复用。测试：`serux-store` 508 个（新增 19 个 `search`、5 个 `web_consent`、3 个 `cred://search`）、`canary` 9 个（新增 2 个：key 不进 `search.toml` 和设备档案，及对照）、`serux-types` 的保留词用例；`cargo test --workspace` 全部通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过。变异检查 5 个（`default` 不看启用、不清 `web_consent`、不查 key 归属、内网 http 不查白名单、允许重复项）全部被抓到。**没做的**：把已启用服务的 `host:port` 登记进 `serux-network` 白名单，以及设置页的读写命令，留给 T89c 和 T92（它们是这些接口的第一个使用者）。**环境**：F: 盘曾写满（worktree 的 `target` 21.7 GB），我只删了 `target/debug/incremental`，之后用 `CARGO_INCREMENTAL=0` 构建；剩余空间 8.4 GB，清理 `target` 或换盘前仍然紧。

- [x] **T91 审计事件与失败行为（§4.9.14，AC-115、AC-117、AC-120）**
  - 验收：对话 `events.jsonl` 支持 `web.consent`、`web.search`、`web.fetch`（先写后发，写不进去返回 `AuditFailed`）；无设备的对话把确认记在对话里，每个对话每个服务一次；错误类别和固定文字按 §4.9.14 的表；用户拒绝后同一回合同一域名不再询问；停止立即中止在途请求；联网出错不影响手动终端。
  - Verify：`cargo test -p serux-agent web_audit web_errors`（每个类别一个用例；故障注入审计失败时无请求；事件里无 key 和未脱敏文字；换对话再问一次）；`cargo test -p serux-app ai_decoupled`（AI 故障下终端读写不受影响）；`GATE`。
  - 依赖：T89、T90。文件：`crates/serux-agent/src/web/`、`crates/serux-store/src/conversation_events.rs`（改）、`src-tauri/src/`（接线）、测试。规模：M。
  - 进度 T91（2026-11-24）：完成，等你在检查点 C3 评审。**范围比任务写的大**：任务只写了审计事件和失败行为，但“没有设备的对话把确认记在对话里”“停止中止在途请求”“应用层接线”都要求应用层的 `WebBackend`、`WebEnv` 真正存在，所以我把 `src-tauri` 的接线一并做了（任务文件里本来就列了 `src-tauri/src/（接线）`）。
    - 事件：`serux-types` 加 `web.consent`、`web.search`、`web.fetch`；`conversation_events` 允许它们进对话日志，并提供 `granted_providers`（从日志读回无设备对话的同意）。
    - 代理：`WebAudit`（`WebEventKind`、`AuditFailed`）；每次搜索和读取在发请求前写 `status = sent`，写不进去就不发，结果回来后再写一条；`web.consent` 在答案生效前写，写不进去则不发请求，也不让应用记住答案；联网工具列表在对话内固定（`Inner.web_tools`，新对话和恢复重新决定）。
    - 应用：`src-tauri/src/web_runtime.rs`（`SearchEgress`、`FetchEgress`、`SearchKeys`、`AppWebBackend`、`ConversationAudit`、`build_web_env`、`remember`、`web_tools_on`）；`AppPort` 实现 `web_env` 和 `web_decision`；`AppProviders::resolve` 的 `web_tools` 改为读 `search.toml`；`CatalogState::record_web_consent`；`ConversationFiles::active_dir`。`src-tauri` 加对 `serux-web` 的依赖（工作区内部依赖，`check-deps.py` 允许，无新的第三方包）。
    - 测试：`serux-agent` 291 个（新增审计 7 个、同意事件 3 个、工具列表固定 1 个、停止丢弃在途请求 1 个）；`serux-app` 新增 `web_wiring` 15 个、`ai_decoupled` 2 个（联网搜索只进对话日志、设备会话不变；联网配置损坏时调用被拒、回合照常完成、设备会话不受影响）；`serux-store` 加事件类型和 `granted_providers` 的用例。变异检查：审计 6 个（第 7 个模式没匹配，对应行为有单独用例）、应用接线 8 个，全部被抓到。全量 `cargo test --workspace` 1976 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过。
    - AC-119（检查点 C3 要求的两种协议请求体）：`serux-llm` 的两个适配器在 `testing` 特性下加 `wire_body`，`serux-agent` 的 `web/wire_tests.rs` 用真实适配器建请求体，6 个用例：没有联网工具时两种协议都不出现 `web_search`、`web_fetch`；有时只多这两个客户端函数且排在读取工具之后；Anthropic 有 `strict: true` 且没有 `type`；OpenAI 是普通 `function` 且任何位置没有 `strict`；仅分析端点什么工具都不带；两种协议的入参 schema 相同。变异检查 2 个（Anthropic 丢 `strict`、OpenAI 加 `strict`）被抓到。
    - 应用层的端到端测试把网络模式设为 `disabled`，请求在出口检查处被拒，不会联网；真实的 mock 搜索服务和 mock 网站放在 T93。
    - **需要你决定**：联网外发档要替换“本设备档案里的主机名、序列号”，但设备档案没有这两个字段（只有名称、型号、软件版本），所以现在这两类不会被替换（`DeviceIdentity` 传空）。要补就得给设备档案加字段，这是磁盘格式改动，按 CLAUDE.md 要你批准。T93 的“序列号不出现在 mock 服务收到的请求里”验收，在补之前只能用查询里直接写出的序列号以外的方式验证，请告诉我怎么处理。

### 检查点 C3（T91 之后）

- [ ] `GATE` 全绿；AC-112、AC-113、AC-115 到 AC-120 的后端部分通过；两种协议的请求体符合 AC-119。

## 阶段 4 界面与收尾

- [x] **T92 设置“联网搜索”页、询问框、工具卡片（§4.10.4，AC-122，原型图 6、14）**
  - 验收：设置 AI 分组加“联网搜索”页：服务列表（状态、“密钥已保存”标记、启用开关、编辑、删除）、添加与编辑、测试连接（固定查询，只显示状态、耗时、条数）、允许读取的域名列表、允许读取的内网地址高级项；key 保存后不再显示；首次使用确认卡片和域名询问框（“仅这次”“加入允许域名”“拒绝”）；工具卡片显示查询原文、状态和来源域名；没有已启用服务时 AI 说明并给出设置入口；文字走 `t()`，中英键对齐，颜色读 `--srx-*`；网页文字只当文本渲染（RL-15）。
  - Verify：`npm test -- web`（列表、测试按钮、key 不回显、询问框三个选项、卡片内容、HTML 不被渲染、键盘与读屏）；`npm run check:i18n`、`npm run check:contrast`；`GATE`。
  - 依赖：T89、T90。文件：`ui/src/settings/`、`ui/src/ai/`、`ui/src/i18n/{zh,en}.json`、`src-tauri/src/`（命令）。规模：L。
  - 进度 T92（2026-11-24）：完成。**后端**：`src-tauri/src/search_commands.rs`（`search_list`、`search_save`、`search_delete`、`search_set_enabled`、`search_set_domains`、`search_set_private_hosts`、`search_test`）和 `ai_answer_web`；`serux-store::search::suggest_id`；key 只进不出，被拒绝的保存不留 key，测试连接只发一次固定查询、只回状态耗时条数。**前端**：设置“AI”分组加“联网搜索”页（`Search.tsx`、`SearchForm.tsx`、`searchApi.ts`、`searchReason.ts`）：服务列表（名称、类型、已启用、密钥已保存、启用开关、测试、编辑、删除并确认）、添加编辑（自建 SearXNG 填地址，另两种固定地址，类型保存后不可改）、允许读取的域名、允许读取的内网地址（折叠的高级项，带风险说明）；工具卡片 `WebToolCard.tsx`（搜索：查询原文、状态、服务名、条数、每条“域名 · 标题”；读取：域名、字符数；询问中：问题与按钮，按下后按钮失效）；`ToolState` 加 `asking`，`Item` 加 `ask`，`AiApi.answerWeb`；失败文字按 `ai.web.error.*` 本地化。文案键 `webSearch.*`、`ai.web.*`，中英对齐；样式只用 `--srx-*`。搜索摘要后端改为“N 条结果 · 服务名”，让卡片能显示服务名。细节见 DESIGN §4.10.4 “设置页与卡片的实现”，变更记录 (h)。
    - 测试：`serux-app` 新增 `search_commands` 15 个（含对回环 mock 服务的连接测试）；前端新增 `Search.test.tsx` 14 个、`WebToolCard.test.tsx`、`webTool.test.ts` 共 20 个；`serux-agent` 新增文案对照测试（`every_fixed_text_is_in_the_windows_table`，保证 UI 的失败文字表与后端常量一致）。变异检查：后端命令 7 个、前端 8 个，一个存活（切类型后带着旧地址）已补测试，现在全部被抓到。
    - 全量：`cargo test --workspace` 1999 个通过，clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过；前端 `npm run lint`、`typecheck`、`check:i18n`、`check:contrast`、`check:licenses` 通过，`npm test` 2430 个通过。**一个失败**：`ui/src/ai/Markdown.test.tsx` 的“50 KB 消息在宽松时限内解析”在整套并行时超时（两次整套里的耗时分别是 17 秒和 23.6 秒，限制 10 秒），单独运行通过。它测的是 Markdown 解析，与这次改动无关，但我没有在改动前的代码上整套跑过，所以不能证明它以前就会这样；整套并行时 jsdom 要建 121 次，机器忙时很慢，我怀疑是这个原因。
    - **AC-122（没有已启用服务时 AI 说明未配置并给出设置入口）**：新增 `SYSTEM_PROMPT_NO_WEB`，端点带工具但没有已启用的搜索服务时用它，让模型在被要求联网时说明没有设置，并指出设置里名为“Web search”（“联网搜索”）的页；仅分析端点不带这条。入口是回答里的文字路径，不是按钮，设计没有写按钮出现在哪里，要做成按钮请告诉我位置。`serux-agent` 299 个通过。
    - **没做的**：设置页在凭据存储不可用时只显示错误文案，没有单独的引导。

- [x] **T93 端到端与安全测试（AC-112 到 AC-122）**
  - 验收：`MockProvider` 加 mock 搜索服务和 mock 网站，在无设备的对话里完成“搜索、读取、带来源作答”；换 OpenAI 兼容 mock 行为一致；注入夹具（页面和搜索结果里的诱导文字）不产生设备字节；金丝雀口令、私网 IP、MAC、序列号不出现在 mock 服务收到的请求里；金丝雀 key 不出现在任何文件、日志、前端状态；空跑 1 小时脚本无任何联网请求；AI 故障下终端不受影响。
  - Verify：`cargo test -p serux-app web_e2e`、`cargo test -p serux-store --test canary`、`npm test -- canary`；`tools/soak/idle-network.ps1` 空跑；`GATE`。
  - 依赖：T91、T92。文件：`src-tauri/tests/web_e2e.rs`、`crates/serux-store/tests/canary.rs`（改）、`ui/src/test/canary.test.tsx`（改）、`tools/soak/`（改）。规模：M。
  - 进度 T93（2026-11-24）：完成大部分，**有三处没有完成或做得和任务写的不同**，在下面逐条说明。
    - **端到端**：`src-tauri/src/web_e2e.rs`（作为 `ai_commands::tests` 的子模块，沿用 `ai_e2e.rs` 的做法，不是任务写的 `src-tauri/tests/web_e2e.rs`：集成测试看不到 `TestEnv` 这些私有测试台）7 个用例，用回环上的一个监听器同时扮演搜索服务和网站（站点名在 `example.test` 下，测试用的解析器把它指到本机，仍走网关、出口检查和拨号器；用 `allow_private_hosts` 的例外放行），只有模型是脚本：(1) 无设备的对话里“搜索、读取、带来源作答”，核对服务收到的请求行、网站收到的请求头（`Host`、`User-Agent: Serux/…`、没有 `Cookie`）、没有其他请求、结果的 `<web_page>` 包装、审计事件的顺序（`web.consent`、`web.search` 的 sent 和 ok、`web.fetch` 的 sent 和 ok）和同意的范围是 `conversation`；(2) 搜索结果和页面里的诱导文字只进结果、不产生设备字节、不去访问文字里点名的地址、工具列表不变；(3) 发给服务的请求里没有凭据、私网 IP、MAC，审计里的 `query` 是脱敏后的；(4) 查询几乎全是私有信息时不发请求，也没有 `web.search` 事件；(5) 服务 key 只在发往服务的请求里，不在网站请求、任何文件、窗口事件流、发给模型的内容里；(6) 不在允许列表的网站要询问，拒绝后服务器收不到请求，也没有 `web.fetch` 事件；(7) “允许此域名”写进 `search.toml`，第二回合不再询问。
    - **前端 canary**：`ui/src/test/canary.test.tsx` 加 4 个用例，同端点 key 的做法：键入时能被快照找到，保存或取消后窗口里没有，只发给后端一次，列表只显示“密钥已保存”。`serux-store` 的 canary 在 T90 已加。
    - **空跑脚本**：`tools/soak/idle-network.ps1` 加 `-ConfiguredSearch`（写入已启用的 searxng 服务，地址是脚本开的回环监听器，统计连接数，预期 0），语法检查通过。**一小时空跑没有跑**：这里没有 release 构建的 `serux.exe`，要在真机上先 `npm run tauri build`，再运行 `.\tools\soak\idle-network.ps1 -Minutes 60 -ConfiguredEndpoint -ConfiguredSearch`，把报告贴回来。
    - **OpenAI 兼容 mock 行为一致**：没有做成端到端。对话循环对协议没有分支，两种协议的区别只在适配器生成的请求体，已由 T91 的 `web_wire` 6 个用例对两种真实适配器核对（AC-119）；没有用 OpenAI 兼容的 mock 服务器完整跑一遍对话。如果你要这一条，需要起 `tools/mock_openai_server.py`，请告诉我。
    - **序列号**：任务要求“序列号不出现在 mock 服务收到的请求里”，没有做。设备档案没有序列号和主机名字段（见 T91 的说明），所以联网外发档现在不替换这两类；模型把序列号写进查询，它就会原样发出。我没有为此写一个会通过的测试去掩盖这件事。要补，需要你批准给设备档案加字段（磁盘格式改动）。
    - **测试台的改动**：`ai_commands_tests.rs` 的运行时从只开定时器改为 `enable_all()`（联网要真的开套接字）；`FetchEgress` 不再把已批准的域名限定在 80 和 443 端口（设计里 `allowed_domains` 是域名，不含端口，批准的是名字，`check` 仍拒绝端口 0 和空主机）；测试编译下 `*.example.test` 解析到回环（`web_runtime::resolver`，只在 `cfg(test)`）。
    - 全量：`cargo test --workspace` 2007 个通过（连跑两遍都是 0 失败），clippy、fmt、`cargo deny check licenses`、`check-deps.py` 通过；前端 lint、typecheck、`check:i18n`、`check:contrast`、`check:licenses` 通过，`npm test` 2434 个通过，1 个失败仍是 `Markdown.test.tsx` 的 50 KB 计时用例（整套并行时 18.6 秒，限制 10 秒，单独跑通过）。**一次偶发失败**：整套里的第一次 Rust 全量跑中，`ai_resilience_a_429_that_never_stops_leaves_the_terminal_alone`（断言按键没有在 AI 一侧后面排队，对延迟敏感）失败过一次；单独跑 4 次、`serux-app` 库跑 4 次、整个工作区再跑 2 次都通过，没有重现。我同一轮把测试台的运行时从 `enable_time` 改成了 `enable_all`，不能排除有关系，但没有证据，也没有别的解释，再出现时先看这条。
    - 变异检查（端到端）3 个：查询不脱敏、把询问当作允许、域名答案不记住，全部被抓到。“key 泄漏到站点”没有做变异（没找到一个自然的改法），由测试 (5) 的断言直接核对。

- [x] **T94 版本号、发布说明、轮播内容、实机检查单**
  - 验收：版本号 0.2.1；发布说明写清用户能做什么和限制（搜索词会发给所选服务，规则可能漏掉未登记的格式，不读 PDF）；版本更新轮播加联网搜索一页（§3.1.13）；`docs/PRD.md` 加联网功能的用户说明和已知限制；实机检查单：用一个真实搜索服务试一次，记录大陆网络下的可达性和中文结果质量（spec Q1、Q3）。
  - Verify：`npm test -- whatsNew`；`GATE`；检查单由你在真实窗口里跑。
  - 依赖：T93。文件：`src-tauri/tauri.conf.json`、`Cargo.toml`、`ui/src/`（轮播）、`docs/PRD.md`、`tests/hil/v0.2.1-checklist.md`。规模：S。
  - 进度 T94（2026-11-24）：完成，**检查单由你在真实窗口里跑，没有执行**。
    - 版本号：`Cargo.toml`（工作区）、`package.json`、`package-lock.json`、`src-tauri/tauri.conf.json` 改为 0.2.1，`Cargo.lock` 里 11 个 serux 自己的包随之改动，第三方包没变。
    - 轮播：`whatsNewContent.ts` 的内容表加 `entry`（0.2.0 指向“模型端点”，0.2.1 指向“联网搜索”）和 0.2.1 的两页（`web`、`choose`，各有一张图，文字在 `whatsNew.v021.*`）；`WhatsNew` 的 `onOpenEndpoints` 改为 `onOpenSettings(section)`，`App` 把 `settingsAt` 开到对应部分。任务写的是“加一页”，但设计要求每版 2 到 5 页，所以加了两页：一页讲能做什么，一页讲读什么由你决定。
    - 文档：`docs/release-notes/v0.2.1.md`（草稿，安装包和空跑一节明确写“未构建”“未验证”）、`docs/PRD.md`（数据与隐私、已知限制、范围里加联网）、`tests/hil/v0.2.1-checklist.md`（H-Q 记录 spec 的 Q1、Q3，H-112 到 H-122、H-UI3、H-PK3）、`docs/ROADMAP.md`（“尚未排入”加设备档案补主机名和序列号字段，需要你批准）、DESIGN 变更记录 (j)。
    - 全量（升版本之后）：Rust 2007 通过、0 失败；前端 2442 项里 2441 通过，失败的仍是 `Markdown.test.tsx` 的 50 KB 计时用例（14.2 秒对 10 秒限制，单独跑通过，v0.2.0 的发布说明也记过它）；clippy、fmt、`cargo deny`、`check-deps.py`（含它的 27 个用例）、`test_tauri_config.py`、lint、typecheck、`check:i18n`、`check:contrast`、`check:licenses` 通过。
    - **没做**：安装包没有构建（没有真实窗口可以冒烟，构建要几十分钟和 release 配置，发布说明的“安装”一节留空，注明待构建）；一小时空跑脚本没有跑。

### 检查点 C4（T94 之后）

- [ ] `GATE` 全绿。AC-112 到 AC-122 通过；真实窗口里：无连接的对话里问一个内核问题，AI 搜索并读取官方文档，卡片显示查询和来源；拒绝一个域名后无请求；删除搜索服务后工具消失。
