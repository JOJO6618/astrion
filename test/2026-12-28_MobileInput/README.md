# 手机输入栏回归

在 `mobile/` 执行 `flutter test --no-pub ../test/2026-12-28_MobileInput/`。`keyboard_test.dart` 覆盖键盘首帧延迟、草稿和收起。`viewport_test.dart` 使用录屏第二次开合中估算的键盘覆盖高度，另行注入假设的 Flutter 高度重置，检查空页面和历史末条消息。后者是故障注入，不代表真机内部上报值。

## iOS 交互

使用[独立测试模拟器](../2026-12-27_MobileNativeMenus/README.md)和合成数据。运行该目录的 `make_ui_tests.rb` 重新生成测试工程。使用 `menu_preview.dart` 入口运行 `-only-testing:NativeMenuUITests/ComposerEditing/testSelectAllAndEdit`，检查系统全选、短按、长按、剪切及粘贴。

将 `FLUTTER_TARGET` 改为本目录的 `keyboard_probe.dart`，编译并安装到测试模拟器，运行 `-only-testing:NativeMenuUITests/ComposerEditing/testKeyboardCycles`。该入口使用空白 Agent 页和一条运行中任务。仅测试入口记录坐标，正式应用没有采样文件。可在测试结束后读取变化帧。

```sh
app_data=$(xcrun simctl get_app_container "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile data)
cat "$app_data/tmp/input-geometry.csv"
```

各列依次为启动后毫秒数、Flutter 引擎上报高度、正文实际采用高度、输入栏下沿距屏幕底部距离、输入栏高度、工作区入口上沿 Y 坐标。分别检查键盘升起和收起期间的反向位移。模拟器不覆盖第三方输入法或真机刷新率。
