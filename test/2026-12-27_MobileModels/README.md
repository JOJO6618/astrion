# 手机端模型选择回归

在工作树的 `mobile` 目录运行（先安装 Flutter 依赖）。

```sh
flutter test --no-pub --reporter expanded ../test/2026-12-27_MobileModels/
```

- `fixture.dart` 提供本地模拟 Host 和凭据存储，关闭自动轮询。用例不读取真实聊天、账号或模型配置。
- `model_data_test.dart` 核对模型能力合并、隐藏模型、工作区隔离、设置保存回读、Chat 和 Agent 请求结构、Asta 模型选择及失败处理。
- `model_picker_test.dart` 覆盖提供商分组、过滤、重试、无障碍边界、键盘与横屏、开关位置和 Swarm 手势。下拉 49 点松手应取消，达到 50 点松手才切换。沿横轴拖动只调档。Swarm 开启后浮动选区染为浅蓝，测试用固定帧数推进。

## 生成模拟动态帧

在 macOS 的 `mobile` 目录运行。令 `MODEL_TEST_FONT` 指向本机支持中文的字体文件。使用独立临时目录，避免把截图纳入版本管理。

```sh
out="$(mktemp -d /private/tmp/astrion-models-XXXXXXXX)"
flutter test --no-pub --reporter expanded \
  --dart-define=MODEL_PROOF_DIR="$out" \
  --dart-define=MODEL_TEST_FONT="$MODEL_TEST_FONT" \
  ../test/2026-12-27_MobileModels/
```

画面使用 402 × 869 逻辑点，上下安全区分别为 54 和 34 点。下拉 30、45、60 点并松手，随后每隔 32 毫秒采样 18 帧。触感和实际刷新率需在设备上检查。
