# Astrion Remote 空白页与工作区切换

在 `mobile/` 下使用已安装的 Flutter 依赖运行。

```sh
flutter test --no-pub --concurrency=1 ../test/2026-12-29_MobileWelcome/ ../test/2026-12-28_MobileInteractionPolish/interaction_test.dart ../test/2026-12-29_MobileContextAndSync/navigation_sync_test.dart
```

## 核对文案

`welcome_copy_test.dart` 通过生产候选规则遍历七天和六个时段。还会在每小时最后一分钟检查星期边界，在有星期问候的周六下午用固定随机种子抽取一万次，核对称呼、星期和三种语气的比例及连续避重。英文和中文使用相同的句子编号。

`catalog_probe.dart` 可独立输出逐条中文 JSON 数组。字段依次为星期、时段、模式、称呼开关、工作区显示方式、语气、问候、问句、工作区入口、原句编号。每行独立，使用合成名字和工作区，既不连接 Host，也不需要 Excel。对照讨论稿时按行内容计数，忽略行序并保留重复次数。

```sh
dart --packages=.dart_tool/package_config.json ../test/2026-12-29_MobileWelcome/catalog_probe.dart
```

当前中文清单的 13,523 行覆盖 1,008 组条件。按界面可见内容去重后 Chat 有 576 种，Agent 有 2,499 种。这些数字区分了同一内容在多个时段适用的情况。实际手机还会根据可用宽度省略称呼或把工作区名移到入口。

## 检查交互

- `welcome_message_test.dart` 覆盖短名称、长名称、未选择、字体缩放、窄屏和英文界面。`session_test.dart` 检查个人称呼、连接隔离、重试、同一路由反复新建、草稿隔离和工作区恢复。
- `MobileInteractionPolish` 检查输入草稿和键盘升起后两行原文不变且仍可点击工作区。`MobileContextAndSync` 检查侧栏 45 点高热区、左右容差、状态点和空白关闭。普通列表与搜索结果共用同一行组件。
- 真机复核时，分别在 iOS 和 Android 用短名称与长名称切换工作区。确认点开侧栏、设置、相册以及重连后问句保持一致。收起键盘时复核欢迎语和任务卡间距。桌面端、Asta 和节日问候不在本次范围内。
