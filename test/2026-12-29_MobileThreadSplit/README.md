# iOS 独立 UI 线程对照，1.1.7 构建 49

构建 48 在真机上仍有明显掉帧。构建 49 在 Flutter 3.35.7 的 `ios/Runner/Info.plist` 里将 `FLTEnableMergedPlatformUIThread` 设为布尔值 `false`，保留高刷配置、原生开关、推理滑轨和菜单首帧回执。实验线索来自 [Flutter #190815](https://github.com/flutter/flutter/issues/190815)。[Flutter 3.38](https://docs.flutter.dev/release/release-notes/release-notes-3.38.0) 移除了该开关，升级前删除配置并重新验证动画和插件。

## 实测方法

仅在专用的 `AstrionMobileTests` 模拟器运行。Xcode 26.3，iPhone 17 Pro，iOS 26.2，Debug。`thread_probe.dart` 复用模型面板测试入口，从 Dart 主 isolate 调用 `pthread_main_np()`，分别记录启动、帧结束和 500 ms 定时器的线程身份。1 表示在系统主线程上，0 表示在其他线程上。正式 Release 使用 `lib/main.dart`，不携带此探针。

从仓库根目录执行。需要先按[模型面板测试](../2026-12-29_MobileModelLayers/README.md)准备 `NativeMenuUITests` 的 `ui-overlap` 构建目录。以下示例用于空的实验目录，已有样本时请保留原件并改用新的样本名。

```bash
set -eu
export SIMULATOR_ID='<AstrionMobileTests 的模拟器 ID>'
root="$PWD/mobile/build/thread-split49"
derived="$PWD/mobile/build/model-layers/derived"
target="$PWD/test/2026-12-29_MobileThreadSplit/thread_probe.dart"
(cd mobile && xcodebuild -workspace ios/Runner.xcworkspace -scheme Runner \
  -configuration Debug -destination "platform=iOS Simulator,id=$SIMULATOR_ID" \
  -derivedDataPath "$derived" FLUTTER_TARGET="$target" FLUTTER_BUILD_MODE=debug \
  FLUTTER_BUILD_NAME=1.1.7 FLUTTER_BUILD_NUMBER=49 build)
app="$derived/Build/Products/Debug-iphonesimulator/Runner.app"
test "$(plutil -extract FLTEnableMergedPlatformUIThread raw "$app/Info.plist")" = false
mkdir -p "$root"
mkdir "$root/merged" "$root/split"
for variant in merged split; do ditto "$app" "$root/$variant/Runner.app"; done
plutil -remove FLTEnableMergedPlatformUIThread "$root/merged/Runner.app/Info.plist"
codesign --force --sign - "$root/merged/Runner.app"
kernel=Runner.app/Frameworks/App.framework/flutter_assets/kernel_blob.bin
cmp "$root/merged/$kernel" "$root/split/$kernel"
failed=0
for sample in merged1 split1 split2 merged2; do
  bash test/2026-12-29_MobileThreadSplit/compare.sh "$sample" || failed=1
done
exit "$failed"
```

模拟器应用数据目录的 `tmp/thread-split.txt` 由脚本在启动前重置。每组从顶栏依次打开上下文、模型、上下文、模型。原始线程采样及分析日志在 `mobile/build/thread-split49/<样本名>/`，事件、XCUITest 日志与录屏在 `mobile/build/model-layers/thread49-<样本名>/`。两份模拟器包的 Dart kernel 逐字节一致。下表保留严格检查失败的原始样本。

## 2026-12-29 交叉测试

| 顺序 | 三次主线程采样 | 菜单开始收回至首次布局移动，毫秒 | 每次打开时录屏中最大的相邻帧位移，占总行程百分比 |
| --- | --- | --- | --- |
| merged1 | 1 / 1 / 1 | 30.8、29.6、32.7、52.1 | 20.1、14.8、11.2、20.5 |
| split1 | 0 / 0 / 0 | −1.5、30.9、14.4、9.4 | 19.7、48.1、17.8、10.6 |
| split2 | 0 / 0 / 0 | 17.3、20.3、15.8、13.2 | 19.0、19.7、19.7、17.8 |
| merged2 | 1 / 1 / 1 | 52.0、40.1、28.1、47.9 | 19.3、19.7、19.7、44.3 |

每组配置各 8 次，4 次模型和 4 次上下文。Flutter 路由入栈至首次布局移动的中位数从 169.85 ms 降至 67.85 ms，菜单开始收回至首次布局移动的中位数从 36.4 ms 降至 15.1 ms。录屏最大相邻帧位移的中位数为 19.70% 和 19.35%，两组都有超过 40% 的跳步。模拟器数据支持更早起动，不能认定真机动画已有稳定改善。

`split1` 首次打开上下文时，Flutter 测得布局首次移动比 UIKit 的 `closing` 时间早约 1.5 ms，未满足 `measure.py handoff` 的 `closing <= first`。首轮脚本在此退出，保留失败日志和阈值，后两轮独立继续。布局时间由 Dart 采样回推，UIKit 回调与实际屏幕呈现也有差别。四组 XCUITest 都完成了四次开关操作。模拟器录屏可能漏帧，不能据此换算真机 FPS。真机版按用户要求同时包含其他手机端改动，无法单靠 48 和 49 的手感比较归因。

## 最新源码复核

重新构建独立线程模拟器包，在 iPhone 15 Pro Max 模拟器用 `sample.sh` 的 `locked` 和 `editable` 两种状态复核。默认推理文字分别占 43 和 44 像素行，高速模式均为 44 行。两次 `stable=true`，动画中原生控件身份保持，Flutter 替代控件数为零。

- `dart analyze lib` 无 error 或 warning，21 条 info。Flutter 专项 129 项通过，普通运行跳过的订阅额度用例在回环独立 Host 和 Relay 下补测通过，共 130 项。涵盖附件封面、同步时的方形图片占位、置顶、Chat 可见性、对话末尾上拖新建、设置和模型等。
- 独立线程模拟器上的 `testModelControls` 与 `testComposerModelAfterToolbarDismissal` 通过，含原生开关、滑轨、菜单外取消、键盘与输入栏直达。`lib/main.dart` 单独编译，iPhone 15 Pro Max 模拟器冷启动 12 秒后进程存活，已显示连接页，未观察到插件或启动异常。
- 编译并行期间，`testSettingsFromToolbarAndSidebar` 和 `testAlternatingSheets` 曾在 6 秒内找不到「在底部固定 Agent」开关。失败录屏末帧可见开关，重新采样未见主线程持续阻塞。同一份最新模拟器包改回合并线程也有一次失败，该次系统控件树包含文字和关闭键，缺少开关。保留原检查时限，给交替测试失败分支增加了控件树输出。独立线程下交替打开设置、模型各两次复测通过。编译结束后顶栏、侧栏、顶栏三次进入设置、操作开关、滚动与退出复测通过。失败原因未确定，不能据此排除偶发问题。
- 正式归档从工作树直接编译，覆盖未提交和未跟踪的手机源码。`mobile/build/thread-split49/inputs.sha256` 记录 `lib`、资源、Runner、工程文件、依赖声明和锁文件共 3,355 项，签名归档后重新枚举和计算，未出现差异。真机只校验导出包并安装回读，不运行模拟器诊断程序。

## 构建 49 真机反馈与采样边界

用户在 iPhone 15 Pro Max 确认，只有从右上角菜单展开面板掉帧，其他入口打开和各入口关闭均正常。关闭合并线程未解决问题。2026-12-29 在 macOS 15.6.1、Xcode 26.3（17C529）上，`Animation Hitches` 采集器在启动时因 `+[SignpostCAInstrumentationProcessor hitchesAllowlistFilterForPlatform:]: unrecognized selector` 异常退出。发生异常的是采集工具。随后仅对当前应用进程使用 `Time Profiler`，45 秒共取得 8 个 CPU 样本，时间位于 2.699–3.804 秒，能看到 `io.flutter.1.ui`。这段记录不能识别面板过渡，不能推断掉帧来源或帧率。

## 同一模型面板的双入口对照

`home_actions.dart` 的菜单选项和 `home.dart` 的输入栏均调用 `_openModel()`。在专用 `AstrionMobileTests` 模拟器安装同一份 `thread_probe.dart` 调试包，准备 `ToolbarOnly.xcodeproj`。空输入栏失焦会隐藏模型名，第一次尝试因此未进入面板，未计入数据。测试在合成对话输入一段不发送的草稿，收起键盘，按菜单、直开、直开、菜单的顺序测试，重启后倒换入口。每次都验收原生滑轨可点击、关闭键和滑轨退出。录制时不同时解码，结束后以 `entries.py` 核查日志中的入口、面板高度和键盘高度，复用 `measure.py` 的原始顶边算法。

```bash
# 仓库根目录，SIMULATOR_ID 使用专用模拟器，样本目录名不能重复。
bash test/2026-12-29_MobileThreadSplit/entries.sh sample-01
python3 -B test/2026-12-29_MobileThreadSplit/entries.py mobile/build/thread-split49/sample-01
```


### 构建 49 同版双入口结果

两个模拟器副本的 Dart kernel 一致。每次入场高度 530 点，所有入场采样的键盘高度均为 0，16 次开关通过。数值是每次入场相邻画面最大向上位移除以停稳高度，按实际打开顺序列出。原始数据在 `mobile/build/thread-split49/{draft49,draftMerged49}/{Menu,Composer}/`。

| iOS 线程 | 打开位置 | Flutter 布局最大步长中位数 | 四次录屏最大步长 | 录屏中位数 |
| --- | --- | --- | --- | --- |
| 独立 | 右上角 | 9.9% | 17.8%、17.8%、16.3%、17.8% | 17.8% |
| 独立 | 输入栏 | 9.9% | 9.9%、9.9%、9.9%、9.9% | 9.9% |
| 合并 | 右上角 | 9.9% | 19.3%、16.7%、19.3%、10.2% | 18.0% |
| 合并 | 输入栏 | 9.9% | 10.0%、10.0%、10.3%、12.6% | 10.1% |

同一面板的布局采样近似，最终录屏按入口出现差异。优先检查从 `NativeMenuButton.openSheet` 到 UIKit 收回菜单时的绘制与显示调度。`endOfFrame` 只能说明 Flutter 帧结束，不保证 iOS 已把该帧显示到屏幕。录屏本身也可能丢帧，不能用这些数字推算真机帧率或断言具体瓶颈。对照未改变正式应用。
