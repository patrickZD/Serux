---
id: ARC-ADR-012
title: ADR-0012 审计记录采用本地追加写 JSONL 与哈希链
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

# ADR-0012 审计记录采用本地追加写 JSONL 与哈希链

## 状态

`proposed`，2026-11-09。

## 上下文与驱动因素

- 每个 AI 动作要能追溯到审批记录、实际发送内容和设备结果。
- 排查记录要能导出给研发或客户，格式最好人能直接读。
- 数据只存本地（F-AUD-04）。

## 决策

- 每个会话一个目录。审计事件写入 `events.jsonl`，每行一个 JSON，只追加。
- 每行带 `prev_hash`（前一行的 SHA-256），用于发现意外损坏或简单篡改。
- 原始收发字节写入 `conn-<id>.jsonl`，每行一帧，带 `enc` 字段区分 `utf8` 和 `b64`，保证字节无损（RL-16）。模型往来写入 `chat.jsonl`。
- 会话根目录为 `~/.serux/`（Windows `%USERPROFILE%\.serux\`），可用 `SERUX_HOME` 覆盖。`<CONFIG_DIR>` 和 `<DATA_DIR>` 都指向它。
- 打开会话时在内存中建立检索索引，不另建数据库。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| JSONL + 哈希链 | 可读。易导出。追加写简单 | 大会话加载时建索引耗时 | 提议采用 |
| SQLite | 查询方便 | 二进制格式，交接不便。引入 C 代码依赖 | 未采用 |
| 纯文本日志 | 最简单 | 无结构，难以自动检查完整性 | 未采用 |

## 后果

- 哈希链没有签名密钥，只能发现损坏和简单篡改，不能证明记录未被有意重写。文档和界面不宣称"防篡改"。
- 审计写入失败时拒绝所有 AI 动作（RL-10）。

## 可逆性

格式带版本号。以后改为 SQLite 时可从 JSONL 导入。

## 验证

AC-03 审计完整率。故障注入：磁盘满、写入失败、进程中途退出。检查状态：待验证。

## 关联

DESIGN.md §2.9、§4.13、RL-10、RL-16。
