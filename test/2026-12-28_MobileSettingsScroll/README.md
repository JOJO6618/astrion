# iOS 设置列表滚动

构建 36 之后的本地改动。设置首页在滚动时复用列表绘制结果。iOS 设置页跟随层用当帧变换计算开关与正文视口的交集，完全离屏才跳过原生合成。开关实例继续挂载，部分可见时仍由原有裁切和手势机制处理。

## 复测

在 `mobile/` 运行。选专用且已启动的 iPhone 15 Pro Max 模拟器和本项目的 Debug 模拟器应用。脚本在 `build/` 创建测试副本，用合成场景替换 Dart 入口并对副本临时签名。它会覆盖指定模拟器中同标识的应用，不能用于日常设备。需要比较不同源码时可用 `PROBE_PACKAGES` 指向隔离副本的包配置。

```sh
flutter test --no-pub ../test/2026-12-28_MobileSettingsScroll/scroll_test.dart
bash ../test/2026-12-28_MobileSettingsScroll/run_probe.sh "$SIMULATOR_UDID" "$SIMULATOR_APP"
```

每个区段先单独计数 10 次滚动经过的文字绘制，再关闭计数，测量两段各 900 ms 的线性滚动。`uiUs` 与 `rasterUs` 为中位数和第 95 百分位，单位为微秒。长间隔取相邻 Flutter 帧的 vsync 起点之差超过 25 ms。探针检查返回列表顶部时 5 个 UIKit 视图仍为原实例。`MobileSettingsSheet/composite_probe.dart` 和 `check_composite.py` 另查回到顶部后的实际合成内容。

## 2026-12-28 本地记录

iOS 26.2，iPhone 15 Pro Max 模拟器，Debug，挂载 PhoneHome 和合成对话。两份隔离源码只差 `ui/library.dart` 和 `ui/phone_switch.dart`，先测修改后，再测修改前。每个区段重复两次。

| 指标 | 修改前 | 修改后 |
| --- | --- | --- |
| 底部超过 25 ms 的间隔次数 | 25、23 | 0、0 |
| 底部第 95 百分位间隔 | 40.31、50.00 ms | 16.67、16.67 ms |
| 顶部超过 25 ms 的间隔次数 | 0、0 | 1、0 |
| 每 10 帧文字重绘次数 | 150 | 0 |

另在空白底页单独对照。原始底部两轮长间隔 13、17 次，只停用原生开关合成时均为 0。保留可见原生开关，仅跳过离屏开关合成时也均为 0，此时每 10 帧仍重绘文字 150 次。加入独立重绘边界后为 0。结论限于模拟器上复现的列表底部问题，顶部没有复现持续掉帧。真机高刷新率、惯性和手指拖动体验需独立验收。
