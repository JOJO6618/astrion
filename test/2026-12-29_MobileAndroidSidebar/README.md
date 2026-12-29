# Android 侧栏停稳时列表重复

构建 41 真机反馈为展开期间正常、停稳后列表前景横向重复并伴随噪点。用户截图宽 1440 像素，重复周期为 288 像素。顶部系统图标和底部按钮正常。Flutter 的 `HistoryBackdrop` 只截取底下的对话，侧栏文字、图标和分组属于上层 `HistoryGlass`。停稳时过渡模糊和半透明合成退出，原有整屏 `ShaderMask` 内含两层 `BackdropFilter`。尚未确认具体驱动或引擎根因。

构建 42 在 Android 将渐隐移到分组内容重绘边界外，只处理与顶部渐隐区域相交的分组。顶部两层模糊独立裁切，列表在起点时关闭。保留展开动画、底图缓存、分组和阅读位置。iOS 仍使用原有合成方式。

在 `mobile/` 运行 `flutter test --no-pub ../test/2026-12-29_MobileAndroidSidebar/ ../test/2026-12-28_MobileReadingPosition/ ../test/2026-12-28_MobileAttachmentMotion/continuity_test.dart ../test/2026-12-27_MobileSidebarTuning/`。20 项通过。新增用例检查 0.989、0.99、0.999、1.0 和反向开合时的实际合成层，滚动后检查分组遮罩与顶部模糊独立，重开后检查位置。

使用 Android API 36.1 临时只读模拟器，1440 × 3200、560 dpi，Impeller OpenGLES。单独以本目录 `probe.dart` 为 Release 入口运行合成列表。原版未复现真机故障。修订版两次展开、滚动、滑动重开四个采样均未发现重复铺排，应用日志未见 Flutter 异常。测试入口不用于交付。最终 APK 由 `lib/main.dart` 构建，模拟器覆盖安装并回读为 1.1.7（42）。

2026-12-29，用户确认构建 42 在原 Android 手机上展开侧栏并停稳后显示正常。
