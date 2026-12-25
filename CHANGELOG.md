# Changelog

本文件记录 Senara Mail 的用户可见变化与重要工程变更，格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [1.1.0] - 2026-12-25

登录体验版本：新增浏览器 OAuth 快速登录，同时保留授权码 / 应用专用密码 / 普通密码等多种登录方式。

### Added
- 浏览器 OAuth 2.0 快速登录（Gmail / Google Workspace、Outlook.com / Microsoft 365）：PKCE S256 + 本机回环回调 + 系统浏览器授权，无需手动生成授权码；授权完成后自动验证 IMAP 并开始同步
- 账号向导改为双模式：「快速登录」（Google / Microsoft 卡片）与「授权码 / 应用密码」（QQ / 163 / 126 / iCloud / 企业邮箱，可一键打开服务商设置页获取授权码）
- IMAP / SMTP 支持 SASL XOAUTH2；OAuth 访问令牌仅驻留内存并自动刷新，刷新令牌存入系统钥匙串（`oauth:<邮箱>` 命名空间，与密码条目隔离）
- 设置新增「OAuth 应用」页：可填入自己的 Google（Client ID + Client Secret）/ Microsoft（Client ID）桌面应用，留空回退内置默认应用（由编译期常量提供，可在构建前配置）
- 设置「已登录账号」对 OAuth 账号显示徽标与「重新授权」按钮；刷新令牌失效时提示重新授权
- schema v6：`accounts.auth_kind`（`password` / `oauth2`）与 `accounts.oauth_provider`，旧库自动迁移，现有账号继续按密码方式登录

### Changed
- `mail-core` 新增 `oauth` 模块（PKCE、授权 URL、回环监听、令牌交换与刷新、id_token 身份解析，内置极简 HTTPS 客户端，无新增重型依赖）
- 账号添加 / 移除时同步清理 OAuth 刷新令牌与内存缓存；改用密码登录时自动收回旧 OAuth 会话
- README、使用指南与隐私说明更新多登录方式说明；四处版本统一 `1.1.0`

### Security
- 回调强制校验一次性 `state`（恒定时间比较），等待超时 5 分钟后自动关闭监听；PKCE 防止授权码被截获；令牌与凭据不入日志、不写入 SQLite

## [1.0.1] - 2026-12-25

打磨版：可靠性、性能、无障碍与跨文件夹会话完善。

### Added
- 跨文件夹持久会话：入库时按 RFC 5322 引用链与主题归一化分配持久 `thread_id`（schema v5 索引），阅读窗会话切换条可显示收件箱与已发送中的同一会话消息
- Playwright E2E 冒烟与键盘可达性回归脚本 `scripts/e2e-smoke.py`（本地一键复跑，覆盖启动、快捷键、搜索语法、会话切换、写信发送与设置语义）

### Fixed
- 同步任务在服务器暂无可选文件夹时不再永久停止，改为退避重连，服务端新建文件夹后自动恢复
- 定时发送 / 发送撤回窗口的失败投递不再每秒无限重试：改为指数退避（10s → 30s → 2m → 10m），连续 5 次失败后发系统通知并移除队列，避免静默丢失与 SMTP 轰炸
- 导出 `.eml/.html/.md` 的文件名保留中文等非 ASCII 字符，并清理路径分隔符
- 快速切换账号 / 文件夹 / 搜索时的异步响应不再覆盖当前选择
- 全工作区 `cargo clippy --workspace --all-targets -D warnings` 通过（CI 检查范围调整到 tauri-check 三端矩阵）

### Performance
- schema v4 新增未读消息部分索引 `idx_messages_unread`，未读计数与角标刷新不再全表扫描
- 按需拉取正文串行化并在等待后复查缓存，连点浏览多封邮件不再瞬间建立多个 IMAP 连接

### Changed
- 列表行与文件夹按钮补充 `aria-label` / `aria-current` 无障碍语义
- 统一桌面端本地存储锁错误提示实现

## [1.0.0] - 2026-12-24

Senara Mail 第一个正式版本：一个安静、本地优先、完全免费的桌面邮件客户端。

**给用户的新东西**
- 纸感信纸风界面，中英双语，浅色耐看；托盘常驻、未读角标、合并通知，关闭窗口默认最小化到托盘。
- 支持 QQ / 163 / 126 授权码、Gmail / iCloud 应用专用密码与企业 IMAP/SMTP；Outlook.com 个人账号因微软停用基本身份验证暂不支持（添加时向导会明确提示）。
- IMAP 实时收信、增量同步、断线重连，全部邮件存本机，断网也能读、能搜；会话聚合、全文搜索（含 `from:` / `has:附件` / `since:` 等语法）、收件规则与黑白名单。
- 富文本写信、附件、回复 / 回复全部 / 转发、多签名与模板、定时发送、发送撤回窗口、联系人补全、本机草稿自动保存。
- 11 项增强功能各自可关且关掉不留残影；`Ctrl+K` 指令中心、自定义快捷键、保存的搜索 / 智能文件夹、导出 `.eml/.html/.md` 与打印 / PDF、Windows 便携模式。
- 安全阅读：远程图片默认拦截防追踪、HTML 消毒与无脚本沙箱、纯文本模式。
- 性能实测：10,000 封邮件首同步 2.70–5.80 秒，最长搜索 14.44 毫秒，冷开本地库 8.70 毫秒，桌面工作集约 32.8 MB。

**工程与发布**
- 零广告、零会员、零遥测、零 AI、无自有服务器、不内置 OAuth client id（决策 #24）。
- 零密钥、零 Secrets 全自动发布；不设后台更新器，新版本从 GitHub Releases 手动下载（决策 #25）。
- 三端 CI 与 Release 全绿，共 8 个安装包资产；详见 [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md) 与 [`docs/ROADMAP.md`](docs/ROADMAP.md)。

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
[Unreleased]: https://github.com/Snowmelt-Luna/senara-mail/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/Snowmelt-Luna/senara-mail/releases/tag/v1.1.0
[0.1.0]: https://github.com/Snowmelt-Luna/senara-mail/releases/tag/v0.1.0
[1.0.1]: https://github.com/Snowmelt-Luna/senara-mail/releases/tag/v1.0.1
