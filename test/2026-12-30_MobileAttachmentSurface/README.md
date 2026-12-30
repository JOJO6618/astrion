# iOS 原生附件菜单、键盘与相册

## 验收范围

iOS 的 `AttachmentPresenter` 在当前应用场景持有独立的 `AttachmentOverlay`。它只在本次附件操作期间可见，`AttachmentWindow` 是其根控制器，负责菜单、照片页和相机页。弹窗不调用 `makeKeyAndVisible()`，编辑焦点留给原来的应用窗口。iOS 26 使用系统玻璃材质，圆角外框沿用应用内连续展开动画。右上角的 `UIMenu` 独立处理。Android 保留 Flutter 选择器，两端共用 Dart 校验、附件草稿和发送。

- 选中文本框让系统键盘升起。记下加号下沿、键盘上沿的屏幕位置。点加号和点空白退出都应保留位置和焦点。重新打开后选照片、相机或文件，键盘才开始收回。选图后键盘随飞入重新升起。
- 上滑长对话，出现回到底部按钮后展开菜单。检查正文、圆形按钮与输入栏边界的模糊，检查左下圆角和退出过程。进入照片页后返回，连续四次。旧菜单文字保持自然尺寸，三列网格只改变可见区域。相机准备期间先显示操作区，首帧就绪后显示取景画面。
- 主菜单取消、返回、切换对话和迟到的异步回复都不得泄漏到下一轮。进入系统文稿选择后取消，菜单仍可用。测试设备上只操作专用预览应用，不改变系统权限。
- 单选、多选、撤选重排和追加选择都要检查飞入与输入栏交接。硬件相机另测前后镜头、闪光灯、拍照、重拍、确认、后台恢复。模拟器合成照片不能证明真实镜头和用户输入法的表现。

## Flutter 回归

在 `mobile/` 运行。`native_picker_test.dart` 用测试通道检查原生事务、取消、失败重试、跨页面失效和落点交接。Flutter 控件测试不能检查 UIKit 父子控制器归属，后者须用下面的原生操作回归。

```sh
dart analyze lib/attachments/native_picker.dart lib/attachments/picker.dart lib/attachments/flight.dart lib/ui/home.dart lib/ui/home_actions.dart lib/ui/composer.dart
dart analyze --packages=.dart_tool/package_config.json ../test/2026-12-30_MobileAttachmentSurface
flutter test --no-pub --concurrency=1 --reporter=expanded \
  ../test/2026-12-30_MobileAttachmentSurface \
  ../test/2026-12-28_MobileDockIndicator \
  ../test/2026-12-28_MobileDecisionCard \
  ../test/2026-12-28_MobileVisualContinuity \
  ../test/2026-12-27_MobileFrontend/home_test.dart \
  ../test/2026-12-27_MobileAttachments/ \
  ../test/2026-12-28_MobileAttachmentMotion/ \
  ../test/2026-12-28_MobileGalleryEdge/ \
  ../test/2026-12-28_MobilePhotoLanding/ \
  ../test/2026-12-29_MobileGalleryHandoff/ \
  ../test/2026-12-29_MobileGalleryTaskCard/ \
  ../test/2026-12-29_MobileAttachmentsAndPins/remote_test.dart \
  ../test/2026-12-28_MobileInput/ \
  ../test/2026-12-30_MobilePullKeyboard/
```

## 原生回归

使用专用的 iPhone 15 Pro Max 模拟器、iOS 26.2、Xcode 26.3、Flutter 3.35.7 Debug。`manual_preview.dart` 提供独立中文长对话，不连 Host。仅在模拟器 Debug 下编译 `SWIFT_ACTIVE_COMPILATION_CONDITIONS=DEBUG`，启动时传 `-AstrionPreviewPhotos`，Swift 生成 48 张测试图。安装前检查 `Runner.debug.dylib` 包含该标志，缺少时停止，不要打开真实相册。正式归档使用 `lib/main.dart`，不带此开关。

从仓库根目录开始，`SIMULATOR_ID` 必须指向专用模拟器。保留独立预览标识 `attachmentPreview56`，后缀是初版预览标识，不代表手机安装版本。下面命令从模拟器产物复制预览包，要求目标路径未被使用。

```sh
set -eu
: "${SIMULATOR_ID:?Specify the dedicated simulator}"
case_dir="$PWD/test/2026-12-30_MobileAttachmentSurface"
GEM_HOME=/opt/homebrew/opt/cocoapods/libexec /opt/homebrew/opt/ruby/bin/ruby "$case_dir/make_ui_tests.rb"
cd mobile
preview="$PWD/build/attachment-surface/preview-$(date +%Y%m%d-%H%M%S).app"
test ! -e "$preview"
mkdir -p build/attachment-surface
xcodebuild -jobs 2 -workspace ios/Runner.xcworkspace -scheme Runner \
  -configuration Debug -destination "platform=iOS Simulator,id=$SIMULATOR_ID" \
  -derivedDataPath "$PWD/build/ios-surface-sim" FLUTTER_TARGET="$case_dir/manual_preview.dart" \
  FLUTTER_BUILD_MODE=debug FLUTTER_APPLICATION_PATH="$PWD" \
  PACKAGE_CONFIG="$PWD/.dart_tool/package_config.json" SWIFT_ACTIVE_COMPILATION_CONDITIONS=DEBUG build
product="$PWD/build/ios-surface-sim/Build/Products/Debug-iphonesimulator/Runner.app"
test "$(plutil -extract DTPlatformName raw "$product/Info.plist")" = iphonesimulator
grep -aq AstrionPreviewPhotos "$product/Runner.debug.dylib"
cp -cR "$product" "$preview"
plutil -replace CFBundleIdentifier -string com.cyjai.astrion.mobile.attachmentPreview56 "$preview/Info.plist"
codesign --force --sign - "$preview"
xcrun simctl install "$SIMULATOR_ID" "$preview"
xcodebuild -jobs 2 -project build/AttachmentWindowTests.xcodeproj -scheme AttachmentWindowTests \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -derivedDataPath build/ios-attachment-ui \
  -parallel-testing-enabled NO test
```

`AttachmentInteractions.swift` 中的 `testExpansionAndReturn` 可单独通过 `-only-testing:AttachmentWindowTests/AttachmentInteractions/testExpansionAndReturn` 执行。它在 57 真机同类崩溃发生后，复现了点加号立即退出。键盘用例要求实际软件键盘存在。文件用例只取消系统文稿窗口，不选择文件。

`testRecordedKeyboardTransition` 和 `testRecordedSelectionFromRest` 在 430 × 932 点竖屏按真实坐标点击同一张合成图和添加按钮，分别测试键盘初始升起和收起。前一条路径能在 58 的控件树缺少 UIKit 按钮时复现输入栏挡住相册，后一条路径用来测量淡出。两项都要重新见到键盘和可移除的附件。

## 检测转场放大与淡出

在 XCUITest 开始前用 `xcrun simctl io "$SIMULATOR_ID" recordVideo --codec=h264 recording.mp4` 录制专用预览，操作完成后停止录制。从录像中选取由菜单进入照片网格的区间，包含动画过程和刚停稳的画面，避免只截取最终状态。`measure_grid.py` 需要 PyAV 和 NumPy。它在原始 1290 × 2796 画面中取两条内部列缝的亮度峰间距。左右外框在动画中本来就会变化，不能当作列宽。只测能同时辨认两条分隔线的帧。

```sh
python3 -B measure_grid.py ui56sample.mp4 19.10:19.55
python3 -B measure_grid.py --check recording.mp4 START:END
python3 -B measure_grid.py --fade resting58.mp4 16.46:16.85
python3 -B measure_grid.py --fade --check recording.mp4 START:END
```

将 `START:END` 换成实际录像中的起止秒数。淡出区间要包含完全可见的网格和完全露出的正文。程序在右上角未选图块内读取色度，归一到这两个端点，避开键盘和中列飞入的图片。至少要有三个可区分的中间值，并且不能明显回闪。此判据只适用于这里的合成相册和指定选图位置。

408 点宽度减两条 2 点列缝后每列 404 像素，列距为 410 像素。允许录屏压缩带来的 2 像素检测误差。每段至少要有 5 个有效采样，跨度至少 140 毫秒。

## 版本记录

- 50 和 51 在展开中曾出现缩略图覆盖率突然回退。52 至 54 的 Flutter 材质试验在长对话出现正文、回底圆盘或输入栏边界透出。55 保持平台玻璃外壳，模拟器 12 次展开、1,000 个采样和手动体验正常，真机仍有严重闪烁。旧纯色边缘专项未完成。
- 56 整体迁入 UIKit。用户确认 iPhone 上严重闪烁消失。124 项 Flutter 回归和当时两项 XCUITest 通过。用户仍能看到菜单拉伸和照片放大，录屏在 19.395 至 19.415 秒间测到列距从约 640 像素突变为 410 像素。单凭点击成功不足以判定动画正常。
- 57 固定网格和相机页尺寸并改变一级菜单的挂载方式。真机和模拟器都在 `AttachmentWindow.attach(to:)` 触发 UIKit 层级异常。子控制器挂在 Flutter 页面，视图却直接挂在 `UIWindow`。发生在进入相册或相机之前。该版不可作为可用基线。
- 58 调整为同一个 Flutter 控制器和父视图。用户可以进入相册。键盘收起后 Flutter 重排平台视图，输入栏、底栏覆盖二级面板并拦截了添加按钮。`coords58` 使用屏幕坐标复现。`resting58` 初始没有键盘，能添加照片，但在 16.46 至 16.85 秒内未测到淡出中间值。
- 59 使用独立窗口并保留原窗口的输入焦点。先放置飞入图片，再由 UIKit 将网格在原位淡出。用户真机反馈正常。Dart 静态分析、124 项 Flutter 测试、7 项原生交互测试通过，包含文件取消、单选、多选、重新打开、重复返回和两种键盘初态。
- 59 的 `ui59sample` 录屏在 11 次展开的 316 个有效采样中列距均为 410 像素。键盘初始升起和初始收起时的选图淡出分别测到 9 个和 7 个中间值。多图和长对话单图另外测到 6 个和 8 个。以下时间段仅用于复查本次录像，重录后按实际时间定位。

```sh
python3 -B measure_grid.py --check ui59sample.mp4 \
  13.39:13.89 18.55:19.06 23.56:24.05 28.54:29.06 43.70:44.25 58.69:59.25 \
  81.85:82.45 96.34:96.94 109.12:109.72 125.53:126.05 148.98:149.58
python3 -B measure_grid.py --check --fade ui59sample.mp4 \
  100.17:100.60 111.96:112.37 51.53:51.93 129.98:130.32
```
