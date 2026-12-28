# 手机对话控制和滚动回归

在 `mobile/` 下运行以下命令。测试使用合成对话、内存安全存储和本地模拟的工作区。

```sh
flutter test --no-pub --concurrency=1 ../test/2026-12-27_MobileControls/ ../test/2026-12-27_MobileSidebarTuning/
```

- `controller_test.dart` 检查新对话配置的首次提交、运行中的待生效权限、计划和只读的恢复顺序、压缩阈值和自适应分母。连续的压缩增量可以续接同一个摘要，ID 不符时必须重新取得快照。跨工作区提醒只采用归属匹配的任务、对话和请求 ID。
- `reading_test.dart` 测量摘要两端与正文边界、整页与内部的滚动距离、上翻后的阅读位置、发送圆心和触控区域。入口测试分别打开 Agent 权限与 Chat 上下文。单次完全访问测试保留人工确认，同时切换自动审核轮次。
- `sheets_test.dart` 验证取消和确认完全访问、有截断预览时查看计划文件、纯自动审批没有人工按钮。
- `../2026-12-27_MobileSidebarTuning/sidebar_tuning_test.dart` 检查开合期间的正文重绘次数、刷新通知合并、停稳和销毁时的更新，以及无选中底色的行仍能点按、长按。

## 独立 HTTPS 联调

在仓库根目录按[临时 Host 与 Relay 的准备步骤](../2026-12-27_MobileConversations/README.md)设置测试二进制路径，再执行以下命令。

```sh
python3 -B test/2026-12-27_MobileRemote/run_relay.py --flutter test/2026-12-27_MobileControls/controls_relay_test.dart
```

该测试对临时账户新建的 Chat 和 Agent 两个对话读写阈值。它会在临时 Host 支持时切换执行环境和网络权限，并测试计划锁定、恢复和手动压缩。模型只返回合成的流式文本。没有临时服务时常规测试自动跳过这一个用例。

原生入口另见 [iOS 模拟器测试](../2026-12-27_MobileNativeMenus/MenuInteractions.swift) 中的 `testConversationControlsAndContextMenu`，使用独立合成会话。真机帧率和系统提醒送达需分开测量。
