# Senara Mail 迭代路线图（ROADMAP）

> **开发者文档**：普通用户请先看 [README](../README.md)、[使用指南](USER_GUIDE.md) 与 [隐私说明](PRIVACY.md)。
> 配合 [`OUTLINE.md`](OUTLINE.md)（产品与架构的定稿大纲）使用：OUTLINE 回答“做成什么样”，本文回答“按什么顺序做、每片怎么验收”。
> 状态标记：`[x]` 已完成并合并；`[~]` 已提交 PR 待合并；`[ ]` 待开始。

## 总览

| 阶段 | 版本 | 目标 | 状态 |
|---|---|---|---|
| Phase 0 | — | B1 收尾 + 工程基线（质量门禁、文档、版本单源） | `[x]` 已完成 |
| Phase 1 · M1 | `v0.2.0` | P0 核心闭环：收 / 读 / 搜 / 发 / 多账号 / 安全阅读 | `[x]` 本地完成并实测（见 `docs/PERFORMANCE.md`）；B6 OAuth2 按决策 #24 移出 M1 |
| Phase 2 · M2 | `v0.3.0` → `v1.0.0` | P1 效率增强：规则、模板、快捷键、导出、每项可关 | `[x]` 本地完成并全量验证 |
| Phase 3 · M3 | `v1.0.0` | 稳定化：性能与内存实测、安全巡检、发布核对 | `[x]` 本地完成（CSP/XSS 语料/性能基线）；决策 #25 移除 Updater，零密钥发布 |
| 打磨版 | `v1.0.1` | 可靠性、性能、无障碍与跨文件夹持久会话 | `[x]` P0/P1/P2 全部完成并全量验证，CI 全绿 |
| 登录体验版 | `v1.1.0` | 浏览器 OAuth 快速登录（Gmail / Outlook）+ 多种登录方式并存 + 授权码体验优化 | `[x]` 本地完成并全量验证 |
| 后续 | `v1.5.0` | 日历、联系人管理页、本地库可选加密 | `[ ]` |

---

## Phase 0 — B1 收尾与工程基线

| 切片 | 内容 | 验收 | 状态 |
|---|---|---|---|
| P0-1 IMAP 内核收尾 | 修正过时注释；`ImapError::ConnectionClosed` + `is_reconnectable()`；`TlsMode`（隐式 TLS / STARTTLS / 无）与 `ImapConfig::starttls`；`extra_roots` 支持私有 CA；假服务器 TLS 升级测试 | `cargo test -p mail-core` 25 项全绿（15 单元 + 10 集成） | `[x]` 已合并 `2de1eb0` |
| P0-2 工程基线 | `docs/ROADMAP.md`、`docs/ARCHITECTURE.md`、`CHANGELOG.md`、PR 模板；`scripts/check-versions.py` 版本单源校验；CI 新增 `meta`（版本校验）与 `audit`（RustSec 依赖审计）job | 新增 job 通过；本地 `python3 scripts/check-versions.py` 通过 | `[x]` 已合并 `922e7cc` |

> P0-1 已并入 PR #2（`feat/b1-imap-kernel`）；P0-2 为独立 PR。

---

## Phase 1 — M1 · P0 核心闭环 → `v0.2.0`

按依赖顺序推进，每片独立分支 + PR，可单独回滚。

### B2 `mail-store` v1（存储底座） `[x]`
- schema v1：`accounts` / `folders` / `messages` / `message_bodies` / `attachments` / `threads` / `labels` / `rules` / `saved_searches` / `settings`
- 迁移器：`PRAGMA user_version` 驱动，重入幂等、单事务
- pragmas：`journal_mode=WAL`、`foreign_keys=ON`、`busy_timeout=5000`、`synchronous=NORMAL`、`recursive_triggers=ON`
- FTS5：`messages_fts`（trigram 分词，走 `rowid = messages.id`），<3 字查询回退 `LIKE`；主题/发件人/收件人/正文同步
- 附件内容寻址：`blobs/<sha256 前两位>/<sha256>`，sha2 + 临时文件原子改名，重复内容自动去重，`prune_orphan_blobs`
- 批量写入：`insert_messages` 单事务；删除/清空文件夹同步清理 FTS
- 仓储 API：账号、文件夹与同步游标、消息列表/详情/标志/删除、正文、搜索、设置、附件
- 验收：临时文件库迁移测试（幂等/升级/FTS 同步）；中文 1/2/3+ 字检索；批量 1 万条写入耗时记录

### B3 同步引擎 + Tauri 外壳 `[~]`（B3a 内核算子 + B3b Tauri 外壳均已本地完成并测试）
- `mail-core::sync`：IDLE 循环（29 分钟续期）+ 周期兜底 + 唤醒补拉；`UIDVALIDITY` 变更重置；增量 UID 批量拉取；flag 对账；QQ/163「数量变了、编号未到」按序号补拉；可重连错误自动重拨
- `src-tauri`：数据目录初始化与 `--data-dir` 启动参数；`keyring` 凭据存取；账号 CRUD 命令；tokio 同步监督器；事件（`senara://sync-state`、`senara://new-mail`）；通知合并；托盘未读角标；单实例插件；`tracing` 日志（凭据脱敏）
- 验收：假 IMAP 服务器全链路集成测试（首同步 / 增量 / 断线重连 / UIDVALIDITY 重置）；真实 QQ/163 授权码联调（需用户提供测试账号）

### B4 核心界面 `[x]`（B4a 三栏/虚拟列表/安全阅读/账号向导/快捷键；B4b 会话聚合、搜索语法、未读计数与角标、通知合并、单实例）
- 三栏布局（侧栏 / 列表 / 阅读）、虚拟列表、会话聚合
- 阅读窗：sandbox iframe + `ammonia` 消毒 + 远程图片默认不加载并可“显示图片” + `cid:` 内联图 + 纯文本模式 + 链接走系统浏览器
- 搜索框与语法：`from: / to: / subject: / has:attachments / is:unread / since:`
- 账号向导：QQ / 163 / 126 授权码引导（剪贴板识别）、自定义 IMAP 与测试连接
- 同步状态与错误提示；快捷键 `j/k/Enter/Esc/c/r/a/f/e/s//`；运行时语言切换
- 浏览器 mock 模式（无 Tauri 时用样例数据跑 UI）+ Vitest + Playwright 冒烟
- 验收：XSS 向量测试集；10k 封列表滚动流畅；核心组件测试通过

### B5 写信与发送 `[x]`（B5a：lettre SMTP 内核 + `send_message`/`save_draft` 命令；B5b：TipTap 写信界面、回复/回复全部/转发预填、附件选择、本地自动保存、存草稿到服务器）
- `lettre` SMTP：465 隐式 TLS / 587 STARTTLS；投递失败分类提示
- TipTap 富文本 + Markdown 快捷输入；附件拖入；草稿自动保存并 `APPEND` 到草稿箱；回复/转发引用与保留原附件；多签名（最小实现）
- 验收：假 SMTP 服务器集成测试；草稿同步失败回退不丢字；“收 → 读 → 搜 → 回 → 发”端到端走通

### B6 OAuth2 `[推迟]`（决策 #24：V1 不注册 client id）
- V1 改走授权码 / 应用专用密码经典路线：QQ/163/126 授权码 + Gmail/iCloud 应用专用密码；Outlook.com 个人账号明确不支持并提示
- OAuth2 推迟到 V1 之后，以 BYO（用户自带 client id）方式实现：Gmail PKCE / Outlook 回环回调或设备码；token 进 keyring 并自动刷新

> v1.1.0 已落地 B6：Gmail（Google）与 Outlook / Microsoft 365 走 OAuth 2.0 PKCE + `127.0.0.1` 回环回调；client id 支持内置默认与设置覆盖（BYO）；刷新令牌进系统钥匙串、`AUTHENTICATE XOAUTH2` 接入 IMAP/SMTP；QQ / 163 / 126 / iCloud 仍保留授权码 / 应用专用密码并优化引导。`[x]`

### M1 验收（对齐 OUTLINE §9）
- 1 万封首同步耗时可接受并有实测记录；搜索响应 < 200 ms；断网可读可搜
- 冷启动与常驻内存实测记录；`mail-core` / `mail-store` 单测与假 IMAP/SMTP 集成全绿
- 三端 CI 绿后打 `v0.2.0`（本地性能验收已通过，见 `docs/PERFORMANCE.md`）

---

## Phase 2 — M2 · P1 效率增强 → `v0.3.0`

先建 **功能开关系统**（设置项持久化、每项增强可一键关闭且关掉不留残影），再按批交付：

| 批次 | 内容 |
|---|---|
| 规则 | 收件规则（发件人 / 域名 / 主题关键词 → 移动 / 归档 / 已读 / 删除）、黑白名单（入库时应用） |
| 写信增强 | 多签名、邮件模板、定时发送、发送撤回窗口、联系人自动补全（本地收发记录） |
| 检索效率 | 保存的搜索 / 智能文件夹；`Ctrl+K` 指令中心；可自定义单键快捷键（键位注册表） |
| 导出与外设 | 导出 `.eml` / `.html` / `.md` / `PDF`、打印；主题与密度调节、阅读栏宽；完整英文翻译 |
| 便携 | Windows 便携 zip `--data-dir` 实测数据随目录走 |

验收：逐项开关测试通过；关闭后无功能残留；Win zip 便携版验证通过；`v0.3.0`。

---

## Phase 3 — M3 · 稳定化 → `v1.0.0`

| 切片 | 内容 | 验收 |
|---|---|---|
| 自动更新 | `[x]` 决策 #25 移除：Tauri 2 Updater 强制验签需密钥与 Secrets，改为 GitHub Releases 手动下载 | 零密钥、零 Secrets |
| 性能与内存 | 启动耗时、列表滚动、搜索 P95、常驻内存实测与调优 | 记录基线并达标 |
| 安全巡检 | `ammonia` XSS 语料回归、远程内容策略、CSP 收紧（`tauri.conf.json`）、依赖审计清零 | 审计无高危；CSP 生效 |
| 体验与无障碍 | `[x]` `scripts/e2e-smoke.py` Playwright 冒烟（启动、快捷键、搜索语法、会话切换、写信发送、设置语义）+ aria/focus 语义、i18n 完整度检查 | 本地 E2E 全绿、无 console/page error |
| 文档发布 | `CHANGELOG 1.0`、README 刷新、签名配置说明 | `v1.0.0` 三端资产核对 |

---

## 后续（v1.5.0 起）

- 日历、联系人独立管理页、本地数据库可选加密（SQLCipher / 应用层加密评估）

---

## 每个 PR 的完成定义（Definition of Done）

1. **分层不破**：`mail-core` / `mail-store` 零 Tauri 依赖；`src-tauri` 只做 IPC / 生命周期 / 凭据胶水。
2. **本地门禁全绿**：`cargo fmt --all -- --check`、`cargo clippy -p mail-core -p mail-store --all-targets -- -D warnings`、`cargo test -p mail-core -p mail-store`、`pnpm typecheck && pnpm test && pnpm build`。
3. **测试随码走**：纯函数单测 + 进程内假 IMAP/SMTP 集成 + 存储迁移测试 + 前端组件/E2E 冒烟；无测试不合并。
4. **凭据不入库不入日志**：新增配置类型带脱敏 `Debug` 测试。
5. **红线自检**：无广告 / 会员 / 遥测 / AI / 自有服务器；唯一网络出口是用户配置的邮箱服务器与 GitHub Releases。
6. **小步可回滚**：一片一分支一 PR；Conventional Commits + `Signed-off-by`。
7. **文档同步**：`OUTLINE.md` 第 12 章、`CHANGELOG.md` Unreleased、本文状态标记。
