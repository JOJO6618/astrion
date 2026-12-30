# Remote 首页与运行状态的静置功耗回归

验证三个问题。卡面是否还会采样背景？动画可见时是否仍会持续安排 Flutter 帧？真机上进程 CPU、唤醒次数和整机耗电率如何变化？

## 改动范围

- iOS、Android 的单卡、堆叠首卡和滚轮汇总卡共用 Flutter 实色卡面。保留主题底色、19 点圆角、投影、叠放、展开和滚动。相册遮挡只需继续处理输入栏等原生材质。顶栏、输入栏、底栏的玻璃设计不变。
- iOS 的 `RunningDot` 仅在圆点区域使用无交互的 `StatusPulse` 图层。中心圆和外圆同步呼吸，半程 0.9 秒。`IosCaptionLight` 从 Flutter 文字层取得字形蒙版，`CaptionLight` 用 `CAGradientLayer` 移动高光。摘要周期 1,450 ms，等待响应 2,400 ms。文字、语义和点击留在 Flutter。减弱动态效果、快照和视图离开窗口时检查停播与恢复。Android 沿用 Flutter 动画。
- 代码基线 `a44d0e68a`。模拟器使用 iPhone 15 Pro Max、iOS 26.2、Flutter 3.35.7、Xcode 26.3。真机使用 iOS 26.2.1。模拟器只验证帧调度和图层属性，手机使用 `lib/main.dart` 的 Release 归档。禁止用 `idle_probe.dart` 作为手机安装或发布入口。

## 回归入口

从仓库根目录运行。以下命令沿用本机的 Flutter 镜像缓存和已安装的 CocoaPods 依赖。

```sh
cd mobile
export LANG=en_US.UTF-8 LC_ALL=en_US.UTF-8
export PUB_HOSTED_URL=https://pub.flutter-io.cn
flutter pub get --offline
(cd ios && pod install --deployment)
flutter test --no-pub --concurrency=2 \
  ../test/2026-12-29_MobileWelcomePulse/ \
  ../test/2026-12-29_MobileWelcomeTasks/ \
  ../test/2026-12-29_MobileWelcomeWheel/ \
  ../test/2026-12-29_MobileGalleryTaskCard/ \
  ../test/2026-12-27_MobileInteraction/ \
  ../test/2026-12-28_MobileInteractionPolish/
```

实际还运行了 55 个移动端测试目录。492 项通过，9 项跳过，0 失败。跳过项包括需要隔离 Relay 和指定视频样本的联调。涉及的 Dart 文件及测试分析通过，`dart analyze lib` 另有 21 条其他文件的 info 提示。

### 原生 XCTest

继续在 `mobile/` 下操作。`SIMULATOR_ID` 指向已启动的专用测试模拟器，保持系统减弱动态效果关闭，使用合成数据。测试宿主会安装到指定模拟器。

```sh
case_dir="$(dirname "$PWD")/test/2026-12-30_MobileIdlePower"
work="$PWD/build/idle-motion"
xcodebuild -jobs 4 -workspace ios/Runner.xcworkspace \
  -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=${SIMULATOR_ID:?请选择专用模拟器}" \
  -derivedDataPath "$work/derived" \
  FLUTTER_TARGET="$case_dir/idle_probe.dart" \
  FLUTTER_BUILD_MODE=debug FLUTTER_APPLICATION_PATH="$PWD" \
  PACKAGE_CONFIG="$PWD/.dart_tool/package_config.json" \
  SWIFT_ACTIVE_COMPILATION_CONDITIONS=DEBUG \
  -parallel-testing-enabled NO \
  -only-testing:RunnerTests/StatusMotionTests test
```

[StatusMotionTests.swift](StatusMotionTests.swift) 三项均通过。

| 用例 | 核对内容 |
|---|---|
| `testPresentationMovesWithoutDisplayLink` | 读取 `presentation()`，外圆缩放变化超过 0.08，扫光横向位置变化超过 40 点，排除误停动画 |
| `testPulseHasNoMaterialAndStopsOnDetach` | 无玻璃子视图、不拦截触摸、单双圆尺寸和往返周期正确、移出窗口停播、挂回恢复 |
| `testCaptionMaskLifetimeAndTiming` | 遮罩交接、尺寸改变时的扫光终点、周期和窗口生命周期 |

### 独立帧计数

[探针](idle_probe.dart) 使用 `addPersistentFrameCallback` 计数，回调本身不请求新帧。每个场景等待 1.6 秒，再统计 2.4 秒。合成任务数依次为 1、3、6。对照组持续播放 Flutter 循环进度条，防止把未运行的探针当成零帧。

继续使用上面的目录和模拟器变量。独立探针仅安装到专用模拟器，复制产物后再修改副本的应用标识，避免覆盖正式 Remote。使用新的临时目录，保留前次结果。

```sh
xcodebuild -jobs 4 -workspace ios/Runner.xcworkspace \
  -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=${SIMULATOR_ID:?请选择专用模拟器}" \
  -derivedDataPath "$work/derived" \
  FLUTTER_TARGET="$case_dir/idle_probe.dart" FLUTTER_BUILD_MODE=debug \
  FLUTTER_APPLICATION_PATH="$PWD" PACKAGE_CONFIG="$PWD/.dart_tool/package_config.json" \
  SWIFT_ACTIVE_COMPILATION_CONDITIONS=DEBUG CODE_SIGNING_ALLOWED=NO build
probe_dir="$(mktemp -d "$work/probe.XXXXXX")"
app="$probe_dir/Runner.app"
bundle="com.cyjai.astrion.idleprobe.$(basename "$probe_dir" | tr . -)"
ditto "$work/derived/Build/Products/Debug-iphonesimulator/Runner.app" "$app"
plutil -replace CFBundleIdentifier -string "$bundle" "$app/Info.plist"
codesign --force --sign - "$app"
xcrun simctl install "$SIMULATOR_ID" "$app"
xcrun simctl launch "$SIMULATOR_ID" "$bundle"
container="$(xcrun simctl get_app_container "$SIMULATOR_ID" "$bundle" data)"
```

等约 50 秒，检查 `"$container/tmp/idle-motion.json"` 中 `results` 包含全部 12 项、末项为 `complete`、`errors` 为空。还需核对正常动效时有 `pulse` 或 `sweep`，文字扫光有非空 `maskBytes`。基线对照用 `git archive a44d0e68a` 单独导出 `mobile/` 和 `test/2026-12-27_MobileFrontend/scene.dart`，在相同相对路径放入本次 Dart 探针，使用独立构建目录。旧版没有新原生 XCTest。

| 场景 | 基线帧数 | 构建 62 源码首次 | 同源码重测 |
|---|---:|---:|---:|
| 循环进度条 `control` | 144 | 144 | 144 |
| 单任务卡 `single` | 145 | 10 | 0 |
| 多任务堆叠 `stack` | 144 | 0 | 0 |
| 滚轮收起 `wheel` | 143 | 0 | 0 |
| 思考 `thinking` | 144 | 0 | 0 |
| 工具 `tool` | 145 | 0 | 0 |
| 长标题替换 `replacement` | 144 | 0 | 0 |
| 等待响应 `waiting` | 145 | 0 | 0 |
| 减弱动态效果 `reduced` | 0 | 0 | 0 |
| 侧栏快照模拟 `capture` | 145 | 0 | 0 |
| 恢复扫光 `resume` | 144 | 0 | 0 |
| 已完成 `complete` | 0 | 0 | 0 |

首次单卡仍有 10 次回调，原因未独立定位。关注的是停稳后是否仍持续逐帧绘制。计数为 0 时 Core Animation 仍可独立播放。工作树 `mobile/build/idle-motion/` 下的 `base/reference.json`、`result-2.json` 和 `result-repeat.json` 对应上表三列，`test-native-1.log`、`all-tests.log` 为测试记录。

## iPhone 真机复测

使用无线 Instruments Power Profiler 和 Activity Monitor 附加到目标应用，断开充电，核对前台状态、亮度和系统热状态。每段 60 秒，预设取 `[25, 55)` 秒。旧版首页按减弱、正常、减弱的顺序，新版按正常、减弱、正常、运行中对话的顺序。CPU 按进程累计 CPU 时间增量除以真实时长计算，单核为 100%。按采样堆栈核对是否持续出现 Flutter 光栅化、平台视图合成、Metal 提交，同一样本只计一次。

- 构建 59 正常动效首页 CPU 为 63.15%，空闲唤醒 242.70 次/秒。构建 62 正常动效首页两段为 0.37% 和 0.33%，平均唤醒 0.87 次/秒。中间减弱动效为 0.32%。
- 构建 62 打开运行中对话的预设 30 秒 CPU 为 6.83%。前 5 秒 33.02%，扫光接手后 25 秒 1.59%。后段未命中上述三类绘制栈。保留完整窗口，不能只汇报低负载时段。
- 正常动效首页短时整机估算耗电率从每小时 21.01 个电量百分点降到 8.05。旧版亮度 59%、热状态 Nominal，新版亮度 53%、热状态 Serious 至 Fair。结果无法推算长期续航、应用独占耗电或外壳温度。未对 Android 做真机采样。
- 构建 62 工作树留存 `output/remote-power-62/Remote-iPhone-62.md`、`comparison.csv`、`segments.csv` 和 `timeline.csv`。原始 Instruments 记录含本机设备信息，留在本地。

## 调研依据

Flutter 的 [#174388](https://github.com/flutter/flutter/issues/174388) 记录了 iOS 上带背景模糊的高负载案例，维护者建议追踪持续触发绘制的动画。该案例使用 Flutter `BackdropFilter`，与这里的 UIKit 玻璃存在差异。另见[循环指示器开销 #31865](https://github.com/flutter/flutter/issues/31865) 和[局部重绘讨论 #138490](https://github.com/flutter/flutter/issues/138490)。这些案例用于选择排查方向，各项数据以本机实测为准。

图层实现参考 [Apple Core Animation](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/CoreAnimation_guide/CoreAnimationBasics/CoreAnimationBasics.html) 与 [Shimmer 的蒙版思路](https://github.com/facebookarchive/Shimmer)，没有引入第三方实现。功耗口径见 [Apple Power Profiler](https://developer.apple.com/documentation/xcode/measuring-your-app-s-power-use-with-power-profiler)。
