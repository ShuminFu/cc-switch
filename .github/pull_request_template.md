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

- [ ] `pnpm gate` passes (or `pnpm gate --fast` plus the CI run) / 通过 `pnpm gate`（或 `pnpm gate --fast` 并等待 CI 通过）
- [ ] Tests added or updated for the change / 已为改动添加或更新测试
- [ ] User-facing text goes through `t()` in all five locales (`pnpm check:i18n`) / 用户可见文本已通过 `t()` 并更新全部五种语言
- [ ] Docs, user manual (en/zh/ja) and `CHANGELOG.md` `[Unreleased]` updated if behaviour changed / 如行为有变化，已更新文档、用户手册（中英日）和 `CHANGELOG.md` 的 `[Unreleased]`
