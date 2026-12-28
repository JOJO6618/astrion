# iOS 底栏停稳后的选区尺寸

构建 26 在系统第二次布局时把玻璃从 66 × 41 改回按钮尺寸。只恢复 `bounds` 会留下已提交的动画。最终宽高和中途画面都要检查。

在仓库根目录运行。使用专用的 `AstrionMobileTests` iOS 26 模拟器，尺寸为 402 × 874 点。先按[原生菜单测试](../2026-12-27_MobileNativeMenus/README.md)构建模拟器资源。需要本机 Xcode、CocoaPods 所带的 `xcodeproj` 和 Python 3。脚本复用[原生底栏实验](../2026-12-28_MobileNativeDockLab/run_probe.py)的编译和测试入口，只安装并移除本次生成的独立测试应用。

```sh
python3 -B test/2026-12-28_MobileDockSettlement/run_settlement.py --simulator "$SIMULATOR_ID"
```

场景使用实际 `NativeTabDock`、`LensBar`、图标和支持类，分开覆盖两种挂载顺序、明暗外观、三项的 81 点格距和四项的 77、81、64 点格距。每行依次点按 Asta、从 Asta 横拖至更多、点按回首页、长按首页再松手。按下时检查原生玻璃有放大和横移。每次以实际选择回调为起点，记录模型尺寸、呈现层、内部玻璃层和遮罩。检查 760–1800 毫秒间的每个样本，允许原生弹簧末段有 1 点以内的偏差。单次窗口采样少于 15 帧或间隔超过 140 毫秒会报告缺失。

默认保留 `mobile/build/dock-settlement-*/frames.csv`。可以通过 `--output` 指定新的 CSV 文件，通过 `--check` 复查已有采样。几何回归没有接入对话运行状态，实际折射观感由用户在手机上验收。
