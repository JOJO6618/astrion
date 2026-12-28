# 底部弹窗动画回归

Flutter 组件测试从 `mobile/` 运行 `flutter test --no-pub --concurrency=1 ../test/2026-12-28_MobileSheetMotion/`。用例检查初次布局、入场中控件是否存在、拖动关闭、取消、立即重开、减弱动态效果和整个导航器在入场途中销毁。

## 专用模拟器测量

用 [iOS 测试工程](../2026-12-27_MobileNativeMenus/README.md) 的模拟器编译命令，将 `FLUTTER_TARGET` 指向本仓库 `test/2026-12-27_MobileNavigationRecovery/sheet_probe.dart`。使用 Debug，不能把这个入口打进正式 IPA。安装到专用模拟器后执行以下命令。等报告末尾出现 `done` 再读数。

```sh
xcrun simctl launch --terminate-running-process "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile
root=$(xcrun simctl get_app_container "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile data)
cat "$root/tmp/astrion-sheet.txt"
```

场景通过真实消息中的本地文件引用胶囊打开来源面板，不访问网络或本机文件。依次测引用、通用短选项、上下文、模型和无平台控件的空白对照。每组分别在保留和暂时隐藏底页原生材质时运行两次。`mask=false` 代表通常界面，`mask=true` 只用于隔离瓶颈，未用于正式手机弹窗。工具等待文案与测量数据分开验证。

- `first` 是从调用打开方法到首次动画回调的毫秒数，`motion` 是动画值首次大于零的时间。`duration` 包含首次布局和滑入。`n` 为动画回调次数。
- `gap` 是相邻动画回调的间隔。`vsync`、`build`、`raster` 来自 Flutter 的 FrameTiming，包含入场前后的样本。三项值依次为中位数、P95 和最大值，单位均为毫秒。
- 本机模拟器以约 60 Hz 运行。每次动画只涵盖十余个间隔，单轮 P95 变化会很大。须区分冷启动和第二轮，不以动画回调计数推算真机显示帧率。正式设备的刷新率、键盘和 UIKit 材质最终合成需另验。

## 复现时的关键差异

构建 11 的通用面板与模型面板先布局再滑入，停稳后由 UIKit 接管控件。用户在真机上仍感到卡顿。构建 12 至 19 的模型选择器在整个转场中用 Flutter 绘制，停稳后的 `uiKit` 计数为零。

从构建 20 起，模型面板沿用 Flutter 入场，完成后才在控件区挂载可用的 UIKit 滑轨与开关。`uiKit` 在动画完成且停稳后统计该路由内的 `UiKitView`，数量随当前模型支持的档位、模式和搜索状态变化。其他通用面板仍应为零。底页原生控件不在计数范围，遍历也不计入滑入用时。

另从 `mobile/` 执行 `flutter test --no-pub ../test/2026-12-28_MobileFlutterSheets/`，核对长列表伸缩与滚动、横屏边界、模型顶部横条、Swarm 下拉和搜索键盘。真机验收需要同时观察首次和重复打开，以及面板停稳、下拉和关闭时的连续性。
