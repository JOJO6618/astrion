# Astrion Remote 手机前端验证

用例针对 [Flutter 手机界面](../../mobile/README.md) 和 [移动端设计规范](../../mobile/DESIGN.md)。常规运行不需要原录屏、用户账号或照片库。测试时在仓库根目录执行。

```sh
(cd mobile && flutter test --no-pub -r expanded ../test/2026-12-27_MobileFrontend/home_test.dart)
```

- `home_test.dart` 使用真实的输入框、消息、任务审批、历史、搜索与附件入口，注入合成会话和键盘高度。逐帧检查双行扩展时的底边与高度、发送完成后消息唯一性、流式增量和停止、草稿保留及滚动锚定。另覆盖窄屏、深色和减弱动态效果。
- `RunnerTests.swift` 由 iOS 的 RunnerTests 目标引用。它检查临时钥匙串项读写和删除、包内 Flutter 资源、后台刷新注册、原生玻璃类型以及渐变蒙版方向与尺寸。运行方法见[手机工程](../../mobile/README.md)。
- `simulator_preview.dart` 是模拟器的离线验收入口。iOS 使用[原生菜单测试](../2026-12-27_MobileNativeMenus/README.md)里的合成界面并由 XCUITest 实际点按。正式包使用 `lib/main.dart`。
- 网络和离线重启验证见[会话测试](../2026-12-27_MobileConversations/README.md)，相册、拍摄和权限替身见[附件测试](../2026-12-27_MobileAttachments/README.md)。

## 复现逐帧对照

以下步骤在 macOS 上运行。准备 Flutter 依赖、FFmpeg、Python 3、NumPy 和 OpenCV。将 `CJK_FONT` 指向本机中文字体文件，将 `REFERENCE_VIDEO` 指向此次提供的 592 × 1280、约 72.733 秒的原片。录屏时间与裁剪位置仅适用于这份参考。测试另用本机 `/System/Library/Fonts/SFNSMono.ttf`。使用新的临时目录，避免旧帧混入。

```sh
UI=$(mktemp -d /private/tmp/astrion-mobile-XXXXXXXX)
ATT=$(mktemp -d /private/tmp/astrion-attachments-XXXXXXXX)
SUITE=test/2026-12-27_MobileFrontend

(cd mobile && flutter test --no-pub --dart-define="MOTION_DIR=$UI" \
  --dart-define="MOTION_FONT=$CJK_FONT" "../$SUITE/home_test.dart")
(cd mobile && flutter test --no-pub --dart-define="ATTACHMENT_PROOF_DIR=$ATT" \
  --dart-define="ATTACHMENT_FONT=$CJK_FONT" ../test/2026-12-27_MobileAttachments/motion_test.dart)

python3 -B "$SUITE/measure_motion.py" "$REFERENCE_VIDEO" "$UI" "$UI/metrics.json"
python3 -B "$SUITE/preview.py" "$UI" "$ATT" "$UI/Motion.mp4"
python3 -B "$SUITE/review.py" "$UI" "$ATT" "$UI/逐帧验收.html"
```

预览视频由合成交互的渲染帧串接而成，部分段落在末帧停留，便于观察。HTML 文件可离线打开，通过左右方向键或滑块逐帧查看。浏览器内手动选择原录屏后，有参考时间的帧可并排对照。生成器不拷贝或嵌入原片，页面也不向外发请求。

## 读数

普通视口为 402 × 869.18 逻辑像素，按参考片宽度光栅化到 592 × 1280。窄屏样例单列。UI 时序以约 33.33 ms 为步长。原片由 FFmpeg 按每段起始时间解码，浏览器的视频定位受关键帧和时间精度影响，逐帧数值以 JSON 为准。

- `metrics.json` 记录加号及历史标题的左上角、发送文字深色像素中位位置和停稳后气泡四条边。不可可靠识别的帧保留时间与空值，不计入误差。
- `geometry.json` 记录附件各帧的边界和入口位置。对应的 `comparison.json` 使用测试中按原片标注的面板上沿做比较。偏差为渲染位置减去参考位置，平均值与最大值按绝对误差计算。
- 局部坐标无法代表全屏相似度。键盘区域预留给系统输入法，渲染不含真实键盘。相机与相册使用模拟内容。真机输入法、相机、授权、低功耗刷新与锁屏通知需要在设备上验证。
