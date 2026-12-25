# M1 性能与验收实测记录

> **开发者文档**：普通用户请先看 [README](../README.md)、[使用指南](USER_GUIDE.md) 与 [隐私说明](PRIVACY.md)。

日期：2026-12-24（Windows 开发机，Rust debug 构建，SQLite WAL + FTS5 trigram，数据本地文件）

## 测试方法

- 合成数据：`crates/mail-store/tests/perf.rs` 通过进程内假 IMAP 服务器向**本地文件数据库**同步 10,000 封邮件头（中英文混合主题、发件人、Date、Message-ID），复用真实的 `mail_core::sync::sync_folder` 与 `impl SyncSink for Store`。
- 复现命令：
  ```bash
  cargo test -p mail-store --test perf -- --nocapture --test-threads=1
  # 桌面冷启动实测（保留 10,000 封数据库）：
  SENARA_PERF_DB="E:/Projects/senara-mail-target/perf-data" cargo test -p mail-store --test perf -- --nocapture --test-threads=1
  ```

## 实测结果

| 指标 | 目标（大纲 §9） | 实测 | 结论 |
|---|---|---|---|
| 10,000 封首同步 | 可接受并记录 | **2.70 s / 5.80 s**（50 批 `UID FETCH`，约 270–580 µs/封；含本地 SQLite 单事务批量写入与 FTS 索引） | ✅ |
| 搜索响应（最长） | < 200 ms | **14.44 ms**（2 字中文 LIKE 回退）；FTS 中文 3.21 ms、FTS 英文 3.53 ms、结构化过滤 1.93–2.31 ms | ✅ |
| 离线可读可搜 | 断网可读可搜 | 断开 IMAP 连接后列表 50 封 + 单封读取 + 搜索：**2.15 ms** | ✅ |
| 冷启动打开本地库 | 记录 | 重开 10,000 封本地数据库 + 列表 + 搜索：**8.70 ms / 12.25 ms** | ✅ |
| 桌面冷启动与常驻内存 | 记录 | 1280×820 窗口 `Responding = True`、标题 `Senara Mail`；**工作集 32.8 MB、私有内存 6 MB**（带 10,000 封本地库，debug 构建） | ✅ |

> 说明：首同步两次运行的差异来自磁盘与并行测试负载；真实网络环境下主要耗时为 IMAP 服务器 `UID FETCH` 往返，本地内核部分已低于 6 s。真实账号（QQ/163/Gmail 应用专用密码）联调仍需用户提供测试账号，本记录为合成数据下可复现的验收基线。

## 功能验收（M1 · B1–B5 + B4b）

- 单元测试与集成测试全绿：`mail-core` 54 项（含假 IMAP 服务器、假 SMTP 服务器、STARTTLS 升级、同步引擎）、`mail-store` 34 项（含 schema 迁移、FTS5、搜索语法、附件内容寻址、性能验收）、`senara-mail --lib` 8 项（路径解析、角色识别、通知合并、Windows 角标绘制）、前端 55 项（i18n、HTML 安全、虚拟列表、写信、会话聚合、搜索语法、组件 SSR 渲染）。
- 质量门禁：`cargo fmt --all -- --check`、`cargo clippy -p mail-core -p mail-store --all-targets -- -D warnings`、`cargo check --workspace`、`cargo build -p senara-mail`、`pnpm typecheck && pnpm test && pnpm build` 全部通过。
- 浏览器实测覆盖：三栏布局、账号向导、加星标、写信→发送→已发送、`r` 回复预填与引用块、Esc 关闭确认、存草稿并关闭→草稿箱、会话聚合与会话切换条、未读计数与标题 `Senara Mail (5)`、搜索语法 `is:unread has:attachments`。
- 安全红线：零广告、零会员、零遥测、零 AI、无自有服务器；凭据只进系统钥匙串；正文 HTML 氨净化 + sandbox iframe（无脚本）+ 远程图片默认拦截；`cargo-deny`/RustSec 审计位于 CI `audit` job。

## 便携模式（`--data-dir`）

- `paths.rs` 单元覆盖 `--data-dir <path>` 与 `--data-dir=<path>` 两种写法、空值与回退默认目录。
- Windows Release 同时产出 `SenaraMail_v<tag>_windows-x64_portable.zip`，解压后运行 `senara-mail.exe --data-dir .\data` 即可把邮件库与附件留在随目录走的 `data/` 中；成品包运行验证在一次性推送触发 Release 后进行。
