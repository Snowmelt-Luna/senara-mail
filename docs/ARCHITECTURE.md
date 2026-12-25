# Senara Mail 架构说明（ARCHITECTURE）

> **开发者文档**：普通用户请先看 [README](../README.md)、[使用指南](USER_GUIDE.md) 与 [隐私说明](PRIVACY.md)。
> 产品决策与功能范围见 [`OUTLINE.md`](OUTLINE.md)；迭代顺序见 [`ROADMAP.md`](ROADMAP.md)。本文描述代码分层、模块边界与数据流，是贡献者改代码前应读的说明。

## 1. 分层与依赖方向

依赖只能向下，禁止反向引用或循环依赖：

```
apps/desktop/src        React 19 + TS 前端（只通过 Tauri IPC 与后端通信）
        │  invoke / listen
apps/desktop/src-tauri  Tauri 2 外壳：IPC 命令、窗口/托盘/通知、钥匙串、同步监督器
        │
        ├── crates/mail-store   SQLite + FTS5 本地存储（不依赖 Tauri；依赖 mail-core 的 SyncSink 与 ParsedMessage）
        └── crates/mail-core    纯 Rust 邮件内核：IMAP/SMTP、MIME、同步、HTML 消毒（不依赖 Tauri）
```

> `mail-store → mail-core` 是唯一的 crate 间依赖：存储层实现内核定义的 `SyncSink` trait，内核不感知存储。

硬约束：

- `mail-core` 与 `mail-store` **不得**依赖 `tauri` 或任何桌面层类型；它们可以被独立的单元测试和集成测试直接驱动。
- `src-tauri` 只做边界与胶水：参数校验、状态管理、事件转发、凭据读写，不承载协议或存储逻辑。
- 前端不直接访问文件系统、数据库或网络；所有能力通过 IPC 命令与事件暴露。

## 2. Crate 模块地图

### `crates/mail-core`

| 模块 | 状态 | 职责 |
|---|---|---|
| `imap::client` | 已实现 | TCP + rustls（隐式 TLS / STARTTLS / 无）、`LOGIN`、`LIST`、`SELECT`、`UID SEARCH`、`UID FETCH`（`BODY.PEEK`）、`UID STORE`、`APPEND`、`NOOP`、`IDLE`、`LOGOUT`；`ImapError::is_reconnectable()` 区分可重连故障 |
| `imap::utf7` | 已实现 | RFC 3501 修改版 UTF-7 邮箱名编解码 |
| `imap::preset` | 已实现 | QQ / 163 / 126 / 自定义 IMAP 预设与授权码引导、按域名猜测预设 |
| `html` | 最小实现 | `ammonia` HTML 消毒与远程内容默认拒绝（B4 扩展 `cid:`、远程图片重写、样式策略） |
| `mime` | 已实现 | `parse_header`（头解析，RFC 2047/GBK）+ `parse_message`（正文 + 附件提取，B3） |
| `smtp` | 已实现（B5a） | `lettre 0.11`：`build_message`/`build_draft`/`send`（隐式 TLS / STARTTLS / 明文测试；HTML alternative、附件、线程头） |
| `sync` | 已实现（B3a） | `SyncSink` trait、`sync_folder`/`sync_folders`（增量 UID、`UIDVALIDITY` 重置、分批 FETCH、游标持久化）、`wait_for_change`（IDLE）、`format_uid_set` |
| 会话聚合 | 前端实现（B4b） | 见 `apps/desktop/src/lib/threads.ts`：`References` → `In-Reply-To` → 自身 `Message-ID` 回溯 + 主题归一化回退；`threads` 表与跨文件夹持久线程尚未接入 |

### `crates/mail-store`

- `Store`：持有 `rusqlite::Connection`，打开即执行 pragmas 与迁移。
- `schema`：v1 DDL（见 §4）。
- 仓储方法：账号 / 文件夹与同步游标 / 消息与标志 / 正文 / 搜索（`from:` `to:` `subject:` `has:` `is:` `since:` `before:` 过滤 + FTS5/LIKE 自由词）/ 未读计数 `unread_counts()` / 设置 / 附件。
- `sink.rs`：`impl SyncSink for Store`（内核同步结果落库）；`save_parsed_body` 负责正文净化与附件 blob 落盘。
- 凭据**永不入库**（只存系统钥匙串）。

### `apps/desktop/src-tauri`

- `lib.rs`：Tauri 构建、托盘菜单、关闭到托盘、设置持久化、数据目录初始化、命令注册。
- `paths.rs`：`--data-dir` 便携数据目录解析；`credentials.rs`：keyring 凭据存取（service `com.senaramail.app`）。
- `state.rs`：`AppState`（`Mutex<Store>` + 数据/blob 目录 + 同步监督器）与 `SharedSink`（逐次加锁的 `SyncSink` 适配）。
- `sync_runtime.rs`：`SyncSupervisor` 与每账号同步任务（连接 → LIST → 逐文件夹同步 → IDLE → 重同步；指数退避重连；每轮同步后合并通知与刷新角标；事件 `senara://sync-state` / `senara://mail-updated`）。
- `notifications.rs`：新邮件通知合并（每轮同步一条，主窗口聚焦时静默，中英跟随 `ui_language`）。
- `badge.rs`：未读聚合 → 托盘气泡/标题、窗口标题 `Senara Mail (N)`、macOS/Linux 应用角标、Windows 任务栏覆盖图标（运行时像素绘制），广播 `senara://unread-changed`。
- `api.rs`：IPC 命令（账号 CRUD、文件夹/消息/搜索、正文按需拉取、标志更新、手动同步、发信与存草稿、未读计数、界面语言）。
- 插件：`tauri-plugin-single-instance`（首个注册，二次启动聚焦主窗口）、`tauri-plugin-notification`、`tauri-plugin-opener`。

### `apps/desktop/src`

- `styles/tokens.css`：纸感设计令牌（色 / 字体 / 圆角 / 动效）；`fonts.css`：本地 woff2 子集与 OFL 注释。
- `i18n/`：`zh-CN` / `en-US` 类型安全字典（约 80 键），`resolveLocale` 支持跟随系统/手动切换，`{name}` 插值。
- `lib/`：`types.ts`（IPC 类型，camelCase）；`api.ts`（Tauri `invoke`/`listen`，非 Tauri 自动降级 mock）；`mock.ts`（演示数据，含 3 封会话链）；`html.ts`（阅读窗文档构建：远程图片拦截、`cid:` 解析、纯文本/转义）；`virtual.ts`（固定行高虚拟窗口）；`format.ts`（字节/日期/发件人）；`threads.ts`（会话聚合）；`query.ts`（搜索语法解析，与 Rust 语义一致）。
- `store/`：`mail.ts`（账号/文件夹/消息/阅读/搜索/同步状态）、`settings.ts`（窗口设置）、`ui.ts`（语言偏好）、`compose.ts`（写信弹窗草稿状态）。
- `lib/compose.ts`：地址解析校验、回复/回复全部/转发草稿构建（引用转义、线程头）、`htmlToText`/`isEmptyHtml`、出站负载组装、附件 base64 读取；`compose.test.ts`。
- `components/ComposeDialog.tsx`：TipTap 富文本写信弹窗（按需加载）、附件、本地自动保存与恢复提示、存草稿/发送。
- `components/`：`Sidebar`（写邮件/账号/文件夹未读计数/同步状态/设置）、`MessageList`（按会话聚合行：参与者、封数徽标、未读/星标/附件）、`ReadingPane`（回复/回复全部/转发 + 会话切换条）、`AccountWizard`、`SettingsDialog`（含语言与账号移除）、`ComposeDialog`（TipTap 写信弹窗，懒加载）、`Emblem`、`icons`；`App.tsx` 三栏布局、快捷键（`j/k/Enter/c/r/a/f//s/Esc/Ctrl+Q`）与 `senara://unread-changed` 订阅。
- 已完成（B4b）：会话聚合、搜索语法、通知合并、托盘/任务栏未读角标、单实例。

## 3. 数据流

### 收信同步（B3b 已落地）

```
sync supervisor (tokio task per account)
  → mail_core::imap::ImapConnection（IDLE / 周期兜底 / 唤醒补拉）
  → mail_core::mime 解析头与正文
  → mail_store::Store 批量单事务写入（元数据 + FTS + 附件 blob）
  → Tauri event: senara://sync-state / senara://mail-updated / senara://unread-changed
  → 合并通知（每轮同步一条）+ 托盘/任务栏/标题未读角标
  → 前端 store 更新列表、会话聚合与未读数
```

### 读信与渲染（B4a 已落地）

```
点击消息 → invoke 取本地正文（缺则回拉 IMAP）→ mail_core::html 消毒
→ 远程资源按策略阻断/重写 → sandbox iframe srcdoc 渲染
→ 链接一律走系统浏览器（opener 插件）
```

## 4. 本地存储设计（schema v1，B2 落地）

- 表：`accounts`、`folders`、`messages`、`message_bodies`、`attachments`、`threads`、`labels`、`message_labels`、`rules`、`saved_searches`、`settings`。
- 索引：`messages(folder_id, date_ts DESC, id DESC)`、`messages(account_id, date_ts DESC)`、`messages(thread_id)`、`messages(message_id)`。
- FTS5：`messages_fts` 使用 `trigram` 分词（中文子串检索），`rowid = messages.id`；查询词全部 ≥ 3 字符走 `MATCH`，否则回退 `LIKE`；应用层写入/删除时同步索引。结构化过滤（`from:` 等）在 SQL 层追加转义后的 `LIKE` / 布尔 / 时间范围条件。
- 附件：内容寻址 `blobs/<sha256[:2]>/<sha256>`，先写临时文件再原子改名；重复内容自动去重；提供孤儿清理。
- 迁移：`PRAGMA user_version` 驱动，每个版本在单事务内应用，重复执行幂等。

## 5. 安全与隐私基线

- 凭据只进系统钥匙串；配置类型手写 `Debug` 脱敏并配测试（见 `ImapConfig`）。
- 零遥测、零自有服务器；唯一外部网络出口是用户添加的邮箱服务器与 GitHub Releases（更新检查）。
- 邮件正文视为不可信输入：sandbox iframe + `ammonia` 消毒 + 远程内容默认拒绝 + 链接系统浏览器打开。
- 依赖审计纳入 CI（RustSec）；发布暂不签名，README 说明首次运行放行方式。

## 6. 约定

- 提交：Conventional Commits + `Signed-off-by`（DCO）；功能分支 `feat|fix|chore/<scope>`，PR 合并进 `main`（squash）。
- 版本号：单一来源校验 `scripts/check-versions.py`（`Cargo.toml` workspace / `src-tauri/Cargo.toml` / `package.json` / `tauri.conf.json` 一致）。
- 本地环境注意（Windows 开发机）：exFAT 无符号链接 → pnpm 用 `apps/desktop/pnpm-workspace.yaml` 的 `nodeLinker: hoisted`；目录含空格 + GNU 工具链 → 设置 `CARGO_TARGET_DIR=E:/Projects/senara-mail-target`。
- 测试：`cargo test -p mail-core -p mail-store`、`pnpm typecheck && pnpm test && pnpm build`；假 IMAP 服务器位于 `crates/mail-core/tests/imap_fake_server.rs`，可扩展 STARTTLS 升级。
