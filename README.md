# Senara Mail

> **把收件箱，还给邮件本身。**
> 一张安静的纸感信纸、一台只属于你的本地邮箱客户端——没有广告，没有会员，没有遥测，没有 AI 打扰。

Senara Mail 是一款免费、开源、跨平台的桌面邮件客户端（Windows / macOS / Linux）。它把邮件完整保存在你自己的电脑上，直连你添加的邮箱服务器，不经过任何中间云；界面采用浅色纸感信纸风，功能足够丰富，却始终克制、不臃肿。

- 当前版本：**v1.0.0**（已发布，[下载安装包](https://github.com/Snowmelt-Luna/senara-mail/releases)）
- 开源协议：GPLv3，代码完全公开可审计
- 新手必读：[5 分钟上手与完整使用指南](docs/USER_GUIDE.md) · [隐私与数据说明](docs/PRIVACY.md)

---

## 为什么换到 Senara Mail

很多邮箱软件越来越像「广告信息流」：侧栏推服务、收件箱插促销、想去掉广告要开会员，甚至开始在你写字时自动续写。Senara Mail 从第一行代码起就绕开了这条路。

| 你在意的 | 常见臃肿客户端 | Senara Mail |
|---|---|---|
| 收件箱 | 广告、推荐、促销角标 | 只有你的邮件 |
| 收费 | 会员 / 付费去广告 / 功能墙 | 全部功能免费，无会员体系 |
| 隐私 | 行为遥测、云端索引、数据中转 | 全部存本机，直连邮箱服务器，无自有服务器 |
| AI | 默认开启、无处可关 | **一个入口都不留** |
| 外观 | 越改越花哨 | 浅色纸感信纸风，安静耐看 |
| 增强功能 | 绑在一起、关不干净 | 11 项增强各自有开关，关掉不留残影 |
| 断网 | 打开一片空白 | 本地库可读、可搜 |

**我们的承诺**：不为了「显得高端」而收费，也不为了「显得智能」而替你做决定。

---

## 五分钟开始

1. **下载**：前往 [Releases](https://github.com/Snowmelt-Luna/senara-mail/releases)，按系统选择：

   | 系统 | 推荐文件 |
   |---|---|
   | Windows | `Senara.Mail_1.0.0_x64-setup.exe`（安装版），或 `SenaraMail_v1.0.0_windows-x64_portable.zip`（免安装便携版，解压即用） |
   | macOS（Apple 芯片） | `Senara.Mail_1.0.0_aarch64.dmg` |
   | macOS（Intel 芯片） | `Senara.Mail_1.0.0_x64.dmg` |
   | Linux（x64） | `Senara.Mail_1.0.0_amd64.AppImage` 或 `Senara.Mail_1.0.0_amd64.deb` |
   | Linux（ARM64） | `Senara.Mail_1.0.0_aarch64.AppImage` 或 `Senara.Mail_1.0.0_arm64.deb` |

2. **首次运行**：安装包暂未购买付费代码签名证书，系统可能提示「未知发布者」，这是正常现象，放行方式见 [常见问题](docs/USER_GUIDE.md#常见问题)。
3. **添加账号**：点「添加账号」，输入邮箱地址会自动识别服务商；**密码栏请填授权码 / 应用专用密码，不是邮箱登录密码**。各邮箱怎么拿授权码，见 [账号配置一步步来](docs/USER_GUIDE.md#添加账号)。
4. **开始使用**：邮件会自动同步到本地，之后断网也能读、能搜。

> 不会用？从 [完整使用指南](docs/USER_GUIDE.md) 开始，里面有配图级步骤、搜索示例和快捷键速查表。

---

## 支持哪些邮箱

| 邮箱 | 怎么登录 | 备注 |
|---|---|---|
| QQ 邮箱 / Foxmail | 16 位授权码 | 网页版「设置 → 账号 → POP3/IMAP/SMTP」开启 IMAP 并生成 |
| 网易 163 / 126 | 授权码 | 网页版「设置 → POP3/SMTP/IMAP」开启 IMAP 并生成 |
| Gmail | 16 位应用专用密码 | 需先开启两步验证，再在 Google 账号「安全性 → 应用专用密码」生成 |
| iCloud 邮箱 | App 专用密码 | 需先开启双重认证，在 Apple 账户「登录与安全」生成 |
| 企业 / 自建邮箱 | 账号密码或应用专用密码 | 填服务商提供的 IMAP / SMTP 地址与端口；自定义服务器支持隐式 TLS、STARTTLS 与私有 CA |
| Outlook.com / Hotmail 个人账号 | 暂不支持 | 微软已停用 IMAP/SMTP 基本身份验证且无应用专用密码；添加时向导会明确提示，不会让你反复试错 |

Senara Mail 不内置任何 OAuth client id，也不要求你在第三方页面授权给不明应用；V1 走经典 IMAP/SMTP 授权码路线。

---

## 你会用到的功能

**收发与离线**
- IMAP IDLE 实时收信、增量同步、断线自动重连；所有邮件与附件存本地，断网照样翻旧信、搜全文。
- 富文本写信（加粗、斜体、下划线、列表、引用、行内代码，也支持 Markdown 快捷输入）、附件（单文件上限 25 MB）、回复 / 回复全部 / 转发自动带引用与原附件。
- 多签名、邮件模板、联系人自动补全、定时发送，以及**发送后短时撤回窗口**——点错了还有反悔的机会。

**找信与整理**
- 会话聚合：来回几封邮件归成一条，不再刷屏。
- 全文搜索：中文短词也能搜；支持 `from:`、`to:`、`subject:`、`has:attachments`、`is:unread`、`since:`、`before:` 等语法，例如 `from:财务 has:附件 since:2026-11-01`。
- 收件规则与黑 / 白名单：按发件人、域名、主题自动标记已读、星标、移动或删除。
- 保存的搜索 / 智能文件夹、`Ctrl+K` 指令中心、可自定义单键快捷键。

**安静与克制**
- 远程图片默认不加载，避免发件人通过小图片追踪你是否打开邮件；需要时一键显示，邮件里的 `cid:` 内联图照常显示。
- HTML 邮件经过消毒并在无脚本沙箱里阅读，链接点开走系统浏览器；纯文本模式可一键切换。
- 每轮新信合并为一条系统通知；托盘常驻、未读角标、关闭窗口默认最小化到托盘（`Ctrl+Q` 真退出）；中英双语可随时切换。

**随你掌控**
- 11 项增强功能（会话聚合、规则、签名、模板、定时发送、撤回窗口、联系人补全、保存搜索、指令中心、自定义快捷键、导出）都有独立开关，关掉不留残影。
- 导出 `.eml` / `.html` / `.md`，打印 / 存 PDF；列表密度与阅读栏宽可调。
- Windows 便携版支持 `--data-dir .\data`，邮件库与附件跟着 U 盘 / 随目录走。

性能实测：10,000 封邮件首同步 2.70–5.80 秒，最长搜索 14.44 毫秒，冷开本地库 8.70 毫秒，桌面工作集约 32.8 MB（详见 [性能记录](docs/PERFORMANCE.md)）。

---

## 我们坚决不做

- 收件箱广告、会员 / 付费墙、「免广告」付费项、促销弹窗、捆绑推广
- 用户行为遥测与数据变卖
- AI 功能（一个入口都不留）
- 自有云端中转服务器（直连你添加的邮箱服务器，数据只在本机）
- 内置 OAuth client id：不注册、不内置任何 OAuth 应用凭据

完整隐私说明见 [`docs/PRIVACY.md`](docs/PRIVACY.md)。

---

## 常见问题速览

- **为什么填登录密码连不上？** QQ / 163 / 126 / Gmail / iCloud 都需要授权码或应用专用密码，详见 [账号配置](docs/USER_GUIDE.md#添加账号)。
- **Outlook.com / Hotmail 个人邮箱为什么不支持？** 微软已停用基本身份验证且无应用专用密码，V1 不内置 OAuth，见 [使用指南](docs/USER_GUIDE.md#常见问题)。
- **为什么第一次打开系统提示「未知发布者」？** 安装包未购买付费代码签名证书，放行方法见 [使用指南](docs/USER_GUIDE.md#常见问题)。
- **怎么更新到新版本？** 不设后台自动更新器，新版本在 [GitHub Releases](https://github.com/Snowmelt-Luna/senara-mail/releases) 手动下载安装即可，本地邮件库不受影响。

---

## 开发者入口

想看实现、提 Issue 或参与贡献？从这里开始：

- 技术栈：Tauri 2 + Rust 同进程内核（`mail-core` / `mail-store`）+ SQLite/FTS5 + React 19 + TypeScript + Vite + Tailwind CSS 4 + Zustand
- 文档：[产品与架构大纲](docs/OUTLINE.md) · [迭代路线图](docs/ROADMAP.md) · [架构说明](docs/ARCHITECTURE.md) · [性能实测](docs/PERFORMANCE.md) · [更新日志](CHANGELOG.md) · [贡献指南](CONTRIBUTING.md)

```
crates/
  mail-core/        纯 Rust 邮件内核（IMAP/SMTP、MIME、同步引擎、HTML 消毒）——不依赖 Tauri
  mail-store/       SQLite + FTS5 本地存储
apps/desktop/       Tauri 2 外壳（src-tauri/）+ React 19 前端（src/）
scripts/            字体下载 / 子集化、图标渲染、字符集生成
.github/workflows/  CI（PR 三端校验）与 Release（推 v* tag 自动发布）
```

### 本地构建

- Node.js 22+ / pnpm 10+（exFAT 盘使用 `apps/desktop/pnpm-workspace.yaml` 的 `nodeLinker: hoisted`）
- Rust stable ≥ 1.98
- Windows：WebView2 运行时；Linux：`libwebkit2gtk-4.1-dev` 等（见 CI 脚本）；macOS：Xcode CLT
- 字体工具：`pip install fonttools brotli pillow`

```bash
cd apps/desktop && pnpm install
pnpm tauri dev
pnpm typecheck && pnpm test && pnpm build
cd ../.. && cargo test --workspace
```

> **Windows 本地构建注意**：若工作目录在 exFAT 盘且路径含空格，请把 Rust target 指到无空格目录（如 `CARGO_TARGET_DIR="E:/Projects/senara-mail-target"`），避免 GNU 工具链 `windres` 报路径错误；CI 云端不受影响。

### 发布

推送版本 tag 即触发 GitHub Actions 三端矩阵构建并创建 Release，无需配置任何密钥或 Secrets：

```bash
git tag v1.0.0 && git push origin v1.0.0
```

### 许可与立场

- 代码以 **GNU General Public License v3.0 or later** 发布，见 [`LICENSE`](LICENSE)。
- **立场声明**：Senara Mail 反对将其改名、加广告、做会员付费墙的商业 fork；GPL 允许商业使用，但官方渠道只发布无广告、无遥测的版本。品牌名 “Senara”、“Senara Mail” 与图标归 Senara 所有，不在 GPL 授权范围内。
- 字体子集（`apps/desktop/public/fonts/`）为 SIL OFL 1.1 授权（Instrument Serif、Newsreader、Inter、Noto Serif SC / Source Han Serif、Noto Sans SC / Source Han Sans），版权与 OFL 文本见 `apps/desktop/public/fonts/LICENSES/`。
- 贡献请遵循 [`CONTRIBUTING.md`](CONTRIBUTING.md)（DCO 轻量签署）。
