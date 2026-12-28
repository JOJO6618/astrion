# 工具意图等待文案

桌面端的工具状态映射在 `static/src/utils/chatDisplay.ts`，中英文文案取自 `static/src/locales/zh-CN` 和 `static/src/locales/en-US`。手机端用 `mobile/tool/sync_tool_status.mjs` 生成 `mobile/lib/data/web_tool_status.g.dart`。调整桌面映射或词条后，先同步，再核对生成文件。

```sh
node mobile/tool/sync_tool_status.mjs
node mobile/tool/sync_tool_status.mjs --check
node --test test/2026-12-27_MobileToolIntent/sync.test.mjs
```

在 `mobile/` 目录运行数据和界面验证。

```sh
flutter test --no-pub --concurrency=1 \
  ../test/2026-12-27_MobileToolIntent/ \
  ../test/2026-12-27_MobileNavigationRecovery/tool_caption_test.dart \
  ../test/2026-12-27_MobileConversations/controller_test.dart
```

以 `write_file` 为例，准备时显示「准备写入文件」，执行中没有完整意图时显示「正在写入文件」。完整意图到达后沿用同一条摘要，正常轮换到实际内容。界面测试等候原有的 690 毫秒过渡结束后再判断旧标题已从组件树移除。工具真实名称、事件身份、结果、终态和审批信息的检查与标题文案分开。
