# 手机端会话与交互回归

`interaction_test.dart` 使用真实的手机路由、消息投影和渲染控件。模型和对话输入为合成数据。常规运行只需在工作树的 `mobile/` 下执行。

```sh
flutter test --no-pub ../test/2026-12-27_MobileInteraction/interaction_test.dart
node tool/sync_web_icons.mjs --check
```

## 检查内容

- 多次进入 65 轮历史，核对首帧 Markdown、最终回复和隐藏来源。点击工作过程后，连续的两次读文件和一次执行命令合成一行，各工具仍能查看详情。
- 检查单工具入场、并行工具更新和文字轮换，运行中的摘要没有图标、步数和旋转标志。空白占位不打断摘要。出现正文后停止运行动画，任务完成后折叠。减弱动态效果时不启动滚动定时器和扫光。
- 检查多个工作区同名 ID、超长标题、右侧关闭区、右上角菜单起止和提示在键盘上方的位置。
- 模型面板验证提供商分组、下拉进入和退出 Swarm、滑动吸附、默认推理和高速模式。小屏、大字体和开关坐标在 [模型用例](../2026-12-27_MobileModels/README.md) 检查。
- 真实 API 联调单独按 [应用说明](../../mobile/README.md) 的命令运行。全程使用临时 Host、Relay、临时账号、回环 TLS 和本地模拟模型。

## 生成逐帧预览

在 macOS 安装 Python 的 OpenCV、NumPy 与 FFmpeg。令 `MOTION_FONT` 指向支持中文的本机字体，`REFERENCE` 指向第二段参考视频原件。原片规格为 592 × 1280，共 416 帧。使用新的空目录，避免混入旧帧。

```sh
frames="$(mktemp -d /private/tmp/astrion-mobile-review-XXXXXXXX)"
result="$(mktemp -d /private/tmp/astrion-review-XXXXXXXX)"
flutter test --no-pub --concurrency=1 \
  --dart-define=MOTION_DIR="$frames" --dart-define=MOTION_FONT="$MOTION_FONT" \
  ../test/2026-12-27_MobileInteraction/interaction_test.dart
python3 -B ../test/2026-12-27_MobileInteraction/preview.py "$frames" "$REFERENCE" "$result"
```

还可以附加 `--chrome "$UI" --tray "$ATT"`，分别指向[主界面与附件](../2026-12-27_MobileFrontend/README.md)逐帧目录。生成主界面时同一命令额外传入 `../test/2026-12-27_MobileSidebarPerformance/mobile_chrome_test.dart`，以包含 20 帧连续占位文字的检查。

画面通过 Flutter 测试绑定按每帧 33,333 微秒推进。离线 HTML 逐帧保留真实测试画面，可以单独加载本机录屏对照。视频在动作间停留方便查看。脚本仅读取参考片的时间与局部文字间距，输出中没有参考视频、原片截图或原片对话正文。测量值为用户末行和用时标签在指定范围内首个深色像素行的纵向间距。首帧回归按纵坐标 155 至 1089 比较渲染结果。两项均为局部校验，不代表全屏像素一致或真机性能。
