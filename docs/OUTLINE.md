# Senara Mail 开发大纲（v0.2）

> **开发者文档**：普通用户请先看 [README](../README.md)、[使用指南](USER_GUIDE.md) 与 [隐私说明](PRIVACY.md)。
> 状态：定稿 v0.2 · 2026-12-23 · 已由项目负责人逐条拍板（待定项已清零）
> 产品显示名：**Senara Mail**（品牌：Senara；Mail 为旗下一个应用）
> GitHub 仓库名：`senara-mail` · 本地工作目录：`E:/Projects/Senara Email`
> 应用标识（bundle identifier）：`com.senaramail.app`

---

## 0. 已定决策一览（Locked Decisions）

| # | 决策项 | 结论 |
|---|---|---|
| 1 | 目标平台与技术形态 | 三端（Windows / macOS / Linux），**Tauri 2 + Rust 内核** |
| 2 | V1 账号与协议范围 | **通用 IMAP/SMTP 优先**（QQ/163/126 授权码、Gmail/iCloud 应用专用密码、自定义企业邮）；**不注册、不内置任何 OAuth client id**，OAuth2 整体推迟到 V1 之后 |
| 3 | 功能原则 | 尽可能丰富，**零商业功能**；项目托管 GitHub，自动构建 + 自动发布 |
| 4 | 仓库与许可 | **公开仓库 + GPLv3**（开源优先；README 附反对加广告/会员化的立场声明与品牌名使用说明） |
| 5 | 视觉基调 | **浅色纸感信纸风** |
| 6 | AI 边界 | **不做 AI**，一个入口都不留 |
| 7 | V1 功能清单 | 全进 V1，**分 P0 / P1 两波验收** |
| 8 | 发布流水线 | **全自动无签名起步**（推 `v*` tag → 三端矩阵构建 → Release） |
| 9 | 首发验收平台 | **Windows 先行**；macOS/Linux 由 CI 编译校验兜底 |
| 10 | 前端选型 | **React 19 + TypeScript + Vite + Tailwind CSS 4 + Zustand**，pnpm |
| 11 | 命名规则 | 应用名做主键 `mail-*`（不共用 `senara-` 前缀）；对外显示名 Senara Mail |
| 12 | 应用图标 | **细线信封 + 衬线 S**（暖白纸面、墨线、低饱和，托盘小尺寸可辨） |
| 13 | 默认快捷键 | **Gmail 单键风**（`j/k` `Enter` `Esc` `c` `r/a/f` `e` `s` `/` `Ctrl+K`），全部可改、输入框内失效 |
| 14 | 便携版 | **提供**：Windows 免安装 zip、Linux AppImage、启动参数指定数据目录 |
| 15 | 仓库名 | `senara-mail` |
| 16 | 版本节奏 | 单通道 stable，手动推 tag；`v0.1.0`→`v0.2.0`→`v0.3.0`→`v1.0.0` |
| 17 | 字体方案 | 方案 A 现代商务信纸（见第 6 章）；OFL 声明随包、思源子集化 |
| 18 | 关闭窗口 | 默认最小化到托盘；`Ctrl+Q` 真退出；设置可改为直接退出 |
| 19 | 默认语言 | 跟随系统；可手动切换；“跟随系统”为默认项 |
| 20 | bundle identifier | `com.senaramail.app` |
| 21 | 协作流程 | PR + DCO（Signed-off-by）+ CI 绿；`main` 分支保护 |
| 22 | 自动更新 | 后台静默检查 + 非侵入提示 + 手动确认安装；设置可关 |
| 23 | 许可证细节 | GPLv3 原文进 `LICENSE`；README 立场声明；不使用 CLA |

---

## 1. 产品定位与反臃肿红线

### 1.1 一句话定位
本地优先、零商业化、纸感信纸风的高端商务桌面邮件客户端，三端可用，功能尽可能丰富。

### 1.2 商业红线（坚决不做）
- 收件箱广告、会员 / 付费墙、“免广告”付费项
- 限时优惠 / 促销弹窗、捆绑推广
- 用户行为遥测、数据上报与变现
- 默认开启的付费 AI 入口（**本项目整体不做 AI**）

### 1.3 “丰富”的定义
- 功能全部开源免费，可以多到覆盖商务场景
- **每一项增强都必须可一键关闭，关掉后不留残影、不降级核心体验**
- 默认克制：AI 零入口、通知可合并、远程内容默认不加载、更新不替用户做决定
- 零自有服务器：直连邮箱服务器，数据只在本机

### 1.4 目标用户
同时管理多个邮箱、邮件量大、注重隐私与效率的商务重度用户。

---

## 2. 技术架构

### 2.1 壳层
- **Tauri 2**：Windows 用 WebView2，macOS 用 WKWebView，Linux 用 WebKitGTK
- 不打包浏览器内核，安装包量级约 10 MB
- bundle identifier：`com.senaramail.app`

### 2.2 后端：Rust 同进程内核（不启 sidecar）
依赖方向严格向下：

| Crate / 目录 | 职责 | 约束 |
|---|---|---|
| `crates/mail-core` | IMAP/SMTP、MIME 解析、同步引擎、HTML 消毒、线程聚合 | **纯 Rust，不依赖 Tauri**，可独立单测 |
| `crates/mail-store` | SQLite 存储、迁移、FTS5 索引 | 不依赖 Tauri |
| `apps/desktop/src-tauri` | Tauri 外壳：IPC 命令、托盘/通知/窗口、钥匙串 | 只做边界与胶水 |

关键 crate：
- IMAP：`async-imap` 0.12（2026-10 仍维护）
- SMTP：`lettre` 0.11
- MIME：`mail-parser`
- HTML 消毒：`ammonia`
- OAuth2（预留）：`oauth2` + `reqwest`
- 凭据：`keyring`
- 存储：`rusqlite`（bundled SQLite）
- 运行时：`tokio`

### 2.3 前端（`apps/desktop/src`）
- React 19 + TypeScript + Vite
- Tailwind CSS 4 + 定制纸感设计令牌（不套现成 UI 库皮肤）
- Zustand 状态管理
- 虚拟列表（邮件长列表）、TipTap（写信富文本）
- 包管理器：pnpm

### 2.4 已知坑（写入验收清单）
1. Windows 上 Tauri 省的是安装包与磁盘，**不是内存**（WebView2 同属 Chromium）；对外不拿内存当卖点。
2. Linux WebKitGTK 版本随发行版走，HTML 正文渲染与字体需单独适配。
3. `async-imap` 基于 futures，与 tokio-tls 需桥接；无维护中的 `imap-pool`，连接池自建。
4. IMAP 修改版 UTF-7 中文文件夹名（已发送/草稿等）需自写解码。
5. Outlook 个人账号已关闭密码登录，只能 OAuth（M1）。

### 2.5 目录骨架
```
senara-mail/                      # 仓库（crates 不带 senara- 前缀）
├─ crates/
│  ├─ mail-core/                  # 纯 Rust：IMAP/SMTP、MIME、同步引擎、HTML 消毒
│  └─ mail-store/                 # SQLite + FTS5 + 迁移
├─ apps/
│  └─ desktop/                    # Tauri 2 外壳（src-tauri）+ React 19 前端（src）
│     └─ src-tauri/
├─ docs/
│  └─ OUTLINE.md
└─ .github/workflows/release.yml
```

---

## 3. 数据模型与同步引擎

### 3.1 表结构（分表，正文与元数据分离）
`accounts` / `folders` / `messages`（元数据）/ `message_bodies` / `attachments` / `threads` / `labels` / `rules` / `saved_searches` / `settings`

- 凭据**不进库**，只进系统钥匙串 / 凭据管理器
- 索引：`folder_id + sent_at` 联合索引；`messages_fts`（FTS5，中文分词 / trigram，短词退回 LIKE）
- 附件：内容寻址独立文件（blob），定期清理孤儿文件

### 3.2 同步引擎
- 增量：`UIDVALIDITY + UID`，记录每个文件夹已同步最大 UID
- 实时：IMAP IDLE 长连接 + 周期兜底核对
- 补拉：针对 QQ/网易“数量变了、编号未到”按序号补拉
- 睡眠唤醒后立即重连补收
- 写入：批量同步单事务提交；WAL 模式读写并发
- 缓存：正文按需拉取 + 过期淘汰，点开不等待
- 托盘常驻时 IDLE 连接继续存活（关闭窗口 ≠ 退出）

---

## 4. 账号体系

- **V1**：通用 IMAP/SMTP，全部走“授权码 / 应用专用密码”经典路线（决策 #24）
  - QQ / 163 / 126 授权码向导（分步引导、剪贴板自动识别授权码、测试连接与失败原因提示）
  - Gmail（16 位应用专用密码，需 2FA）、iCloud（App 专用密码，需 2FA，SMTP 587 STARTTLS）
  - 自定义企业 IMAP（含常见企业邮预设）
  - **Outlook.com / Hotmail / Live 个人账号不支持**：微软自 2024-09-16 起停用基本身份验证，仅 OAuth 可用；向导按域名识别并明确提示，不提供弱化安全的变通方案
- **OAuth2（推迟到 V1 之后）**：不注册、不内置任何 client id；将来以 BYO（用户自带 client id）方式实现，接口抽象保留

---

## 5. 功能清单与版本分期

### 5.1 P0（第一批验收）：核心闭环
- 多账号 + 统一收件箱
- IMAP IDLE 实时收信、断线重连、唤醒补拉
- 本地优先缓存、离线可读可搜
- 三栏布局（侧栏 / 列表 / 阅读）、会话聚合、虚拟滚动
- 安全阅读：HTML 消毒、远程图片默认不加载、链接系统浏览器打开、正文 sandbox iframe 渲染
- 纯文本 / 简洁阅读模式
- FTS5 全文搜索（支持中文）+ 搜索语法 `from: / to: / subject: / has:attachments / is:unread / since:`
- 系统通知（多封合并）、托盘常驻（关闭窗口默认最小化到托盘）、未读角标
- 凭据只进系统钥匙串 / 凭据管理器
- 零遥测、零上报、无自有服务器

### 5.2 P1（第二批验收）：效率增强（每项可关）
- 富文本 + Markdown 快捷输入写信
- 附件拖入、回复/转发保留原附件
- 草稿自动保存并同步服务器草稿箱
- 多签名、邮件模板、定时发送、发送撤回窗口
- 联系人自动补全（基于本地收发记录）
- 收件规则（发件人地址 / 域名 / 主题关键词 → 移动 / 归档 / 已读 / 删除）
- 黑白名单
- `Ctrl+K` 指令中心、可自定义单键快捷键（默认 Gmail 单键风：`j/k` 上下封、`Enter` 打开、`Esc` 返回、`c` 写信、`r/a/f` 回复/全部回复/转发、`e` 归档、`s` 星标、`/` 搜索；输入框内自动失效）
- 保存的搜索 / 智能文件夹
- 导出 .eml / .html / PDF / Markdown、打印
- 主题与密度调节、阅读栏宽调节
- 中英文双语界面（默认跟随系统语言，可手动切换）

### 5.3 V1.5
- 日历、联系人独立管理页、本地数据库可选加密

### 5.4 永远不做
- AI、广告 / 会员 / 任何付费点、自有云端中转服务器、行为遥测

---

## 6. 高端商务视觉与交互

### 6.1 基调
浅色纸感信纸风——暖白 / 米白纸感底、墨黑正文、低饱和点缀、细分割线、大留白，靠线体与装帧排版取胜。

### 6.2 应用图标（#12）
- **细线信封 + 衬线 S**：暖白纸面 + 墨线细描信封廓形，中心一个细衬线体 “S”
- 低饱和；托盘 16px / 32px 小尺寸仍清晰可辨；输出多尺寸 ico / icns / png

### 6.3 字体方案 A：现代商务信纸（#17）
| 位置 | 西文 | 中文 |
|---|---|---|
| 大标题 / 品牌字 | Instrument Serif | 思源宋体 Heavy |
| 正文 / 长阅读 | Newsreader | 思源宋体 Regular/Medium |
| 界面 UI / 数字 | Inter | 思源黑体 |
| 引用 / 签名点缀（备用） | — | 汇文明朝体（CC0）/ 霞鹜文楷（OFL） |

字体合规与工程约束：
- 上述主字体全部 SIL OFL 1.1（或 CC0），允许随软件打包分发；安装包 / 关于页随附版权声明与 OFL 文本；不得单独售卖字体文件
- 思源宋体/黑体完整字重文件过大，必须 `pyftsubset` 子集化（常用汉字 3500 + 拉丁）后再打包，控制安装包体量
- 不使用 MiSans、HarmonyOS Sans 等“免费商用但禁再分发”的厂商字体打包进开源仓库

### 6.4 设计令牌
- 色 / 字体 / 间距 / 线宽 / 圆角 / 动效时长统一写入 `design-tokens`，三端共用一套
- 动效克制：单次 < 200ms，尊重系统“减少动态效果”
- 正文阅读模式行宽可调；密度可调

### 6.5 交互约定
- 关闭窗口默认最小化到托盘；`Ctrl+Q` 真退出；设置可改为直接退出
- 更新提示非侵入，不打断写信/阅读
- 三端 WebView 渲染差异纳入验收

---

## 7. 安全与隐私

- 凭据只进系统钥匙串 / 凭据管理器，不写数据库、不写日志
- 零遥测、零上报、无自有服务器，直连用户添加的邮箱服务器
- 正文在 sandbox iframe 渲染，`ammonia` 消毒
- 远程图片默认不加载，链接用系统浏览器打开
- 删除账号同时清除本地数据与凭据
- 依赖审计纳入 CI

---

## 8. 工程质量与发布

### 8.1 仓库与许可（#4 / #15 / #23）
- 仓库：公开仓库 `senara-mail`
- 许可证：**GPLv3**（`LICENSE` 放原文；crate/package 元数据标 `GPL-3.0-or-later`）
- README 附立场声明：反对将 Senara Mail 改名加广告/会员化的商业 fork；品牌名与图标归 Senara 所有，不在 GPL 授权范围内

### 8.2 版本节奏（#16）
- 单通道 stable，手动推 tag 触发发布（不连推自动发版、不设 beta 通道）
- `v0.1.0`（M0 骨架）→ `v0.2.0`（P0）→ `v0.3.0`（P1）→ `v1.0.0`（正式）

### 8.3 GitHub Actions
- **PR 校验**：三端编译 + Rust 单测 + 前端 Vitest + 依赖审计（可加 clippy / fmt / tsc 检查）
- **发布**：推 `v*` tag → `tauri-apps/tauri-action` 矩阵并行：
  - `windows-latest`（x64，含 NSIS 安装包 + 免安装 zip）
  - `macos-latest`（aarch64）+ `macos-15-intel`（x86_64，`macos-13` 已退役）（dmg）
  - `ubuntu-22.04`（x64）+ `ubuntu-22.04-arm`（仅公开仓库可用）（AppImage / deb）
  - 自动建 Release、上传安装包
- **签名策略**：无签名起步，README 写明首次运行放行方式（Windows SmartScreen / macOS Gatekeeper）；不接自动更新器、不配置任何密钥或 Secrets（决策 #25），有用户量后再评估购置代码签名证书

### 8.4 便携版（#14）
- Windows：免安装 zip；Linux：AppImage 天然便携；macOS：dmg
- 支持启动参数指定数据目录（数据随目录走）

### 8.5 自动更新（#22）
- 启动后延迟后台静默检查 GitHub Releases
- 有新版本仅弹一条非侵入提示；用户点「下载并安装」才下载并重启应用
- 设置中可关闭自动检查或改为仅手动检查
- 无遥测（仅请求 releases 清单）

### 8.6 协作流程（#21）
- `main` 分支保护；功能分支 → PR → CI 三端编译 + 测试全绿才可合
- 提交要求 `Signed-off-by`（DCO 轻量签署，不设 CLA）
- 自己的开发也走 PR 保留历史

### 8.7 测试策略
- Rust 单测 + 内置假 IMAP/SMTP 服务器集成测试
- 前端 Vitest；E2E 优先覆盖 mock 数据版界面（Tauri 原生 WebDriver 偏弱，可用浏览器预览模式跑 Playwright）
- 版本语义化（semver）+ CHANGELOG

---

## 9. 里程碑与验收

| 里程碑 | 版本 | 内容 | 验收标准 |
|---|---|---|---|
| **M0** | v0.1.0 | 工程初始化 + 纸感设计令牌 + 字体子集化流程 + 图标（细线信封+S）+ Tauri 窗口 + CI 首绿 | 三端 CI 编译通过；Windows 真机可启动空窗口；托盘常驻与关闭行为可配置；中英双语框架生效 |
| **M1（P0）** | v0.2.0 | 读 / 收 / 发 / 搜完整闭环 + 多账号 + 安全阅读 + Gmail/Outlook OAuth2 | 1 万封邮箱首同步耗时可接受；搜索响应 < 200ms；断网可读可搜；冷启动与常驻内存在原型阶段实测记录 |
| **M2（P1）** | v0.3.0 | 效率增强项全部上线且每项可关 + 默认快捷键 + 便携版 | 逐项开关测试通过；关闭后无功能残留；Win zip 便携版数据随目录走验证通过 |
| **M3（v1.0）** | v1.0.0 | 三端安装包 + 安全巡检 + 文档发布 | 推 tag 自动产出三端 Release；README/LICENSE(DCO/字体 OFL 声明)/CHANGELOG 齐备 |

---

## 10. 待定小项

（已清零）

---

## 11. 变更记录

### v0.1 → v0.2（2026-12-23）
- 许可证由“公开仓库 + 非商用许可”改为 **GPLv3**（#4 修正），README 增立场声明与品牌名使用说明（#23）
- 新增 #12–#22：图标方向、默认快捷键、便携版、仓库名 `senara-mail`、版本节奏、字体方案 A、关闭窗口最小化托盘、默认语言跟随系统、bundle identifier `com.senaramail.app`、协作流程 PR+DCO+CI 绿、自动更新策略
- 第 2 章新增 bundle identifier 与仓库名；第 3.2 增加托盘常驻 IDLE 说明
- 第 6 章新增图标、字体方案 A、字体合规与子集化、交互约定
- 第 8 章扩充为 8.1–8.7（许可、版本、CI、便携版、更新、协作、测试）
- 第 9 章里程碑绑定版本号并补验收项；第 10 章待定项清零

---

## 12. 实施进度

### M0 · v0.1.0（2026-12-23）

已落地的骨架与里程碑一一对应：

| 项 | 状态 | 说明 |
|---|---|---|
| 仓库基础 | 完成 | 本目录 `git init -b main`；`.gitignore` / `.editorconfig` / `.gitattributes` / `LICENSE`(GPLv3 原文) / `README.md` / `CONTRIBUTING.md`(DCO) |
| Rust workspace | 完成 | `crates/mail-core`（ammonia 消毒 + 远程内容默认拒绝，2 单测）、`crates/mail-store`（WAL + FTS5 校验，2 单测）、`apps/desktop/src-tauri` |
| 桌面壳 | 完成 | Tauri 2.13；1280×820 窗口；托盘图标 + 菜单（显示 / 设置 / 退出 `CmdOrCtrl+Q`）；关闭窗口默认最小化到托盘（可在设置切换）；`settings.json` 持久化；`crate-type = ["rlib"]`（Windows GNU 下 cdylib 会链接失败） |
| 前端骨架 | 完成 | React 19 + TS 6 + Vite 8 + Tailwind 4.3 + Zustand 5；纸感令牌 `src/styles/tokens.css`；`zh-CN` / `en-US` 跟随系统（vitest 3 用例）；纸感空状态首页 + 设置弹窗 |
| 字体流程 | 完成 | `scripts/gen-charset.py`（GB2312 一级 3755 字 + ASCII）→ `fetch-fonts.sh` → `subset-fonts.sh`；5 个可变字重 woff2 合计约 2.7 MB；OFL 文本在 `public/fonts/LICENSES/` |
| 图标 | 完成 | `scripts/render-icon.py` 渲染 1024 源图 → `pnpm tauri icon` 输出 ico / icns / png |
| CI / Release | 完成 | `.github/workflows/ci.yml`（dco / frontend / rust / 三端 tauri-check）；`release.yml`（推 `v*` tag 矩阵发布 + Windows 便携 zip 上传；零密钥、零 Secrets） |

本地环境适配（已写入 README）：
- exFAT 盘不支持符号链接 → `apps/desktop/pnpm-workspace.yaml` 固定 `nodeLinker: hoisted` + `packageImportMethod: copy`
- 工作目录含空格且本机为 GNU 工具链 → `CARGO_TARGET_DIR=E:/Projects/senara-mail-target`（`windres` 不接受含空格路径）；CI 云端路径无空格不受影响

### M1 · B1 IMAP 内核（2026-12-24）

- `crates/mail-core/src/imap/`：
  - `utf7.rs`：RFC 3501 修改版 UTF-7 编解码（RFC 示例向量、中文文件夹名、`&` 转义、非法输入拒绝）
  - `preset.rs`：QQ / 163 / 126 / 自定义 IMAP 预设（IMAP/SMTP 端点 + 授权码引导文案）与按邮箱域名猜测预设
  - `client.rs`：`ImapConfig`（`Debug` 脱敏密码）+ `ImapConnection`：TCP + rustls（隐式 TLS、webpki-roots、ring 提供者）→ `async-imap 0.12`（tokio::io 传输）；`list_mailboxes`（UTF-7 解码 + `\Noselect` 判定）、`select`、`uid_search`、`fetch_headers`（`BODY.PEEK[HEADER]`，不产生 `\Seen` 副作用）、`fetch_raw`、`store_flags`、`append_message`、`noop`、`idle_round`（IDLE + 超时 + 归还会话）、`logout`；全部命令带超时
- 测试：`cargo test -p mail-core` 共 21 项通过（13 单元 + 8 集成：进程内假 IMAP 服务器覆盖 LOGIN/LIST/SELECT/UID SEARCH/FETCH/STORE/APPEND/IDLE/LOGOUT，含错误密码、不存在邮箱、IDLE 新数据与超时）
- 暂缓（B3 同步引擎一起做）：连接池/自动重连与 29 分钟 IDLE 续期调度、STARTTLS、真实服务器联调（QQ/163 授权码）；OAuth2 仍只预留

### M1 · B2 本地存储 v1（2026-12-24）

- `crates/mail-store` 从骨架升级为完整存储层：
  - `schema.rs`：schema v1（accounts / folders / messages / message_bodies / attachments / threads / labels / message_labels / rules / saved_searches / settings）+ `messages_fts`（FTS5 `trigram`）+ 级联删除触发器；`PRAGMA user_version` 驱动迁移（单事务、幂等）；每连接 pragmas：WAL、foreign_keys、recursive_triggers、synchronous=NORMAL、busy_timeout=5000
  - `store.rs`：`Store` 仓储 —— 账号 upsert/list/delete（按 email 归并、保留 created_at）、文件夹 upsert + 同步游标（`uid_validity` / `last_synced_uid`）、`insert_messages` 批量单事务（`(folder_id, uid)` 幂等 upsert，保留已有正文并刷新 FTS）、`list_messages` 分页倒序、`apply_flag_patch`、`delete_message`、`clear_folder`（清空并重置游标）、`save_body`/`get_body`（写入即索引纯文本）、`search_messages`（trigram MATCH / 短词 LIKE 回退 / 作用域 All|Account|Folder / 用户输入加引号防操作符注入、LIKE 通配符转义）、`set_setting`/`get_setting`、附件去重写入与查询、`referenced_blob_digests`
  - `blobs.rs`：附件内容寻址（`blobs/<sha256[:2]>/<sha256>`，临时文件原子改名、同内容复用、`prune_orphan_blobs` 清理孤儿与残留临时文件、拒绝非法 blob key）
  - `models.rs`：serde 友好的 `Account` / `Folder` / `Message` / `NewMessage` / `FlagPatch` / `MessageBody` / `Attachment` / `TlsSetting` / `SearchScope` 等（凭据字段刻意缺席）
- 测试：`cargo test -p mail-store` 共 23 项通过（6 单元 + 17 集成：迁移幂等与重开、pragmas、账号 upsert、文件夹游标保留、消息批量写入与排序、同 UID 重插更新且保留正文、批量原子回滚、正文索引与替换、中英文混合检索与操作符/通配符注入防护、作用域过滤、删除/级联与 FTS 一致性、设置、附件去重、blob CAS 去重与孤儿清理、1000 条批量写入检索）

### M1 · B3a 同步引擎内核（2026-12-24）

- `crates/mail-core/src/mime.rs`：`parse_header(raw)` 基于 `mail-parser 1.0`（启用 `full_encoding` 解码 GBK/GB2312）→ `ParsedHeader`（subject、from name/addr、to/cc 地址、Date→Unix 秒、Message-ID / In-Reply-To / References 去尖括号）；对坏输入恒返回默认值
- `crates/mail-core/src/sync.rs`：
  - `SyncSink` trait（`apply_batch` / `reset_folder` / `set_cursor`），存储实现由桌面层基于 `mail-store` 提供
  - `sync_folder` / `sync_folders`：`SELECT` 后比较 `UIDVALIDITY`（变化则重置文件夹并从头同步）；`UID SEARCH UID <cursor+1>:*` 并客户端过滤 RFC 3501 §6.4.8 的「返回最高 UID」怪癖；`UID FETCH BODY.PEEK[HEADER]` 每批 200（`HEADER_BATCH_SIZE`），每批后持久化游标且只推进到连续返回的前缀（短响应下次从缺口重试）；空 FETCH 时用 `NOOP` 探活，把断流暴露为可重连错误
  - `wait_for_change`：IDLE 轮次续期（`IDLE_ROUND` 24 分钟，低于 RFC 2177 的 29 分钟上限）直到有新数据或达到最大轮次；`format_uid_set` 压缩 UID 区间
- `imap::FetchedHeader.internal_date` 改为 `Option<i64>`（Unix 秒，来自 chrono）
- 测试：`cargo test -p mail-core` 共 40 项通过（21 单元 + 10 假 IMAP 服务器 + 9 同步引擎集成：分批同步、增量仅拉新 UID、查询怪癖过滤、UIDVALIDITY 重置、空文件夹、断线可重连、多文件夹顺序、IDLE 新数据与超时）
- 暂缓到 B3b：Tauri 外壳（数据目录 / `--data-dir`、keyring、账号命令、同步监督器与事件）

### M1 · B3b 同步运行与 Tauri 外壳（2026-12-24）

- `crates/mail-core`：
  - `mime::parse_message`（完整邮件：按 `PartKind::Text/Html` 精确提取正文，避免 `text_bodies/html_bodies` 互相合成；`attachments()` 提取文件名/内容类型/Content-ID/内联标志/解码字节）
  - `SyncSink: Send` 约束（桌面层 `tokio::spawn` 要求 future Send）
- `crates/mail-store`：
  - `sink.rs`：`impl SyncSink for Store`（SyncedHeader→NewMessage；`\Seen/\Flagged/\Answered/\Draft` 标志映射；Date 缺失回退 INTERNALDATE）
  - `Store::save_parsed_body`：保存正文（纯文本 / 原始 HTML / 氨净化 HTML）+ 附件内容寻址落盘 + `has_attachments` 标记
  - 新增对 `mail-core` 的依赖（`SyncSink` 适配与 `ParsedMessage` 落库）
- `apps/desktop/src-tauri`：
  - `paths.rs`：`--data-dir <path>` / `--data-dir=<path>` 便携数据目录解析
  - `credentials.rs`：keyring 4（`v1` 模式）存取删凭据，service `com.senaramail.app`，以邮箱为键
  - `state.rs`：`AppState { store: Mutex<Store>, data_dir, blob_dir, supervisor }` + `SharedSink`（逐次加锁、锁不跨 await 的 SyncSink 适配）
  - `sync_runtime.rs`：`SyncSupervisor`（每账号 tokio 任务：连接→`LIST` 建文件夹（属性+中英文名识别角色，INBOX 最后同步）→逐文件夹同步→INBOX 上 IDLE（`tokio::select!` 响应停止）→新数据/超时后重同步；可重连错误指数退避 5s→60s，认证/配置错误停止任务并报 `error`）；事件 `senara://sync-state`、`senara://mail-updated`
  - `api.rs`：命令 `list_accounts` / `add_account`（先探测登录再保存凭据与账号并启动同步）/ `remove_account`（停任务 + 删凭据 + 级联删本地数据）/ `list_folders` / `list_messages` / `get_message` / `get_message_body`（本地无正文则 `fetch_raw`→`parse_message`→消毒→落库 + blob 缓存）/ `search_messages` / `set_message_flags`（本地立即生效 + 尽力推送 IMAP `UID STORE`）/ `sync_account`
  - `lib.rs`：setup 初始化数据目录 / DB / blob 并恢复已有账号同步；命令注册
- 测试：`cargo test -p senara-mail --lib` 4 项通过（路径解析、角色识别、IMAP 配置映射）；`cargo test -p mail-core -p mail-store` 68 项通过（core 42 + store 26）；`cargo check --workspace` 通过

### M1 · B4a 前端核心界面（2026-12-24）

- 接入层：`src/lib/types.ts`（与 Rust IPC 对应，后端模型统一 `camelCase`）；`src/lib/api.ts`（Tauri `invoke`/`listen` + `@tauri-apps/plugin-opener`，非 Tauri 环境自动降级到 `src/lib/mock.ts` 演示数据：1 账号 4 文件夹 44 封信、正文、附件、内联图、搜索）
- 状态：`src/store/mail.ts`（账号/文件夹/列表/阅读/搜索/同步状态；`bootstrap`、`selectAccount/selectFolder/selectMessage`、标志更新、`runSearch`、事件处理）；`src/store/ui.ts`（语言偏好，localStorage）
- 三栏布局 `App.tsx`：Sidebar（账号切换/添加、文件夹按角色排序与图标、同步状态点与刷新、设置）+ 中栏工具栏（搜索框、清除）+ 虚拟列表 + 阅读窗；首次运行/无账号引导页；错误提示条
- 阅读窗 `ReadingPane.tsx`：sandbox iframe（`sandbox="allow-same-origin"`、无 allow-scripts；后端已氨净化，父页面拦截链接点击交给系统浏览器）；`lib/html.ts` `buildEmailDocument` 远程图片默认替换为透明像素并计数提示「已阻止 N 张远程图片 / 显示图片」、去 `srcset`、`cid:` 内联图解析为 data URL、纯文本模式（转义换行）、无 HTML 时只渲染纯文本；附件列表（文件名/大小）
- 列表 `MessageList.tsx`：固定行高虚拟滚动（`lib/virtual.ts` `computeWindow`，overscan、首尾钳制、选中行自动滚入视野）；未读点/加粗、星标切换、回形针、日期格式化（当天时间/月日/年月日）
- 账号向导 `AccountWizard.tsx`：服务商预设（来自 `mail-core` 的 `provider_presets`/`guess_provider`，输入邮箱自动猜 QQ/163/126）、授权码提示、高级设置（用户名/IMAP/SMTP 主机端口/TLS 三选）、校验与提交（`add_account` 后端先探测登录）
- 快捷键（输入框内禁用）：`j/k` 上下、`/` 聚焦搜索、`s` 星标、`Esc` 关闭弹窗/清搜索/取消选中、`Ctrl+Q` 退出；设置弹窗新增语言下拉与账号移除（二次确认）
- 其他：`vite.config.ts` 注入 `__APP_VERSION__`；`lib/format.ts`（字节/日期/发件人）；i18n 扩充至约 80 键（中英完整）
- 测试：前端 `pnpm test` 23 项通过（i18n 3、html 10、virtual 5、组件 SSR 渲染 5）；`pnpm typecheck`、`pnpm build` 通过；浏览器预览实测（mock 模式三栏/向导/选中渲染正常）
- 待办（B4b）：会话聚合、搜索语法 `from:/to:/subject:/...`（需后端检索支持）、通知合并、托盘未读角标、单实例；B5 写信与发送

### M1 · B5a SMTP 发送内核与命令（2026-12-24）

- `crates/mail-core/src/smtp.rs`：
  - `SmtpConfig`（隐式 TLS / STARTTLS / 明文测试，Debug 脱敏密码）
  - `OutgoingMessage` + `OutgoingAttachment`；`build_message`（纯文本 → `text/plain`；含 HTML → `multipart/alternative`；含附件 → 外层 `multipart/mixed`；`In-Reply-To`/`References` 自动补尖括号；至少一个收件人否则报错）；`build_draft`（允许无收件人：临时 envelope 仅用于绕过 lettre 校验，不序列化）
  - `send(config, message)`：`lettre 0.11`（`builder` + `smtp-transport` + `tokio1-rustls-tls`），有用户名时 `AUTH PLAIN/LOGIN`
- `apps/desktop/src-tauri/src/api.rs`：
  - `send_message(OutgoingInput)`：取账号与 keyring 凭据 → `smtp::send`；成功后尽力 `APPEND (\Seen)` 到服务端「已发送」文件夹（失败不影响发送结果）
  - `save_draft(OutgoingInput)`：`build_draft` 后 `APPEND (\Draft \Seen)` 到「草稿箱」
  - `OutgoingInput` 含 `to/cc/bcc/subject/textBody/htmlBody/inReplyTo/references/attachments(dataBase64)`
- 测试：`cargo test -p mail-core` 共 **53 通过**（30 单元 + 10 imap + 4 smtp 假服务器集成 + 9 sync）；smtp 集成覆盖信封/收件人/Bcc 不写入头部、HTML+附件 multipart、无用户名跳过认证、连接拒绝报错
- 暂缓 B5b：写信界面（富文本/Markdown）、回复/转发预填、附件选择与本地草稿自动保存（store 侧草稿）

### M1 · B5b 写信界面与回复/转发（2026-12-24）

- 依赖：`@tiptap/react`、`@tiptap/starter-kit`、`@tiptap/pm`（3.35，StarterKit 已含 Link / Underline）；写信弹窗按需加载（`React.lazy`），初始包维持约 297 KB、写信分包约 425 KB（gzip 134 KB）
- `src/lib/compose.ts`：地址解析与去重、地址校验、主题前缀（Re:/Fwd: 不重复）、`replyReferences`（末尾补父 Message-ID，最多 20 个）、`createNewDraft`、`createReplyDraft`（回复/回复全部/转发：`to`/`cc` 排除自身与重复、转发清空收件人、引用头与 `blockquote` HTML 转义、转发/回复沿用原附件）、`htmlToText`、`isEmptyHtml`、`inspectDraft`、`buildOutgoingInput`、`readBlobAsBase64`；`quotedPlainText`
- `src/store/compose.ts`：写信弹窗状态；`src/components/ComposeDialog.tsx`：
  - 发件账号选择（多账号）、收件人/抄送/密送（按需展开）、主题、TipTap 富文本工具栏（加粗/斜体/下划线/删除线/无序/有序/引用/行内代码；StarterKit 自带 Markdown 输入规则如 `- `、`# `、`> `、`**bold**`）
  - 附件：文件选择（`<input type="file">`，base64 读出，单文件 25 MB 上限）、移除；回复/转发自动带出原附件（跳过内联图与无字节附件）
  - 草稿：输入停 900 ms 自动写入本机 `localStorage`（标题栏显示「已在本机自动保存」）；新邮件打开时若发现上次异常退出遗留草稿可一键恢复/忽略；「存草稿」与关闭确认里的「存草稿并关闭」调用后端 `save_draft`（APPEND `\\Draft \\Seen` 到草稿箱），成功/放弃/发送后清除本地备份
  - 发送：`Ctrl/Cmd+Enter` 或按钮 → 地址/收件人校验 → `send_message`（SMTP 发送 + 尽力存入已发送）；失败保留内容并就地显示错误
  - 关闭：有内容时弹出「继续编辑 / 存草稿并关闭 / 放弃」；`Esc` 逐级关闭
- `ReadingPane` 头部新增「回复 / 回复全部 / 转发」按钮与快捷键提示；`Sidebar` 新增「写邮件」主按钮；`App` 快捷键新增 `c` / `r` / `a` / `f`（输入框内自动禁用，写信弹窗打开时让位于弹窗）
- mock 后端：`sendMessage` / `saveDraft` 在演示库的已发送/草稿箱中即时落信
- i18n 扩充约 48 键（中英完整）
- 测试：`pnpm test` 共 **38 通过**（新增 `compose.test.ts` 15 项：地址/前缀/引用链/HTML 文本/空文档判定/回复与回复全部与转发/草稿校验/出站负载/mock 发信与草稿）；`pnpm typecheck`、`pnpm build` 通过；浏览器实测：写邮件（填写→发送→已发送可见）、`r` 回复预填（引用块/收件人/Re: 主题）、Esc 关闭确认、存草稿并关闭→草稿箱可见

### 决策 #24：V1 不做 OAuth，改走授权码 / 应用专用密码经典路线（2026-12-24）

- 用户决定：不注册 Google / Microsoft 的 OAuth 应用（client id），V1 沿用授权码经典路线。
- 核实结论（2026-12）：Outlook.com / Hotmail 个人账号自 2024-09-16 起已彻底停用 IMAP/SMTP 基本身份验证，**没有**应用专用密码可用，只能 OAuth；Gmail 与 iCloud 在开启两步验证后仍可用应用专用密码走 IMAP/SMTP（Gmail 的 IMAP 自 2025-01 起默认开启）。
- 落地：`mail-core::imap::preset` 新增 `Gmail`、`Icloud` 预设（`ServerEndpoint` 增加 `tls: EndpointTls::{Implicit, StartTls}`，iCloud SMTP 587 STARTTLS）；`ProviderPreset::ALL` 扩为 6 个；`api.rs` 预设 DTO 带 `imapTls` / `smtpTls`；`AccountWizard` 按预设写入 TLS、按邮箱域名自动识别、对 Outlook 系域名给出明确不支持提示；mock 预设同步。
- 影响：B6（Gmail PKCE / Outlook OAuth2）从 M1 移出，M1 剩余工作只剩性能实测与发布。

### M1 · B4b 会话聚合 / 搜索语法 / 通知角标 / 单实例（2026-12-24）

- `mail-store`：
  - `search.rs`：`parse_query`（引号感知分词；`from:` / `to:` / `subject:` / `has:attachments`（含 `附件`）/ `is:unread|read|starred|flagged|answered` / `since:YYYY-MM-DD` / `before:YYYY-MM-DD`；未知或非法值回落为自由词）；`parse_date_to_unix`（严格日历校验，纯算法无时区依赖）
  - `store.rs`：`search_messages` 应用结构化过滤（转义 `LIKE` / 布尔 / 时间范围），自由词仍走 FTS5 trigram 或 LIKE 回退；新增 `unread_counts()`（按文件夹聚合未读，排除垃圾箱/已删除/草稿，含自定义文件夹）
  - 测试：`crates/mail-store/tests/search_query.rs` 3 项（过滤组合、LIKE/SQL 注入转义、未读排除规则）+ search 单元测试 10 项
- `src-tauri`：
  - 插件：`tauri-plugin-single-instance 2.5`（首个注册，二次启动聚焦已有窗口）、`tauri-plugin-notification 2.8`
  - `notifications.rs`：每次同步通过合并为**一条**通知（主窗口聚焦时不打扰；按 `ui_language` 中英输出；多条时列出前 3 位发件人与计数，主题截断 48 字）；纯函数 `compose_payload` 3 项单测
  - `badge.rs`：聚合未读 → 托盘气泡、macOS 托盘标题、窗口标题 `Senara Mail (N)`、macOS/Linux `set_badge_count`、Windows `set_overlay_icon`（运行时用 3×5 点阵字体绘制 32×32 铜色圆形数字徽标，纯像素代码无外部资源）；广播 `senara://unread-changed`
  - `api.rs`：新增命令 `unread_counts`、`set_ui_language`；`set_message_flags` / `remove_account` 后刷新角标；`sync_runtime.rs` 在每轮同步后合并通知并刷新角标
- 前端：
  - `lib/threads.ts`：会话聚合 `groupThreads`（沿 `References` → `In-Reply-To` → 自身 `Message-ID` 回溯到列表内根消息；缺失时回退主题归一化 `Re:/Fwd:/回复:/转发:` 去前缀、压缩空白、小写；无 id 无主题消息独立成会话）；聚合未读数/星标/附件与参与者
  - `lib/query.ts`：与 Rust 语义一致的搜索语法解析（mock 预览用）；`lib/query.test.ts` 6 项；`lib/threads.test.ts` 8 项
  - `MessageList`：每会话一行（参与者列表、封数徽标、未读加粗/圆点、时间取最新一封、`j/k` 按会话移动并定位到最新一封）；`ReadingPane` 顶部新增会话切换条（当前封高亮、未读圆点、点击切换）；`Sidebar` 文件夹未读计数；搜索框占位与语法提示
  - `store/mail.ts`：`unreadCounts` / `totalUnread` / `refreshUnread` / `applyUnreadSummary`；`App.tsx` 订阅 `senara://unread-changed`、`document.title` 未读计数、进入时同步 UI 语言到后端
  - i18n 新增会话/语法文案（中英）
  - 演示数据加入 3 封回复链便于浏览器预览
- 本地验证：`cargo test -p mail-core -p mail-store` 全绿（core 53、store 33）；`cargo test -p senara-mail --lib` **8 通过**；`cargo clippy -p mail-core -p mail-store --all-targets -- -D warnings`、`cargo fmt --check`、`cargo build -p senara-mail` 通过；前端 `pnpm typecheck`、`pnpm test` **54 通过**、`pnpm build` 通过；浏览器实测：会话行聚合（3 封 + 参与者）、收件箱未读计数 5、标题 `Senara Mail (5)`、搜索 `is:unread has:attachments` → 2 封
- 说明：会话聚合目前在**当前列表范围内**计算（同一文件夹或同一搜索结果）；`threads` 表与跨文件夹持久线程留待后续。搜索语法在 `search_messages` 的命令层生效，`saved_searches` / 智能文件夹将在 M2 接入同一语法。

### M1 验收实测（2026-12-24）

- `crates/mail-store/tests/perf.rs`：合成数据 + 假 IMAP 服务器验证 10,000 封首同步 2.70 s / 5.80 s；最长搜索 14.44 ms（< 200 ms）；断网可读可搜 2.15 ms；冷开本地库 8.70 ms。
- 桌面冷启动（带 10,000 封本地库，debug 构建）：响应正常，工作集 32.8 MB、私有内存 6 MB。
- 完整数据与命令见 `docs/PERFORMANCE.md`。M1 本地验收通过（B6 OAuth2 按决策 #24 推迟到 V1 之后）。

### M2 / M3 完成摘要（2026-12-24，提交至 `3650369` 及之后）

- **M2 功能开关系统**：`mail-store::flags` 持久化 11 项增强开关（`feature.<key>`），关闭不留残影；设置「增强功能」标签逐项切换。
- **M2 收件规则**：`mail-store::rules`（AND 条件：发件人/域名/主题/附件/未读；动作：已读/星标/删除/移动）+ 黑名单/白名单（白名单优先），在 `insert_messages` 同一事务内应用，受 `feature.rules` 控制。
- **M2 写信增强**：schema v2 `pending_sends` + `send_queue.rs` 后台 1s 投递（定时发送、发送撤回窗口、取消即不发送）；多签名、模板、联系人自动补全；设置「写信增强」页管理。
- **M2 检索效率**：`saved_searches` 仓储 + 智能文件夹、Ctrl+K 指令中心、自定义单键快捷键注册表。
- **M2 导出与外观**：schema v3 `message_bodies.raw_source`、`.eml/.html/.md` 导出与打印/PDF、列表密度（88/64px）、阅读栏宽（760/1080/铺满）、CSP 收紧。
- **决策 #25：移除自动更新器与全部密钥**：Tauri 2 Updater 官方强制验签且不可关闭，需要 minisign 密钥与 GitHub Secrets；为保持「零密钥、零 Secrets、全自动发布」的轻量红线，移除 `tauri-plugin-updater`、前端更新提示与设置开关、release.yml 签名环境变量，新版本从 GitHub Releases 手动下载。
- **M3 安全**：`mail-core::html` XSS 语料回归 9 组向量；生产/开发独立 CSP；依赖审计 CI job。
- **最终测试基线**：mail-core 33+10+4+9、mail-store 14+1+3+3+18+3、senara-mail --lib 10+、前端 68 项；`cargo fmt/clippy/check/build`、`pnpm typecheck/test/build`、`check-versions.py` 全绿。版本统一为 `1.0.0`。

### v1.0.1 打磨迭代（2026-12-25）
- **P0 缺陷修复**：全工作区 clippy 通过并将 CI 门禁扩至 `--workspace --all-targets`；同步任务无可选文件夹改为可重连；定时/撤回队列失败改为指数退避并在 5 次失败后发通知；导出文件名保留 Unicode；前端切换账号/文件夹/搜索加代际令牌防竞态。
- **P1 性能与无障碍**：schema v4（`pending_sends.attempts` / `last_error` + 未读部分索引 `idx_messages_unread`，迁移幂等）；`get_message_body` 串行化与缓存复查防 IMAP 连接风暴；列表行与文件夹按钮补 aria 语义。
- **P2 重构**：`lock_error()` 与通知语言解析收敛到公共位置，新增 5 项回归测试（迁移幂等、失败记录与重排、退避序列、导出文件名、可重连错误分类）。
- **跨文件夹持久会话**（schema v5 索引）：`insert_messages` 按 RFC 5322 引用链与主题归一化（30 天窗口）分配持久 `thread_id` 并维护 `threads` 表；新增 `list_thread_messages` 命令，阅读窗会话切换条可跨收件箱 / 已发送展示同一会话；新增 3 项后端 + 1 项前端回归测试，10,000 封首同步 5.14 s 仍在基线内。
- **E2E 与版本**：`scripts/e2e-smoke.py` Playwright 冒烟与键盘可达性全绿；四处版本统一 `1.0.1`，打 `v1.0.1` tag 发布。

### v1.1.0 登录体验（2026-12-25）
- **浏览器 OAuth 快速登录**：`mail-core::oauth`（PKCE S256、授权 URL、单次回环回调、令牌交换/刷新、id_token 身份解析、内置极简 HTTPS 客户端）；IMAP `AUTHENTICATE XOAUTH2`（`ImapAuthMode`）、SMTP `AUTH XOAUTH2`（`SmtpConfig.oauth`）；支持 Gmail / Google Workspace 与 Outlook.com / Microsoft 365。
- **多种登录方式并存**：账号向导双模式「快速登录 / 授权码·应用密码」；QQ / 163 / 126 / iCloud / 企业邮箱保留授权码或应用专用密码并可一键打开服务商设置页；账号向导原有密码流程不变。
- **凭据与设置**：schema v6（`accounts.auth_kind` / `oauth_provider`）；刷新令牌存钥匙串 `oauth:<邮箱>`，访问令牌仅在内存缓存并提前 60s 自动刷新；设置「OAuth 应用」页可覆盖 Google（Client ID + Secret）与 Microsoft（Client ID）client；账号列表对 OAuth 账号提供「重新授权」；`start_oauth_login` / `reauth_oauth` / `oauth_providers` / `get_oauth_config` / `set_oauth_config` 命令。
- **测试与验证**：mail-core oauth 单测 + 本地 HTTP 令牌交换、回环回调（成功 / state 不符 / 取消 / 超时）；mail-store schema v6 回归；桌面端 OAuth 配置优先级、错误映射、IMAP 配置（XOAUTH2）单测；前端 mock OAuth 流程、向导/设置 SSR 测试；E2E 新增 OAuth 快速登录与 OAuth 设置页冒烟。
