# 顶栏菜单和输入栏打开同一个模型面板

本组使用独立的 iOS 模拟器和合成对话。交互测试检查面板是否真的打开或取消。位移测试分别测 Flutter 布局和模拟器录屏，不能由这些数字推断 iPhone 的实际刷新率。

## 时序与交互

1. 按[入场测试](../2026-12-28_MobileSheetEntry/README.md)构建 `menu_probe.dart` 并运行 `testToolbarSheetTransitions`。一次运行按顺序打开上下文、模型、上下文、模型。`closing`、`closed` 是 Flutter 收到 UIKit 通知的时刻，`epoch` 是该次路由入栈的估计时刻，三者以微秒为单位。构建 50 起在 iOS 16 及以上选中面板项后无动画关闭菜单，收到 `closed` 后才入栈，外部取消仍用系统收回动画。较早系统仍等系统关闭后再入栈。`firstMs` 和 `entered` 分别从路由入栈算到首次可见位移和完全展开。当前时序检查见[即时关闭回归](../2026-12-30_MobileInstantMenu/README.md)。构建 48、49 的[首帧同步实验](../2026-12-29_MobileModelLayers/README.md)仅供历史对照。
2. 按[原生菜单回归](../2026-12-27_MobileNativeMenus/README.md)重新安装 `menu_preview.dart`，确保模拟器为浅色且使用软件键盘。执行 `testComposerModelAfterToolbarDismissal`，检验点击菜单外部后没有打开推理滑轨，再点输入框、键盘上方的模型按钮，确认模型面板能打开，原键盘收起。
3. 录制下面的位移样本时只运行 `testToolbarSheetTransitions`。不同版本保持同一模拟器、入口、外观和操作顺序。正式归档使用 `lib/main.dart`。

## 录制与分析

在 `mobile/` 启动专用模拟器并完成上述测试工程安装。录制命令在一个终端运行，每次使用新的文件名。

```sh
xcrun simctl ui "$SIMULATOR_ID" appearance light
xcrun simctl io "$SIMULATOR_ID" recordVideo --codec=h264 build/toolbar-sample.mp4
```

另一个终端从 `mobile/` 执行测试。结束后在录制端按 Ctrl+C，等 `simctl` 报告已写入文件。

```sh
xcodebuild -project build/NativeMenuUITests.xcodeproj -scheme NativeMenuUITests \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -parallel-testing-enabled NO \
  -only-testing:NativeMenuUITests/GlassInteractions/testToolbarSheetTransitions test
```

在仓库根目录运行，需要可执行 `ffmpeg` 和安装了 NumPy 的 Python 3。可依次传入多份录屏。

```sh
python3 -B test/2026-12-28_MobileMenuHandoff/measure_sheet.py mobile/build/toolbar-sample.mp4
```

- 录屏采用可变帧率，时间戳可能乱序。FFmpeg 按原解码序列输出灰度帧，重写时间戳只为顺序输出，保留原帧，不重采样到 30 fps。
- 画面缩至 201 × 437，检查横坐标 32 至 63 的竖条，避开顶栏菜单和中间手柄。连续四行的中位灰度高于 252 视为白色面板，结合变暗的背景识别停稳区间。只适用于该浅色合成画面。检测不到四次展示、帧不完整或边界丢失时应检查源片。
- `positions` 从零开始，记录上升超过一个缩小像素的可见高度。`pct` 是最大上升步长除以本次稳定高度。该值用来比较同一面板在连续可辨画面之间跳过的距离，不能和 Flutter 逻辑像素直接相减。录制丢帧也会放大步长，须同时保留分次结果和原始时序。
