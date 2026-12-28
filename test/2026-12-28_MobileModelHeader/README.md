# iOS 模型选择器顶部操作栏

在 `mobile/` 下执行 `flutter test --no-pub ../test/2026-12-28_MobileModelHeader/`。横竖屏用例覆盖顶部与滑轨的顺序、搜索焦点、过滤、清空、关闭和进入管理模型。修订前两个尺寸均在顺序断言处失败。

## 模拟器合成验证

采用 [NativeMenus 的独立模拟器构建方法](../2026-12-27_MobileNativeMenus/README.md)，指定 iPhone 15 Pro Max、iOS 26.2，`FLUTTER_TARGET` 指向本目录 `header_probe.dart`。该入口使用合成数据，保留底页的原生材质和面板内的四个 UIKit 视图。用 `simctl` 启动应用后，等测试应用数据目录的 `tmp/model-header.txt` 从 `starting` 变为 `completed 4 8.0 402.0 414.0 78.0`。这六项依次表示动画状态、面板内原生视图数量与操作栏的左、上、宽、高。其他几何尺寸须重新核对采样区域。

在 `mobile/` 下运行以下命令，`SIMULATOR_ID` 为专用模拟器的 UDID。脚本使用 Pillow，分别检查浅色场景三个控件区域的深色像素，避免整排空白时仅凭 Flutter 组件存在误判通过。

```sh
xcrun simctl io "$SIMULATOR_ID" screenshot build/model-header.png
python3 -B ../test/2026-12-28_MobileModelHeader/check_header.py build/model-header.png
```

2026-12-28 的实测结果如下。原顺序为 0、0、0，修订后独立启动三次均为 4815、1074、456。三次顶部均与纯 Flutter 对照一致，面板下方区域均与原顺序启用四个原生控件时一致。此记录只覆盖上述模拟器的合成场景。
