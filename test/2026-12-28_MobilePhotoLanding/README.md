# 图片飞入与键盘时序

在 `mobile/` 执行 `flutter test --no-pub ../test/2026-12-28_MobilePhotoLanding/`。`landing_test.dart` 使用真实 `PhoneHome`、输入栏、选图与拍照组件，相册素材和相机来自合成数据，键盘使用可重复的输入序列。iOS 和 Android 各有 10 组，每 8 ms 记录图片中心和下沿，检查自动聚焦、前段缩放、移动方向、键盘避让、结束时刻与实际落点。

覆盖常规、128 ms 才收到目标、430 ms 的慢键盘、不弹软键盘、拍照、六行草稿、候选栏从 285 改成 330 点、键盘取消、230 ms 首帧延迟和 85 ms 快速升起。取消场景检查按时退出与最终落位，目标突然反转时允许相应变向。常规场景两张图片分别从目标的上方和下方靠近。输入栏自身另由 `MobileInput` 检查，禁止将预测高度写进真实键盘边距。

## 原生键盘采样

只在独立测试模拟器运行。按 [原生菜单测试](../2026-12-27_MobileNativeMenus/README.md) 构建 Debug 测试应用，`FLUTTER_TARGET` 指向本目录 `landing_probe.dart`，确保模拟器启用软件键盘。测试自动打开合成相册并选择两张图，只在模拟器临时目录中记录坐标、尺寸和时间。正式归档入口仍为 `lib/main.dart`。

从 `mobile/` 运行，最后一个参数是模拟器屏高，单位为点。

```sh
xcrun simctl launch --terminate-running-process "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile
data=$(xcrun simctl get_app_container "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile data)
sleep 10
python3 -B ../test/2026-12-28_MobilePhotoLanding/check_probe.py "$data/tmp/photo-landing.csv" 874
```

iPhone 17 Pro 模拟器，iOS 26.2，402 × 874 点，键盘 336 点。最后三轮使用开启键盘避让的版本。下排起点 y=669.33，上排起点 y=414.67，目标中心 y=406.5。

| 轮次 | 飞行采样帧 | 两图最大纵向反向位移 | 最大纵向终点误差 | 最小键盘间距 |
|---|---:|---:|---:|---:|
| 1 | 18 | 0 | 0 | 4 |
| 2 | 17 | 0 | 0 | 4 |
| 3 | 18 | 0 | 0 | 4 |

坐标以逻辑点计。前段中心仅在键盘即将盖住图片时允许提前上移。三轮均检测到当前高度与目标高度不同且前段图片正在缩小。数据来自 Debug 模拟器的布局与绘制坐标，不能代表真机刷新率、第三方输入法或真实相机表现。Android 的轨迹验证使用 Flutter 平台测试，未在安卓设备上实测。
