# Serux

> 装在 FAE 电脑上的串口 / SSH 终端，内置 AI Agent。Agent 运行在 FAE 电脑上，经串口或 SSH 间接操作目标设备，目标设备上不部署任何东西。

v0.3.1 支持 Windows x64。

## 安装

从 GitHub Releases 下载 Windows x64 安装包，用随附的 SHA-256 校验完整性：

```powershell
Get-FileHash .\Serux_0.3.1_x64-setup.exe -Algorithm SHA256
```

- `Serux_0.3.1_x64-setup.exe`（NSIS 安装程序）
- 安装包未获 Authenticode 代码签名，Windows SmartScreen 提示「未知发布者」时选「仍要运行」。

从源码构建（需 Node.js 20+、Rust stable）：

```bash
npm install
npm run tauri dev      # 开发模式
npm run tauri build    # 产出安装包到 src-tauri/target/release/bundle/
```

## 使用

1. 在设置里填模型端点（Anthropic 或 OpenAI 兼容）和 API key。
2. 在「设备」窗口添加设备，填名称、型号、硬件版本等；用串口或 SSH 连上后打开终端标签。
3. 打开 AI 面板，选权限模式。默认是 `ask`（单次确认）：只读命令直接执行，会改变设备的命令先出审批卡片等你批准，AI 判定为禁止的命令不发送。`observe` 下 AI 的命令一律不发送，只能由你点建议命令旁的「执行」。
4. 在输入框描述问题。AI 通过串口或 SSH 在设备上执行诊断命令、读输出和退出码，再接着分析；缺信息时用问题卡片问你，回答脱敏后才发给模型。

同一终端标签下可以开多个对话；一轮运行中，输入框上方显示「当前任务」，展开是任务时间线；SSH 标签下方有只读的镜像条，实时显示 AI 用 exec 通道执行的命令和输出。写入 `SERUX_HOME` 的会话记录、审计记录可以导出。

## 范围与边界（v0.3.1）

- 平台仅 Windows x64，安装包未做代码签名。启动时检查更新（可在设置里关闭）：有新版本时标题栏显示标签，点“更新”后在后台下载，下载完成后默认在退出应用时更新，也可以立即重启。
- 目标设备上不部署任何组件，也不向目标上传或安装文件。AI 发往设备的字节只经本地权限判定和人工确认：判定为 R3 的命令永不发送，R2 每次单独确认，规则不能把内置分类调低。
- 权限判定不使用模型输出。设备输出和模型输出都按不可信数据处理，设备输出里的诱导文字不改变命令的风险等级。
- 凭据不进模型请求、日志、审计、对话记录和窗口状态。发往模型的文字先脱敏，脱敏出错就不发送；图片不能脱敏，只在逐张确认后发给用户配置的端点。
- 只连用户配置的模型端点、SSH 目标、搜索服务和用户批准的网页读取域名，没有遥测。模型 API key 自备；供应商托管的执行、搜索、网页读取能力不启用，联网只经客户端工具 `web_search`、`web_fetch`。
- 已知限制见 `docs/release-notes/v0.3.1.md`：AI 运行 `sudo` 命令时不代填密码，命令会等到超时；上下文上限的提示可能不准等。
- 暂不支持：macOS 和 Linux 安装包、写入记忆、审批卡片的影响预览，排期见 `docs/ROADMAP.md`。

## 贡献

见 `CLAUDE.md`（命令速查、架构红线、测试约定）。产品定位见 `docs/PRD.md`，工程设计见 `docs/DESIGN.md`，版本路线见 `docs/ROADMAP.md`，关键设计决策见 `docs/decisions/`，各版本变更见 `docs/release-notes/`。

## 许可

本仓库暂未附开源许可证，保留所有权利。
