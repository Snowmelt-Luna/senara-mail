# 贡献指南（Contributing）

感谢你愿意为 Senara Mail 出一份力。请在提交之前读完以下几条。

## 开发流程

1. Fork 仓库并从 `main` 切出功能分支：`feat/<scope>-<short-desc>`、`fix/<scope>-<short-desc>`
2. 本地通过检查：
   ```bash
   cd apps/desktop && pnpm typecheck && pnpm test && pnpm build
   cargo fmt --all -- --check
   cargo clippy -p mail-core -p mail-store --all-targets -- -D warnings
   cargo test --workspace
   ```
3. 提交 PR 到 `main`，CI 的三端编译校验与测试必须全绿。
4. PR 合并采用 squash 或 rebase，保持历史线性整洁。

## DCO（开发者原创声明）

本项目不要求 CLA，但每个提交必须带 `Signed-off-by` 尾注，表示你确认有权以 GPL-3.0-or-later 提交该代码：

```bash
git commit -s -m "feat(core): add uid sync skeleton"
```

生成的行长这样：

```
Signed-off-by: Your Name <you@example.com>
```

CI 的 `dco` 作业会检查 PR 内每个提交是否带该尾注。

## 提交信息约定

`<type>(<scope>): <summary>`，其中 `type` ∈ `feat | fix | refactor | perf | test | docs | build | ci | chore`，`scope` 常用 `core | store | desktop | ui | ci | docs`。

## 行为红线

提交内容不得引入广告、会员 / 付费墙、遥测上报、捆绑推广、AI 功能或任何自有服务器中转；不得使用禁再分发的商业字体或私有素材。

## 许可

- 代码：GPL-3.0-or-later
- 字体：SIL OFL 1.1（见 `apps/desktop/public/fonts/LICENSES/`）
- 品牌名与图标不在 GPL 授权范围内
