# 手机端附件选择器回归

先在 `mobile/` 目录安装 Flutter 依赖，然后从该目录运行测试。

```sh
flutter test --no-pub ../test/2026-12-27_MobileAttachments/
```

`picker_test.dart` 检查键盘和底栏切换后加号的位置、打断动画、受限相册权限、图片多选和大小限制、文件取消、拍照和重拍、切换镜头、闪光灯、相机断开与后台恢复。测试使用模拟平台接口。拍照画质、权限弹窗和系统选择器仍需在手机上确认。

`motion_test.dart` 使用应用的实际输入框、菜单、相册和相机控件。视口为 402 × 869 点，顶部和底部安全区为 54 和 34 点。测试以 60 Hz 驱动界面，按 30 Hz 取样。录屏参考值仅包含控件坐标和浮层上边缘的 53 个像素位置。运动中的边界受模糊和视频压缩影响，测试分别限制单帧偏差、平均绝对偏差与停止后的偏差。

在 macOS 上可额外导出逐帧画面。将 `ATTACHMENT_FONT` 设置为本机可用的中文字体文件路径。导出的消息、缩略图和相机背景均来自测试夹具。

```sh
proof_dir="$(mktemp -d /private/tmp/astrion-attachments-XXXXXXXX)"
flutter test --no-pub \
  --dart-define="ATTACHMENT_PROOF_DIR=$proof_dir" \
  --dart-define="ATTACHMENT_FONT=$ATTACHMENT_FONT" \
  ../test/2026-12-27_MobileAttachments/motion_test.dart
```

`$proof_dir` 会包含 83 张 592 × 1280 的 PNG、记录位置的 `geometry.json` 和记录上边缘偏差的 `comparison.json`。`back` 和 `return` 为返回菜单，`dismiss` 和 `collapse` 分别为从菜单和相册点空白直接收回加号。

1.1.1 起附件菜单对齐输入栏左边和底边，参考录屏中的菜单向右、向上各移动 6 逻辑点。原始上沿轨迹为 `referenceTop`，以加号和全屏面板为固定端点的校正轨迹为 `alignedTargetTop`，偏差按校正目标计算。
