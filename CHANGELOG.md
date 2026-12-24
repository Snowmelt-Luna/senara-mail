# Changelog

本文件记录 Senara Mail 的用户可见变化与重要工程变更，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [1.0.0] - 2026-12-24

M1（P0 核心闭环）→ M2（P1 效率增强）→ M3（稳定化）全部完成并本地验收通过。主要能力见上方 [Unreleased] 累积条目；性能实测见 `docs/PERFORMANCE.md`。

- 账号：新增 Gmail / iCloud 应用专用密码预设（决策 #24：V1 不注册、不内置 OAuth client id；Outlook.com 个人账号明确提示不支持）
- 功能开关：11 项增强独立开关，关闭后不留残影
- 收件规则与黑白名单（入库时应用，可整体关闭）
- 写信增强：多签名、模板、定时发送、发送撤回窗口、联系人自动补全
- 检索效率：保存的搜索 / 智能文件夹、`Ctrl+K` 指令中心、可自定义单键快捷键
- 导出 `.eml/.html/.md` 与打印 / PDF；列表密度、阅读栏宽；CSP 收紧
- 决策 #25：移除自动更新器与全部签名密钥依赖（Tauri 2 Updater 强制验签，改由 GitHub Releases 手动下载新版本），发布流程零 Secrets

## [Unreleased]

### Added
- `mail-core::imap`：IMAP 内核（修改版 UTF-7、QQ/163/126/自定义预设、隐式 TLS 与 STARTTLS、`LIST` / `SELECT` / `UID SEARCH` / `UID FETCH` / `UID STORE` / `APPEND` / `IDLE` / `LOGOUT`）
- `mail-core::mime`：`parse_header` 与 `parse_message`（RFC 2047/GBK 头解码、正文提取、附件信息）
- `mail-core::sync`：`SyncSink`、`sync_folder` / `sync_folders`（UIDVALIDITY 重置、分批头拉取、游标推进）、`wait_for_change`（IDLE）、`format_uid_set`
- `mail-core::smtp`：`build_message` / `build_draft` / `send`（lettre 0.11，隐式 TLS / STARTTLS，HTML alternative、附件、线程头）；桌面命令 `send_message`（发送并尽量存入已发送）与 `save_draft`（写入草稿箱）
- `mail-store` v1：schema v1 与 `user_version` 迁移、FTS5 trigram 搜索（短词 LIKE 回退、防注入）、附件内容寻址（`blobs/<sha256>/`）、`SyncSink` 适配与 `save_parsed_body`
- 桌面外壳：`--data-dir` 便携数据目录、keyring 凭据存取、账号/文件夹/消息/搜索/标志/正文按需拉取命令、每账号同步监督器与 `senara://sync-state` / `senara://mail-updated` 事件
- 前端核心界面：三栏布局（账号/文件夹侧栏、搜索工具栏、虚拟化消息列表、阅读窗）、sandbox iframe 阅读（远程图片默认拦截并可显示、`cid:` 内联图、纯文本模式、链接走系统浏览器）、全文搜索、账号向导（服务商预设/自动识别）、快捷键（`j/k` `/` `s` `Esc`）、语言切换与账号管理设置；非 Tauri 环境自动使用演示数据
- 写信与发送界面（按需加载）：TipTap 富文本与 Markdown 快捷输入、回复/回复全部/转发预填（引用转义、线程头、原附件沿用）、附件选择与 25 MB 校验、本机自动保存与中断草稿恢复提示、存草稿到草稿箱、`Ctrl/Cmd+Enter` 发送、关闭确认；侧栏「写邮件」与 `c/r/a/f` 快捷键
- 会话聚合：消息列表按 `References` / `In-Reply-To` / 主题归一化聚合为会话行（参与者、封数徽标、未读/星标/附件聚合），阅读窗顶部会话切换条
- 搜索语法：`from:` `to:` `subject:` `has:attachments` `is:unread|read|starred|answered` `since:YYYY-MM-DD` `before:YYYY-MM-DD`（引号值支持空格；非法值回落为自由词）
- 未读与通知：侧栏文件夹未读计数、窗口标题 `Senara Mail (N)`、托盘/任务栏未读角标（Windows 覆盖图标运行时绘制、macOS/Linux 应用角标）、每轮同步合并为一条系统通知（主窗口聚焦时静默、中英跟随界面语言）
- 单实例：重复启动聚焦已有主窗口
- 性能验收记录 `docs/PERFORMANCE.md`：10,000 封首同步 2.70–5.80 s、最长搜索 14.44 ms、离线读搜 2.15 ms、桌面冷启动工作集 32.8 MB
- 账号预设新增 Gmail（应用专用密码）与 iCloud（应用专用密码，SMTP 587 STARTTLS）；预设接口返回各端点 TLS 方式，向导按预设写入 TLS；Outlook.com / Hotmail / Live 个人账号按域名识别并明确提示不受支持（微软已停用基本身份验证）
- 后端补充命令：`provider_presets`、`guess_provider`、`list_attachments`、`get_attachment_data`；IPC 模型统一 camelCase
- 工程文档：`docs/ROADMAP.md`（分阶段迭代计划）、`docs/ARCHITECTURE.md`（分层与数据流）
- 版本单源校验 `scripts/check-versions.py` 与 CI `meta`、`audit` 任务；PR 模板

### Changed
- `ImapConfig` 以 `TlsMode`（`Implicit` / `StartTls` / `None`）取代 `use_tls` 布尔值；新增 `extra_roots` 信任私有 CA

## [0.1.0] - 2026-12-23

### Added
- M0 工程骨架：GPLv3 许可、README、CONTRIBUTING（DCO）、CI（dco / frontend / rust / 三端 tauri-check）与 Release 矩阵（Windows NSIS + 便携 zip、macOS arm64/x64 dmg、Linux AppImage/deb）
- Tauri 2 桌面壳：1280×820 窗口、托盘图标与菜单、关闭窗口默认最小化到托盘（可设置）、`Ctrl+Q` 退出、`settings.json` 持久化
- 前端骨架：React 19 + TypeScript + Vite + Tailwind CSS 4 + Zustand；浅色纸感设计令牌；中英文界面跟随系统；纸感空状态首页与设置弹窗
- 字体方案 A：Instrument Serif / Newsreader / Inter + 思源宋体 / 思源黑体（OFL 子集化 woff2，约 2.7 MB）
- 应用图标：细线信封 + 衬线 S（多尺寸 ico / icns / png）
- `mail-store` 初始模块：WAL 打开与 FTS5 可用性校验

[1.0.0]: https://github.com/Snowmelt-Luna/senara-mail/releases/tag/v1.0.0
[Unreleased]: https://github.com/Snowmelt-Luna/senara-mail/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Snowmelt-Luna/senara-mail/releases/tag/v0.1.0
