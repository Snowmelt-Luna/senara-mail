## 改了什么

<!-- 一句话概括本 PR 的内容；涉及多个模块时分点列出 -->

## 为什么

<!-- 对应的路线图切片（如 B2 / B4）或 issue；解决的问题与取舍 -->

## 怎么验

<!-- 本地实际执行过的命令与结果；新增测试覆盖了什么；需要人工验证的步骤 -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy -p mail-core -p mail-store --all-targets -- -D warnings`
- [ ] `cargo test -p mail-core -p mail-store`
- [ ] `pnpm typecheck && pnpm test && pnpm build`
- [ ] `python3 scripts/check-versions.py`

## 红线自检

- [ ] 无广告 / 会员 / 付费墙 / 促销弹窗
- [ ] 无遥测 / 数据上报 / 第三方网络请求
- [ ] 不引入 AI 功能入口
- [ ] 不使用自有中转服务器
- [ ] 凭据不入库、不入日志（新增配置类型带脱敏 `Debug` 测试）

## 风险与回滚

<!-- 可能的副作用、兼容性影响；出问题如何回滚（通常为 revert 本 PR） -->

## 其他

<!-- 文档同步：OUTLINE 第 12 章 / CHANGELOG Unreleased / ROADMAP 状态；截图（UI 变更时） -->
