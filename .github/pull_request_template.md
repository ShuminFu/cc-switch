## Summary / 概述

<!-- Briefly describe what this PR does and why. / 简要描述这个 PR 做了什么以及为什么。 -->

## Related Issue / 关联 Issue

<!-- Link the related issue. Use "Fixes #123" to auto-close it when merged. -->
<!-- 关联相关 Issue。使用 "Fixes #123" 可在合并时自动关闭。 -->

Fixes #

## Screenshots / 截图

<!-- If applicable, add before/after screenshots. / 如有需要，请添加修改前后的截图。 -->

| Before / 修改前 | After / 修改后 |
|-----------------|---------------|
|                 |               |

## Checklist / 检查清单

- [ ] `pnpm typecheck` passes / 通过 TypeScript 类型检查
- [ ] `pnpm format:check` passes / 通过代码格式检查
- [ ] `pnpm test:unit` passes / 通过前端单元测试
- [ ] `pnpm i18n:check` passes / 通过国际化键一致性检查
- [ ] `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` pass (if Rust code changed) / 通过 Rust 格式、Clippy 与测试（如修改了 Rust 代码）
- [ ] Updated i18n files for all locales if user-facing text changed / 如修改了用户可见文本，已更新所有语言的国际化文件
- [ ] Updated the user manual (`docs/user-manual`) if behaviour visible to users changed / 如修改了用户可见行为，已更新用户手册
