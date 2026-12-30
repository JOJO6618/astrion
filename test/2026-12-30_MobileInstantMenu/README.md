# iOS 右上角菜单即时消失

用户在构建 48、49 真机上确认，仅右上角选中面板后升起时掉帧。构建 50 保留 49 的独立 UI 线程、原生开关、滑轨、底部面板曲线和输入栏直开路径。iOS 16 及以上只在 `NativeToolbar.sheetActions` 的选中路径上无动画关闭当前菜单，`willEndFor` 完成后释放本次展示，再执行一次动作。窗口、按钮、作用域变化或明确取消会令动作失效。点外部取消仍走系统收回动画。更早的系统仍由 UIKit 负责关闭。

## 复测

从仓库根目录运行。使用 [模型面板测试](../2026-12-29_MobileModelLayers/README.md) 的两个独立 UI 测试工程，以及[线程实验](../2026-12-29_MobileThreadSplit/README.md)的 `thread_probe.dart` 模拟器入口，保留正式 plist，不切换线程配置。`SIMULATOR_ID` 指向启动的 `AstrionMobileTests`。每次使用新的样本名。正式归档只用 `lib/main.dart`。

```bash
set -eu
export UI_DERIVED="$PWD/mobile/build/model-layers/ui-overlap"
suite=test/2026-12-29_MobileModelLayers
pair=test/2026-12-29_MobileThreadSplit
check=test/2026-12-30_MobileInstantMenu/check.py
sample=instant-new
root=mobile/build/thread-split49/$sample
bash "$pair/entries.sh" "$sample"
for mode in cancel settings toolbar; do
  bash "$suite/sample.sh" "$sample-$mode" "$mode"
done
python3 -B "$pair/entries.py" "$root"
python3 -B "$check" "$root/Menu/events.txt" mddm
python3 -B "$check" "$root/Composer/events.txt" dmmd
python3 -B "$check" "mobile/build/model-layers/$sample-cancel/events.txt" c
python3 -B "$check" "mobile/build/model-layers/$sample-settings/events.txt" mdm
python3 -B "$check" "mobile/build/model-layers/$sample-toolbar/events.txt" mmmm
```

`m` 表示从顶栏菜单进入，`d` 是直开，`c` 是先点空白取消再从键盘上方打开。脚本校验每次展示、关闭、面板入栈及动画开始结束的顺序，要求次数准确。100 ms 仅为这台 iOS 26.2 模拟器区分无动画关闭与系统弹簧收回的测试阈值。`closing`、`closed` 为 Dart 收到通知的时间，两者差值不含面板准备耗时。旧版 `draft49/Menu/events.txt` 必须不通过本次检查。

## 本次结果

- 在 `instantAfter49` 双入口交叉测试中，8 次打开和关闭均通过。右上角 4 次关闭通知间隔 4.115、0.642、3.137、0.624 ms。所有操作均为菜单关闭后面板入栈。录屏最大位移中位数从构建 49 的 17.8% 降至 10.2%，输入栏直开为 10.0%。首次菜单打开有一次 38.3% 跳步，其余三次为 10.6%、9.8%、9.8%。录屏可能漏帧，无法据此判定真机流畅度。
- `instantAfter49-cancel` 取消和键盘直开通过，外部取消通知间隔 1223.802 ms。`instantAfter49-settings` 顶栏、侧栏和顶栏三次打开设置，操作开关、滚动和退出通过。两次选中通知间隔 3.306、1.280 ms。
- `instantAfter49-toolbar` 在签名编译期间交替打开上下文与模型，XCUITest 和四次时序检查通过。录屏分析报告 `Lost top edge of sheet`，本轮未计入顶边位移对比。保留录屏与原始检测条件。
- Dart 相关文件分析通过。`MobileSheetEntry`、`MobileSheetMotion`、`MobileSettingsSheet` 和 `MobileNavigationRecovery` 共 39 项通过。
- 正式归档结束后，`instantAfter49-repeat` 以原阈值通过交互、时序和顶边分析。上下文、模型、上下文、模型四次菜单关闭通知间隔 3.285、0.732、0.587、0.544 ms，录屏最大步长分别为 10.1%、20.9%、10.0%、19.3%。即时关闭已验证，模型入场仍可能有跳步。两轮顶栏、两轮双入口及设置共 14 次选中菜单后打开面板，通知间隔范围为 0.544–4.115 ms。
