# 侧栏快照与消息操作

在 `mobile/` 工作目录运行以下命令。

```sh
flutter test --no-pub ../test/2026-12-27_MobileSidebarPerformance/
flutter test --no-pub --reporter expanded --dart-define=MOTION_FONT="$CJK_FONT" ../test/2026-12-27_MobileSidebarPerformance/sidebar_probe.dart
```

常规测试使用合成会话，检查侧栏进入、停稳和收回时的缓存状态，后台消息更新，输入框与占位文字连续性，消息菜单锚点、Asta 操作栏和引导分组。设置与 [手机界面测试](../2026-12-27_MobileFrontend/README.md) 相同的 `MOTION_DIR` 和 `MOTION_FONT` 可保留 20 帧输入框过渡。

第二条命令单独执行配对耗时对照，`CJK_FONT` 指向可用的中文字体文件。使用 18 个工作区，逐次切换实时与快照绘制，略过各轮预热，分别在相同的 32 个采样时刻测量。输出为 `RenderRepaintBoundary.toImage(pixelRatio: 3)` 离屏渲染读回时间与测试框架推进时间。两项均不能换算成真机帧率。iOS 系统材质在独立的 Xcode 测试和模拟器画面中验证。
