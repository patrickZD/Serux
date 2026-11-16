---
id: ARC-ADR-032
title: ADR-0032 快捷键机制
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

# ADR-0032 快捷键机制

## 状态

`proposed`，2026-11-16。

## 上下文

- 作为开发工具，FAE 期待 Serux 像 VS Code / Cursor 一样可以键盘驱动：开合侧栏、切 tab、新建会话、停止 AI 动作、打开命令面板。
- 设置面板里原型已经列了 12 条默认键位，但后端还没有键位注册、冲突检测、作用域分派的机制。
- Tauri 2 原生只提供全局 accelerator，不够——Serux 需要作用域敏感：`Ctrl+W` 在终端 tab 聚焦时关终端 tab，在侧栏聚焦时关会话 tab。

## 决策

### 键位注册表

命令以字符串 ID 注册，不以键位绑定代码：

```rust
// in serux-app/src/keymap.rs
registry.register("ai.new_chat", |cx| cx.sidebar.new_chat());
registry.register("ai.toggle_sidebar", |cx| cx.ui.toggle_sidebar());
registry.register("terminal.new_tab", |cx| cx.terminal.new_tab());
```

键位绑定在配置文件里，默认值随版本：

```toml
# <CONFIG_DIR>/keymap.toml（由 UI 的 keymap.json 导出，格式等价）
[[binding]]
command = "ai.new_chat"
keys = "Ctrl+N"
when = "focus:app"

[[binding]]
command = "terminal.close_tab"
keys = "Ctrl+W"
when = "focus:terminal"
```

### 作用域

`when` 子句控制分派：`focus:terminal`、`focus:sidebar`、`focus:composer`、`focus:app`（兜底）。按从具体到兜底顺序匹配，第一条命中执行。

内置 context：

| context | 触发条件 |
|---|---|
| `focus:terminal` | 焦点在 xterm.js 实例 |
| `focus:sidebar` | 焦点在侧栏 chat-tabs、conv 或 composer |
| `focus:composer` | 焦点在侧栏输入框 |
| `focus:pwsh` | 焦点在 PowerShell 本机终端 |
| `focus:app` | 以上都不是（兜底） |

### 默认键位（v0.1）

| 命令 | 默认键位 | 作用域 |
|---|---|---|
| `ai.new_chat` | `Ctrl+N` | app |
| `ai.toggle_sidebar` | `Ctrl+]` | app |
| `device.toggle_sidebar` | `Ctrl+[` | app |
| `ai.history` | `Ctrl+Shift+H` | app |
| `ai.ask_on_selection` | `Ctrl+I` | terminal |
| `ai.send_to_chat` | `Ctrl+L` | terminal, composer |
| `terminal.next_tab` | `Ctrl+Tab` | app |
| `terminal.new_tab` | `Ctrl+T` | app |
| `terminal.close_tab` | `Ctrl+W` | terminal |
| `ai.close_tab` | `Ctrl+W` | sidebar |
| `ai.stop` | `Esc` | app |
| `palette.open` | `Ctrl+K` | app |
| `settings.open` | `Ctrl+,` | app |
| `checkpoint.rollback` | `Ctrl+Shift+Z` | sidebar |

### 冲突检测

设置面板"快捷键"章节在用户改键时实时检查：同 context 下键位唯一；跨 context 允许复用（如 `Ctrl+W`）。冲突时给红色提示，不允许保存。

### 导入与重置

- "导入 VS Code 键位"：读 `%APPDATA%\Code\User\keybindings.json`，按命令名做最佳匹配映射。匹配不上的跳过，给出报告。
- "恢复默认"：清空 `keymap.toml`，回落到内置默认。

### 不涵盖

- 不做全局快捷键（跨应用）。Tauri global shortcut 接口仅用于未来"快速打开 Serux"的场景，由单独 ADR 决定。
- 不做宏录制。不做链式 chord（`Ctrl+K Ctrl+S` 这类 VS Code chord）。v0.1 单段键位够用，复杂度先压住。

## 考虑过的选项

| 选项 | 优点 | 代价 | 结论 |
|---|---|---|---|
| 不做可配置键位，硬编码 | 实现最简 | FAE 习惯各异，强迫学新键位 | 未采用 |
| 只用 Tauri global accelerator | 系统级可用 | 没有作用域分派，和终端 `Ctrl+W` 等冲突 | 未采用 |
| 自建 KeyBindings + 作用域（本决策） | 可扩展，支持冲突检测 | 实现工作量大 | 采用 |
| 直接嵌 VS Code keybindings 引擎 | 功能全 | 依赖重，license 风险 | 未采用 |

## 后果

- 新增 `serux-app/src/keymap/`：`Registry`、`Context`、`Binding` 三件套。
- 前端通过 Tauri invoke 调 `command.exec(id)`，键位分派在前端完成；后端只在 Rust 原生命令（如 `ai.stop` 需要中断异步任务）里挂钩。
- `keymap.toml` 用户可直接编辑；UI 修改回写同一文件。文件损坏则忽略并显示警告，仍能用默认键位。
- 新增 AC-34：导入一份 VS Code keybindings 后，不冲突的键位全部生效，冲突的留在旧值。
- 新增 AC-35：`Ctrl+W` 在终端聚焦时关终端 tab，在侧栏聚焦时关会话 tab，两者不串。

## 可逆性

设置面板一键恢复默认，或删除 `keymap.toml`。

## 验证

- 单元：context 匹配按最具体优先；冲突检测对同 context 唯一性生效。
- 模拟：用 keyboard event 注入 `Ctrl+W` 并切换焦点，确认分派正确。
- 实机：Windows 11 和 Ubuntu 24.04 上验证 `Ctrl+[` / `Ctrl+]`（这两键在部分 IME 下会被拦截，需要测）。

## 关联

DESIGN.md §4.17（界面）、§4.18（设置面板）。
[[concurrent-sidebar-chats]]、[[risk-ui-and-command-palette]]、[[title-bar-and-window-chrome]]。
