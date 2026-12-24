# Senara Mail

> 纸感信纸 · 高端商务桌面邮件客户端 · 本地优先 · 零商业化 · 零 AI 打扰

**Senara Mail** 是 [Senara](https://github.com/senara) 品牌旗下的桌面邮件客户端：三端（Windows / macOS / Linux）可用、浅色纸感信纸风、功能尽可能丰富，但**绝不商业化臃肿**。

- 状态：`v1.0.0`（M1–M3 全部完成，本地全量验收通过）
- 技术栈：Tauri 2 + Rust 内核（`mail-core` / `mail-store`）+ SQLite/FTS5 + React 19 + TypeScript + Vite + Tailwind CSS 4
- 完整大纲：[`docs/OUTLINE.md`](docs/OUTLINE.md)

## 我们坚决不做

- 收件箱广告、会员 / 付费墙、“免广告”付费项、促销弹窗、捆绑推广
- 用户行为遥测与数据变卖
- AI 功能（一个入口都不留）
- 自有云端中转服务器（直连你添加的邮箱服务器，数据只在本机）
- 内置 OAuth client id：V1 只走授权码 / 应用专用密码经典路线，不注册、不内置任何 OAuth 应用凭据

## V1 已实现

- 账号：QQ / 163 / 126 授权码、Gmail / iCloud 应用专用密码、自定义企业 IMAP/SMTP；Outlook.com / Hotmail 个人账号因微软已停用基本身份验证而不支持（向导会明确提示）
- 收发：IMAP IDLE 实时收信、增量 UID 同步、`UIDVALIDITY` 重置、断线重连、本地优先离线可用；SMTP 465/587、HTML/附件、回复/转发、签名与模板、定时发送、发送撤回窗口、联系人补全
- 整理：三栏布局、虚拟列表、会话聚合、全文搜索（FTS5 trigram + 中文短词 LIKE 回退 + `from: to: subject: has: is: since: before:` 语法）、收件规则与黑白名单、保存的搜索 / 智能文件夹
- 安全阅读：HTML 氨净化、sandbox iframe 无脚本、远程图片默认拦截并可一键显示、`cid:` 内联图、纯文本模式、链接走系统浏览器
- 效率：11 项增强功能独立开关（关掉不留残影）、`Ctrl+K` 指令中心、可自定义单键快捷键、导出 `.eml/.html/.md` 与打印/PDF
- 体验：浅色纸感信纸风、字体方案 A（OFL 子集化）、中英双语、托盘常驻与未读角标、合并通知、单实例、Windows 便携 `--data-dir`
- 详细功能清单与验收数据见 [`docs/OUTLINE.md`](docs/OUTLINE.md) 与 [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md)

## 仓库结构

```
crates/
  mail-core/        纯 Rust 邮件内核（IMAP/SMTP、MIME、同步引擎、HTML 消毒）——不依赖 Tauri
  mail-store/       SQLite + FTS5 本地存储
apps/desktop/       Tauri 2 外壳（src-tauri/）+ React 19 前端（src/）
scripts/            字体下载 / 子集化、图标渲染、字符集生成
docs/OUTLINE.md     开发大纲（唯一事实来源）
.github/workflows/  CI（PR 三端校验）与 Release（推 v* tag 自动发布）
```

## 开发环境

- Node.js 22+ / pnpm 10+（本地为 exFAT 盘时请使用 `apps/desktop/pnpm-workspace.yaml` 中的 `nodeLinker: hoisted`）
- Rust stable ≥ 1.98
- Windows：WebView2 运行时；Linux：`libwebkit2gtk-4.1-dev` 等（见 CI 脚本）；macOS：Xcode CLT
- 字体工具：`pip install fonttools brotli pillow`

```bash
# 1) 前端依赖
cd apps/desktop && pnpm install

# 2) 字体（一次性）：下载源 → 子集化到 public/fonts/
bash scripts/fetch-fonts.sh
bash scripts/subset-fonts.sh

# 3) 启动开发窗口
pnpm tauri dev

# 4) 质量检查
pnpm typecheck && pnpm test && pnpm build
cd ../.. && cargo test --workspace
```

> **Windows 本地构建注意（本机环境）**：`E:\Projects\Senara Email` 在 exFAT 盘上且路径含空格 —— exFAT 不支持符号链接（已用 `apps/desktop/pnpm-workspace.yaml` 的 `nodeLinker: hoisted` 规避），Rust GNU 工具链的 `windres` 也不接受含空格路径，构建时请把 target 指到无空格目录：
>
> ```bash
> CARGO_TARGET_DIR="E:/Projects/senara-mail-target" pnpm tauri dev
> CARGO_TARGET_DIR="E:/Projects/senara-mail-target" cargo test --workspace
> ```
>
> CI（Linux/macOS/Windows 云端路径无空格）不受影响，不需要该变量。

## 发布

推送版本 tag 即触发 GitHub Actions 三端矩阵构建并创建 Release：

```bash
git tag v1.0.0 && git push origin v1.0.0
```

- 应用安装包暂不买付费代码签名证书，也不使用任何更新签名密钥（首次运行放行方式见下）；新版本需从 GitHub Releases 手动下载。

- Windows：NSIS 安装包 + 免安装便携 zip
- macOS：Apple Silicon 与 Intel 两个 dmg
- Linux：AppImage + deb

首次运行提示属于未签名包正常现象：Windows 点「更多信息 → 仍要运行」；macOS 在「系统设置 → 隐私与安全性」放行，或 `xattr -dr com.apple.quarantine /Applications/Senara\ Mail.app`。

## 许可与立场

- 代码以 **GNU General Public License v3.0 or later** 发布，见 [`LICENSE`](LICENSE)。
- **立场声明**：Senara Mail 反对将其改名、加广告、做会员付费墙的商业 fork；GPL 允许商业使用，但官方渠道只发布无广告、无遥测的版本。品牌名 “Senara”、“Senara Mail” 与图标归 Senara 所有，不在 GPL 授权范围内。
- 字体子集（`apps/desktop/public/fonts/`）为 SIL OFL 1.1 授权（Instrument Serif、Newsreader、Inter、Noto Serif SC / Source Han Serif、Noto Sans SC / Source Han Sans），版权与 OFL 文本见 `apps/desktop/public/fonts/LICENSES/`。
- 贡献请遵循 [`CONTRIBUTING.md`](CONTRIBUTING.md)（DCO 轻量签署）。
