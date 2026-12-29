# 手机工具详情回归

在 `mobile/` 目录运行以下命令。测试使用合成记录，无需连接私人对话或真实模型。

```sh
dart analyze lib
dart analyze --packages=.dart_tool/package_config.json ../test/2026-12-29_MobileToolResults
flutter test --no-pub ../test/2026-12-29_MobileToolResults/
```

- `report_test.dart` 通过历史消息配对、实时快照和两种对话模式检查结果字段。文件原文、命令输出和结构化业务结果分别处理。替换失败和跨电脑回执不推算缺失的文件改动。
- `output_test.dart` 使用手机应用的时间线组件测试折叠、主题、窄屏字号、长差异滚动、复制和网页来源长按。复制测试只在 Flutter 测试信道拦截剪贴板写入。
- 桌面字段来源可对照 `static/src/components/chat/actions/`，Host 字段见 `backend-rust/src/tools/`、`backend-rust/src/process_runtime/` 和 `desktop-electron/src/browser/`。移动端按单步实际回执展示，新增字段时补对应样例。

真机验收时打开「用时」及工具分组，分别检查短命令和长输出、不同主题的行号与增删色、网站图标与点击打开、带媒体的结果、上下拖动时的阅读位置。网络加载和系统浏览器跳转需在设备上单独验证。
