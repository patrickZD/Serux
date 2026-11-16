---
id: ARC-ADR-007
title: ADR-0007 串口 Linux shell 用起止哨兵界定命令输出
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

# ADR-0007 串口 Linux shell 用起止哨兵界定命令输出

## 状态

`proposed`，2026-11-09。

## 上下文与驱动因素

- 串口只有一条字节流：没有退出码，stdout 和 stderr 混在一起，有命令回显，内核消息可能交错输出。
- AI 需要知道命令何时结束、是否成功（RL-09）。
- 不能在目标上安装辅助程序（RL-11）。

## 决策

POSIX shell 下，AI 命令按以下模板发送：

```text
 printf '\n__SRX_B_%s__\n' <nonce>; <cmd>; printf '\n__SRX_E_%s_%d__\n' <nonce> $?
```

- 起止哨兵之间的输出属于该命令。回显的命令行里是 `%s` 占位，不会和展开后的哨兵混淆，与回显折行无关。
- 退出码取自结束哨兵。
- 每个动作的 nonce 随机生成。
- 命令必须通过单行校验：不含换行、注释、行尾 `&`、heredoc（DESIGN.md §4.7.2）。
- 识别不到哨兵时退回提示符加静默判定，结果标记为退出码不可得。

## 考虑过的选项

| 选项 | 优点 | 代价与风险 | 结论 |
|---|---|---|---|
| 起止哨兵 | 输出边界和退出码可靠 | 命令在目标上以修改后的形式出现 | 提议采用 |
| 只用结束哨兵 | 改动更少 | 输出起点依赖回显解析，长命令折行时容易出错 | 未采用 |
| 只靠提示符返回 | 不改命令 | 无退出码。输出中出现类似提示符的文本会误判 | 作为兜底 |
| `stty -echo` 关闭回显 | 输出干净 | 修改客户终端状态，异常退出后难以恢复 | 未采用 |
| 上传辅助脚本 | 能力最强 | 违反 RL-11 | 未采用 |

## 后果

- 目标 shell 需支持 `printf` 和 `$?`（A-08）。
- 管道命令的退出码是最后一段的。
- 模板以空格开头，在 `HISTCONTROL` 含 `ignorespace` 的 bash 中不进历史，其他环境下会进历史（P-14）。审计同时记录原始命令和实际发送内容。
- 内核消息交错无法完全分离，只做标注。

## 可逆性

模板写在配置文件里，可按控制台调整，不影响其他模块。

## 验证

fake console 回放：非 0 退出码、长命令折行、内核消息交错、执行中断线、目标重启（AC-05、AC-10）。检查状态：待验证。

## 关联

DESIGN.md §4.7.2、RL-09、RL-11。ADR-0006。
