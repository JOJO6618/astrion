# 手机底部面板入场

用户实测指向滑入瞬间，收起和手拖保持顺畅。旧的 `sheet_probe.dart` 记录总时长和相邻回调的时间间隔。这里另外记录 Flutter 每帧布局结束后面板顶边在屏幕上的位置，检验第一次移动及中间最大单步。两种指标独立。模拟器 Debug 的渲染结果和物理屏幕实际呈现仍有区别。

## 组件回归

在 `mobile/` 下执行 `flutter test --no-pub --concurrency=1 ../test/2026-12-28_MobileSheetEntry/`。覆盖模拟的 60 Hz 与 120 Hz 时间步、首次 105 毫秒延迟、入场中断、系统挂起、输入栏草稿、搜索键盘和返回。检测屏幕位置可在 Flutter 调整默认 `Easing.legacyDecelerate` 时发现进度映射变化。`MobileSheetMotion` 另检验控制器归属、销毁、减弱动态效果及整棵面板内不创建 UIKit 视图。

## 模拟器采样

沿用 [iOS 独立测试工程](../2026-12-27_MobileNativeMenus/README.md) 的构建及安装方法。仅在专用模拟器运行下列入口，均使用合成对话，无需联网。正式签名包使用 `lib/main.dart`。

1. `FLUTTER_TARGET` 先指向这个目录的 `entry_probe.dart`。安装后执行 `xcrun simctl launch --terminate-running-process "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile`。会自动运行四组，每组依次打开来源、短选项、上下文、模型和已获得输入焦点的模型入口。第 2 组（编号从 0 起）暂时隐藏底页 UIKit 视图，单列为诊断对照。最后会写入 `done`。
2. 用 `xcrun simctl get_app_container "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile data` 定位测试应用目录，读取其中的 `tmp/entry-frame.txt`。每次启动会新建这份报告，下一次测量前先保存。
3. `FLUTTER_TARGET` 改为 `menu_probe.dart`，重新构建并安装。在原生交互工程执行 `-only-testing:NativeMenuUITests/GlassInteractions/testToolbarSheetTransitions`。实际从顶栏菜单依次打开上下文、模型、上下文、模型，点击外部收起。结果路径同上，另记录菜单打开、将收起、收起完成的时间。测试端只观察三种方法名及时间，不记录菜单参数。

## 读数

- `firstPct` 为第一帧已经越过屏幕下沿 0.5 点时，面板露出的距离占最终行程的百分比。`maxIn`、`maxOut` 为进、退场时相邻帧的最大位移占比，包括从边缘出发与回到边缘。`firstMs` 和 `entered` 从 Flutter 路由推入起计，不含用户打开菜单和选择条目的时间。
- `in` 和 `out` 的各帧包含调用后毫秒数、相对首帧的 vsync 毫秒数、路由进度百分比、顶边越过屏幕下沿的距离、面板高度和键盘高度。几何读数单位为逻辑像素。读数存入内存，关闭后才写文件。
- 消除过大的位移跳变可能延长遇到慢帧时的展开时间。回归应同时检查位移、总耗时、手势中断及退出。不可用这些读数推算真实 iPhone 显示帧率。
