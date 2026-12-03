---
id: ARC-ADR-066
title: ADR-0066 实测反馈追加项：内联 R0、切模式放行卡片、排队、任务清单、/aside、上下文自动读取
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

# ADR-0066 实测反馈追加项

## 状态

`accepted`，2026-12-03（同日提出，同日评审通过，含缓存文件格式）。依据维护者 2026-12-03 实测后的要求，范围见 `tasks/v0.3.1/spec.md` §3.1.9。涉及内置分类、审计事件和上下文读取的几项，维护者同日已批准（见文末）；整份 ADR 经维护者评审通过。 修订 ADR-0034 里“内联对话没有终端、SSH 连接和登录”的说法（只改执行这一项，其余不动）。不放宽任何 RL。

## 上下文

- 一条只读排查命令被判成 R2，要求填 `rollback`，没有发出：`nmcli` 整个程序是 R2，`wpa_cli`、`nl`、`command` 不在表里按 `U` 处理。
- 已经弹出、等待确认的卡片不随模式切换重新判定；新动作每次判定都读当前模式，所以只有已开的卡片受影响。
- 内联对话只能读已有的终端内容，没有执行器，实测局限很大。
- 回合运行中输入框只收 `/` 命令，普通消息发不出去；也没有办法在不污染上下文的前提下问一个只读问题。
- 实测输入 14650 token 就提示接近上限，端点上限是 1000000。上限靠手填或写死，维护者希望自动读取。

## 决策

| 编号 | 决定 |
|---|---|
| F1 | **内置分类补 R0。** 只补只读写法，写法之外仍是原等级，清单见 DESIGN §4.9.17 (a)。`nmcli` 不再整个程序判 R2，改为只读子命令 R0、其余仍 R2；`wpa_cli` 补 `status`、`list_networks`、`scan_results`、`signal_poll`。每个新增条目至少一个正例一个反例 |
| F2 | **切模式时重新判定同设备下等待的卡片。** `auto`：判定为 `Allow` 的（R0、R1、`U`）放行；R2 不动。同时 `auto` 的默认矩阵改为 `U` 自动执行（维护者 2026-12-03：`auto` 下除 R2、R3 外都能执行，对照 Claude Code），`ask` 不变。`observe`：等待的卡片按拒绝处理。放行走原来的 `answer` 路径，先写 `action.approved` 再发字节。不新增审计事件，`action.approved` 的 `by` 写 `mode_switch` |
| F3 | **内联对话有 `run_command`，只认 R0。** `observe` 拒绝；`ask`、`auto` 下 R0 直接执行；R1 及以上、`U` 以 `inline_r0_only` 在计划阶段拒绝，不出卡片。不给 `send_keys`、`login`。连接是选区所在的那一条，同侧栏的 `own_connection`。写入权被占时拒绝。审计的 `conversation_id` 是内联对话的 |
| F4 | **运行中发的消息排队，在下一个工具结果边界交给模型。** 队列只在后端内存里，不落盘；消息交给模型时才写 `chat.jsonl`，和普通消息一致。撤回只在交付前可用。停止清空队列。回合结束时队列里还有的，作为下一回合的第一条消息发出 |
| F5 | **任务清单用工具 `update_todos` 维护，整表替换。** 不新增磁盘字段：清单从 `chat.jsonl` 里最近一次 `update_todos` 调用的入参重建。写审计 `todo.updated`（需批准，新事件类型），载荷只有计数，不含文字 |
| F6 | **`/aside` 是一次性模型调用，只读和联网，带主对话的往返。** 命令名取代原稿的 `/btw`。请求由主对话已经完成的往返加这条问题组成，图片换成占位文字，工具集同内联对话的 `ReadAndWeb`，没有任何执行类工具。不写 `State.history`、不进 `ActionLedger`、不写主对话的 `chat.jsonl` 和 `meta.json`，答案只在临时区域，没有送进主对话或设备的入口；大小限制同主对话。审计事件只追加进 `events.jsonl` 并带 `origin = "aside"`。权限范围写在 DESIGN §4.9.17 (f)。审计 `side_question.asked`，载荷是对话、端点、模型和问题字数，不含文字 |
| F7 | **上下文上限：填了数用填的，留空先取缓存、每次会话前自动读取，读不到用默认值。** 取 `max_input_tokens`、`context_length`、`context_window`、`max_model_len` 里第一个合理的数。读到的值缓存在 `<SERUX_HOME>/cache/model-capabilities.json`，键是端点 id 加模型 id，不改 `endpoints.toml`（参考 Claude Code 的 `~/.claude/cache/model-capabilities.json`）。新磁盘文件，需批准。对 ADR-0061 M3 的补充。前提：先修 T181 |

## 与 RL 的关系

- RL-01、RL-02、RL-10：内联执行和模式切换放行都经 `serux-policy` 判定和 `Approved<_>`，先写审计再发字节，R2 每次单独确认不变。
- RL-04：任务清单、排队消息、`/aside` 的内容都不参与任何判定。
- RL-06：`/aside` 出错不影响主回合和手动终端。
- RL-08：排队消息、`/aside` 的问题和带上的主对话往返都经同一个脱敏路径；RL-28：适配器只做协议转换，旁路没有执行类工具，联网只走客户端工具 `web_search`、`web_fetch`。
- RL-13、RL-24：上下文读取只发往用户配置的端点，走 `serux-network::check`。

## 维护者已决定（2026-12-03）

1. 上下文上限手填优先，没有填就自动读取；前提是先把“14650 token 就提示接近上限”的问题解决（T181 排在 T182 之前）。
2. 自动读取每次会话前读一次，读到的值缓存到单独的文件里（Claude Code 也是这样做的），不改 `endpoints.toml`。
3. `wpa_cli` 补 `list_networks`、`scan_results`、`signal_poll`。
4. 旁路命令要带主对话的往返，但回答不能进入主对话，避免污染上下文；执行权限范围要界定清楚。命令名由我另取，定为 `/aside`，范围写在 DESIGN §4.9.17 (f)。
5. 新审计事件 `todo.updated`、`side_question.asked` 同意。
