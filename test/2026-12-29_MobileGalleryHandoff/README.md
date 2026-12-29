# 相册确认后飞入输入栏

在 `mobile/` 中执行 `flutter test --no-pub --concurrency=1 ../test/2026-12-29_MobileGalleryHandoff/ ../test/2026-12-28_MobilePhotoLanding/ ../test/2026-12-28_MobileGalleryEdge/`。

- `handoff_test.dart` 延迟原件读取，检查网格没有整页加载底色、源格保持挂载、相册淡出前输入栏玻璃继续暂停，淡出后恢复。另两项在 iOS、Android 目标平台的 Flutter 测试中，先打开键盘，选第 4 项，再追加第 5、2、1 项（从 0 开始）。注入目标高度 395 点、延迟 48 ms、持续 540 ms 的慢键盘。逐 16 ms 检查末段位移、400 ms 时的位置和最终缩略图中心。
- 构建 37 逻辑下三项均失败。原件读取覆盖了整个相册，飞入时已选格被移除。追加的第一张在连续两帧中心均为 (152.4, 412.0) 后，下一帧移动约 4.95 点。修改后三项通过，保留原来 20 项键盘轨迹测试。

## iOS 合成画面

`handoff_probe.dart` 只用合成色块，单张模拟 195 ms 读取，三张每张 103 ms。复用 `PhoneHome` 和实际系统键盘。测试专用模拟器为 `AstrionMobileTests`，iOS 26.2，402 × 874 点，关闭硬件键盘。仅在专用设备安装，以下命令会替换该模拟器中同一标识的应用。

从仓库根目录执行，使用新的录屏文件名。`measure.py` 对已存在的录屏只执行亮度读取。新录制前先核对专用探针标记，再检查每一批的原生材质状态和末帧误差。CSV 在模拟器应用的 `tmp/attachment-handoff.csv`，`glass=true` 表示暂停绘制。

```sh
simulator=${SIMULATOR_ID:?请先将 SIMULATOR_ID 设为已启动的专用测试模拟器 UDID}
cd mobile
xcodebuild -quiet -workspace ios/Runner.xcworkspace -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=$simulator" -derivedDataPath "$PWD/build/ios-sim" \
  FLUTTER_TARGET="$PWD/../test/2026-12-29_MobileGalleryHandoff/handoff_probe.dart" FLUTTER_BUILD_MODE=debug build
xcrun simctl install "$simulator" build/ios-sim/Build/Products/Debug-iphonesimulator/Runner.app
SIMULATOR_ID="$simulator" python3 -B ../test/2026-12-29_MobileGalleryHandoff/measure.py build/handoff-check.mp4
```

2026-12-29 取相册第二排左侧未选图，避开下方输入栏第一张附件的移动路径。原版两次起飞前亮度分别为 63 → 101 → 63 和 63 → 173 → 63。终版两次录制均维持 63 直到相册整页淡出，两个批次跟踪的第一张图末帧与真实目标中心误差都为 0 点。取样时间窗只适用于这一探针时序，慢机需按实际视频时间调整。多张交叉时上层图片会遮住下层图片，不能单凭色块外接矩形高度断定键盘遮挡。

模拟器修改前没有重现真机录屏中横贯输入栏宽度的白色矩形。真机仍需用相同输入法复核白带和过渡手感。探针数据不代表真机验收。

## 拍照交接

`camera_test.dart` 独立延迟快门返回、定格首帧和确认后的文件读取，另测解码失败和解码途中退出。旧逻辑在快门和读取阶段各出现一个大面积白色层，首帧未到时已经释放了取景画面并显示确认键。新逻辑在照片就绪前保留预览，确认和飞入使用相同的解码缓存键。`picker_test.dart` 的模拟相机为虚拟测试时钟提供可控首帧。

模拟器探针在两轮相册后追加拍照（CSV 批次 0）。`probe_camera.dart` 用同色取景画面和写入应用临时目录的 PNG，快门延迟 220 ms，确认读图延迟 580 ms。使用 Flutter 实际文件解码和系统键盘，不访问实体摄像头。2026-12-29 的 `handoff-camera.mp4` 中，10.8 至 12.7 秒的 132 帧参考亮度均为 63，延伸到 13.55 秒的 203 帧均可检测到目标色。拍照末帧中心误差 0.017 点。模拟器不覆盖镜头曝光、硬件闪光灯或真机第三方输入法。
