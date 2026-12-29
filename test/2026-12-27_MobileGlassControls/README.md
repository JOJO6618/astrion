# iOS 玻璃控件和工具步骤

按 [原生菜单测试](../2026-12-27_MobileNativeMenus/README.md) 构建 menu_preview.dart，并重新运行 make_ui_tests.rb。它会将 GlassInteractions.swift 加入模拟器专用的 XCUITest 工程。测试使用独立的 iOS 26 模拟器，测试应用内的偏好和模型由本地样例提供。文件测试只打开和取消系统文件选择器。

在 mobile/ 下执行以下命令。先按原生菜单测试说明设置 SIMULATOR_ID。

```sh
xcodebuild -project build/NativeMenuUITests.xcodeproj -scheme NativeMenuUITests \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -parallel-testing-enabled NO \
  -only-testing:NativeMenuUITests/GlassInteractions test
flutter test --no-pub ../test/2026-12-27_MobileInteraction/interaction_test.dart
```

- 连续检查加号按下、菜单出现和消失，返回时按钮位置不变。底栏逐项点击后反向拖动，固定 Agent 会形成四个入口，长按可以取消固定。
- `testDockCentersAfterSettings` 核对进入设置前和完全返回后的三项中心位置。`testPhoneSwitches` 核对固定 Agent 后四项、取消固定后三项的中心位置。常规中心距为 81 点，窄屏按可用宽度均分并向下取整。交互式返回中间帧需单独观察，确认松手还原 UIKit 时图标和选区没有跳动。
- `testToolbarSheetTransitions` 交替从右上角打开上下文与模型面板。`testComposerModelAfterToolbarDismissal` 在距右边 10 点、屏幕高度 85% 处取消顶栏菜单，确认没有打开面板，再从输入栏打开模型并验证键盘消失。保留这个触点，它覆盖了输入栏玻璃上沿接收按下但丢失松手的情况。[时序和录屏分析](../2026-12-28_MobileMenuHandoff/README.md)使用同一测试工程。
- 模型面板入场后等待三个 `UISwitch` 出现。点选和横拖原生分段轨道，核对 Flutter 暴露的单个可调读屏值。切回默认推理后确认没有具体档位。下拉进入 Swarm 后确认默认推理没有被关闭，再用原生开关退出。设置页检查固定 Agent 的原生开关能驱动底栏。
- 展开工作过程、工具摘要和单个工具。核对脑、书本和终端 SVG，参数与结果左边缘和图标对齐。Flutter 用例另覆盖运行中折叠、空输出销毁和摘要无前置图标。
- 原生控件单元测试在同一 RunnerTests target 的 NativeMenuTests 中，检查原位按钮、选区位置、状态回写以及不重复触发操作。
