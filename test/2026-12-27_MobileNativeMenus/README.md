# iOS 原生菜单与滚动验证

`RunnerTests` 包含 NativeMenuTests，使用应用内真实 UIKit 控件检查上下边缘的材质、滚动条目菜单的创建与取消、顶栏事件、侧栏动画释放，以及输入栏在键盘切换后的大小。常规命令见 [手机应用](../../mobile/README.md)。

## 交互实录

只使用单独的 iOS 26 模拟器。下面的 `SIMULATOR_ID` 指测试模拟器，不能指向个人手机。工程生成脚本使用 CocoaPods 所带的 xcodeproj gem，在 mobile/build 下生成独立的 XCUITest 项目，不触碰正式应用 target。示例从 mobile/ 目录运行。首次运行前检查该模拟器能启动已签名的 Flutter Debug 应用。

```sh
suite="$PWD/../test/2026-12-27_MobileNativeMenus"
xcrun simctl bootstatus "$SIMULATOR_ID" -b
xcodebuild -workspace ios/Runner.xcworkspace -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -derivedDataPath "$PWD/build/ios-sim" \
  FLUTTER_TARGET="$suite/menu_preview.dart" FLUTTER_BUILD_MODE=debug build
xcrun simctl install "$SIMULATOR_ID" build/ios-sim/Build/Products/Debug-iphonesimulator/Runner.app
ruby "$suite/make_ui_tests.rb"
for theme in light dark
do
  xcrun simctl ui "$SIMULATOR_ID" appearance "$theme"
  xcrun simctl launch --terminate-running-process "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile
  xcodebuild -project build/NativeMenuUITests.xcodeproj -scheme NativeMenuUITests \
    -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -parallel-testing-enabled NO test
done
```

测试界面只含合成的旅行计划，点击菜单中的「复制」会将样例放到模拟器剪贴板。保持软件键盘可见。对话操作覆盖右上角、添加附件、回复、侧栏长按、切换模式、消息长按和键盘焦点，另有单独的显示偏好测试。截图在 xcresult 附件内。测试不启动相机，不读取相册或通讯录。

### 侧栏长按菜单和关闭区

1.1.6 构建 8 的长按用例单独连续执行三次均通过，接在设置菜单测试后可复现侧栏未关闭。先运行上面的模拟器安装步骤，再让这两项在同一轮中执行，保留距右侧 9 点、屏高 65% 的原触点。

```sh
xcodebuild -project build/NativeMenuUITests.xcodeproj -scheme NativeMenuUITests \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -parallel-testing-enabled NO \
  -only-testing:NativeMenuUITests/MenuInteractions/testSettingsMenus \
  -only-testing:NativeMenuUITests/MenuInteractions/testSidebarCollapseClearsLongPressMenu test
```

诊断时，第一次触摸已命中 `sidebar-close-strip`，但只有按下事件。第二次按下和松开均送达，前一个未结束的触点仍留在点击识别器里。构建 9 在原生标题菜单活跃且侧栏完全展开时，由关闭区接收按下并取消该触点。常规关闭区仍走点击手势。回归同时检查菜单消失、侧栏收回和再打开时没有残留菜单。

`testConversationControlsAndContextMenu` 从 Chat 检查上下文入口，切换到 Agent 后通过 UIKit 菜单打开运行模式、网络权限和执行环境。

## 滚动对照

将上述 `FLUTTER_TARGET` 换成同目录的 `scroll_probe.dart`，安装并启动模拟器应用。用下面的命令读取应用临时目录内的 6 次采样。首轮用于预热，按相同方向和距离比较余下各轮。每组分别给出中位数与第 95 百分位，单位为毫秒。vsync 是 Flutter 帧起点间隔，raster 是 Flutter 引擎绘制耗时，build 是 Flutter 构建耗时。它们无法代表完整的系统合成耗时或真机刷新率。

```sh
data=$(xcrun simctl get_app_container "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile data)
grep SCROLL "$data/tmp/astrion-scroll.txt"
```

所有验收入口只用于测试。归档时明确指定 `FLUTTER_TARGET=lib/main.dart`，核查版本、签名和包内资源。
