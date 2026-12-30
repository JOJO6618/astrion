# iOS 模型面板与顶栏菜单实验

## 面板文字与 UIKit 控件

沿用 [NativeMenus 模拟器构建](../2026-12-27_MobileNativeMenus/README.md)，在独立的 iPhone 15 Pro Max 模拟器上使用 `probe.dart` 作为 `FLUTTER_TARGET`。入口复用 `MobileSheetEntry` 的合成对话和顶栏时序记录。普通启动用于菜单交互。`sample.sh` 在测试应用的临时目录写入一次性标志，探针读到后移除并自动打开指定状态的模型面板，保留底页材质。以下命令从工作树根目录执行，先导出专用测试机的 `SIMULATOR_ID`。脚本检查模拟器已启动且名称以 Astrion 开头。每次输出目录使用新名字。

```sh
suite=test/2026-12-29_MobileModelLayers
mkdir -p mobile/build/model-layers
bash "$suite/sample.sh" locked-01 locked
bash "$suite/sample.sh" editable-01 editable
```

`stable=true` 要求滑入、停稳、退出三个阶段均有样本，所有样本保持相同的四个 UiKitView 元素且没有 CupertinoSwitch。元素身份无法验证最终合成内容。再检查浅色 1290 × 2796 画面中 x 90–279 的两行文字。按每行至少 3 个灰度小于 195 的像素计数，正常各约 44 行，顶部相差 147 像素。其他屏幕尺寸、字号与主题需要重新标定。可编辑场景用之前的 `MobileModelHeader/header_probe.dart` 检查顶部和下方两行，再跑 `GlassInteractions/testModelControls` 的滑轨、下拉切换 Swarm 和开关写入。设置页复查 `testSettingsFromToolbarAndSidebar`。

## 菜单实验设计

仅在独立的模拟器工程副本中做对照。四组共用同一个 Flutter Debug 内核文件、合成对话和 iPhone 17 Pro 模拟器。正式工程保留 A。B、C、D 的差异互斥，均以 A 为起点。

- A 为即时收起。B 用 `natural.patch` 恢复 `dismissMenu()` 的原生动画，保留 `.keepsMenuPresented`，等关闭完成才打开面板。
- D 用 `early.patch` 在原生关闭开始 350 ms 后尝试打开面板，C 将同一补丁的 `350` 改成 `200`。两者只让已选动作提前执行一次，窗口保留到系统回调再清理。按钮、作用域、当次展示和取消校验继续生效。固定延迟仅用于实验。

沿用 [顶栏交接录屏方法](../2026-12-28_MobileMenuHandoff/README.md)。使用 `-derivedDataPath "$PWD/mobile/build/model-layers/ui"` 对 `mobile/build/NativeMenuUITests.xcodeproj` 运行 `build-for-testing`。安装对应探针后在根目录运行 `bash "$suite/sample.sh" <新目录名> <用例>`。`toolbar` 依次打开上下文、模型、上下文、模型。`settings` 依次用顶栏、侧栏、顶栏打开设置。`controls` 检验滑轨和开关，`cancel` 检验点空白取消、聚焦及直达模型。不要把取消用例后续直达打开的时间计入菜单等待。

`measure.py times <报告>` 从 `tmp/entry-frame.txt` 提取关闭时长、关闭到入栈、开始关闭到 Flutter 首次可见位移和布局最大步长，单位为毫秒。负的 `closed_to_push` 表示面板入栈早于系统完成回调。侧栏直达单列。`measure.py video <录屏>` 用 FFmpeg 检查实际合成最大步长，仅适用浅色 `toolbar` 的四次打开。`track.py <录屏>` 另用 OpenCV 和 NumPy 追踪中间拖动条，设置样本目录名需包含 `settings`。`check start` 表示未检测到足够的运动中间帧，不能判为通过。录屏有重复帧和乱序时间戳，位移按解码顺序统计，不能用帧数推算真实时间。录屏丢帧可能放大最大步长。

## 本次复算的历史数据

下面是对以往 Debug 记录的离线复算。原始材料在工作树忽略的 `mobile/build/` 中。新版本实验见下文。

- `header-probe.4u8K5b/ab-*` 共八张。纯 Flutter 两张和只启用下方开关的一张，两行文字均为 44 像素。只启用推理滑轨与 Swarm 的一张和四个原生控件全开的四张，默认推理为 29 像素，高速模式为 44 像素。用户截图对应 28 和 44 像素，默认推理均从 y=2418 开始，完整时从 y=2403 开始。
- `entry-menu-final.txt` 与 `toolbar-14-b13.mp4` 原生关闭与面板重叠。两次模型布局最大步长均为 9.9%，录屏最大步长为 18.9%、14.4%。
- `b14-menu-direct.txt` 普通 UIAction 等关闭回调。四次关闭耗时 1207.5–1222.2 ms。两次模型从开始关闭到首次布局可见为 1353.6、1264.8 ms。没有该组对应的录屏测量。
- `b14-menu-guarded.txt` 与 `toolbar-14-b14guarded*.mp4` 主动即时关闭。两次模型开始关闭到首次布局可见为 204.2、84.7 ms。两段录屏四次模型最大步长为 10.3%、10.3%、10.2%、10.2%。

这些旧样本没有覆盖 B 的受控自然收起。不可用 Flutter 布局数据代替最终合成或真机体验。


## 2026-12-29 模型面板实测

iPhone 15 Pro Max 模拟器，iOS 26.2，浅色 1290 × 2796。实测面板中两行的文字布局框为 y=797–820 和 846–869 pt，与 49 pt 行距一致。`locked-b` 的默认推理墨迹从 y=2403 开始，共 43 行，高速模式 44 行。`editable-a` 的两行均为 44 行。锁定和可编辑状态各自从滑入到退出保持同一组四个 UiKitView 元素，所有采样中 CupertinoSwitch 数量均为 0。前者记录 15 次正向、2 次停稳和 11 次反向，后者为 15、2、12。这里记录的是 Flutter 元素身份，实际合成另用停稳图和交互验证。合成对话的档位数与用户截图不同。

`GlassInteractions/testModelControls` 在 iPhone 17 Pro 模拟器通过，包含单击低档、拖至高档、默认推理、高速模式、下拉 Swarm 及点击关闭 Swarm。Dart 对四份实现文件分析无错误。以下六组 Flutter 测试共 45 项通过。

```sh
cd mobile
flutter test --no-pub --concurrency=2 ../test/2026-12-27_MobileModels/ ../test/2026-12-28_MobileModelHeader/ ../test/2026-12-28_MobileSheetMotion/ ../test/2026-12-28_MobileSheetEntry/ ../test/2026-12-28_MobileSettingsSheet/ ../test/2026-12-29_MobileSettingsTransition/
```

## 2026-12-29 菜单实测

原始实验文件在 `mobile/build/model-layers/`，如 `a1/events.txt`、`a1/sample.mp4`、`a1/ui.log`。`a1/menu.png`、`b1/menu.png`、`c1/menu.png` 是各自第一次模型选择的六帧裁切，按解码顺序采样，间隔不等。A 从展开直接变回按钮，B 和 C 有明显的连续缩小、变形与收回。原始 Swift 入口未改动。

前两轮每组各打开四次模型。时间从收到菜单 `closing` 到 Flutter 首次布局移出屏幕底边 0.5 pt，不包括菜单选项按下到 `closing` 的时间。步长是每次录屏相邻可见画面中最大向上位移除以完整行程。数值不能换算成真实屏幕帧率。

| 组 | 四次首次位移等待（ms） | 四次最大步长（%） |
|---|---|---|
| A 即时 | 205.8、75.3、328.4、89.4 | 10.3、10.2、28.4、9.9 |
| B 等回调 | 1371.1、1273.0、1420.3、1274.6 | 10.2、12.5、12.9、10.2 |
| C 自然收起后 200 ms 启动 | 389.3、277.1、438.9、272.8 | 10.2、13.3、9.8、17.8 |
| D 自然收起后 350 ms 启动 | 588.4、479.7、540.4、440.1 | 12.5、43.6、18.6、19.7 |

C、D 的时间点均从开始收起计算。B、C、D 的点外取消、再从输入栏打开模型、键盘收起、关闭面板用例都通过。A 设置第一次从侧栏滚动后没有成功回到顶栏，原样复测通过。B、D 设置用例通过。C 设置第一次录屏已显示设置和开关，但自动化等不到固定 Agent 开关，未取得完整时序。未将失败样本作为顺畅证据。A 第二轮与 D 第一轮期间另有编译或视频解码负载，异常值不能单独归因于菜单实现。


### 不并行编译和分析视频的交叉复测

在同一台模拟器按 A3、C3、C 设置复测、C4、A4 顺序依次安装、运行、录屏，等待上一轮完全结束后再继续。未控制宿主系统的其他负载。每轮模型两次，第一次在该次进程中首次创建模型面板。全部四轮顶栏的模型和上下文用例均通过。

| 组 | 模型等待时间（ms） | 模型最大步长（%） | 上下文最大步长（%） |
|---|---|---|---|
| A3 | 139.1、89.0 | 10.4、10.3 | 19.3、10.0 |
| C3 | 389.8、272.9 | 10.2、10.2 | 12.6、10.0 |
| C4 | 374.1、273.1 | 10.2、12.9 | 10.0、10.0 |
| A4 | 122.5、77.3 | 10.3、10.6 | 10.9、10.0 |

模型等待时间中位数 A 为 105.75 ms，C 为 323.6 ms。四次最大步长的中位数分别为 10.35% 和 10.2%。C 比 A 多约 218 ms 的等待，包含菜单收回过程。这组数据能证明两段动画可以顺畅衔接，样本量不足以证明任意负载、机型和入口下一直流畅。

设置混合测试在 C 第二轮完成了从菜单打开、实际点按开关、关闭以及从侧栏重开、从开关纵滚。点击关闭后检测到上方开关已消失，但返回对话的检查失败。失败录屏末尾仍显示设置面板。A 第一次也在同一步出现过此现象。开关离开滚动区域会影响其可见性，不能单凭其消失确认整张面板已关闭。该失败的具体原因未确定。

新增 `ToolbarOnly.swift` 使用独立测试工程运行 `ToolbarOnly/testAlternatingSheets`，只从「⋯」依次打开设置、模型、设置、模型。每次要求控件可命中，点关闭后同时等待控件与关闭键消失，完全避开侧栏。原混合用例仍保留。

### 仅从顶栏打开的补充验证

`a-settings-only` 和 `c-settings-only` 的八次打开和关闭全部成功。下表使用 `track.py` 的同一拖动条模板定位，顺序均为设置、模型、设置、模型。不能与上表顶边取样的数字混合统计。

| 组 | 首次位移等待（ms） | 录屏最大步长（%） |
|---|---|---|
| A | 327.6、155.1、107.6、74.3 | 12.0、10.2、9.9、10.6 |
| C | 633.1、373.5、323.9、270.9 | 17.8、9.8、9.9、10.2 |

结论为模型面板可以在保留菜单自然收起的同时连续上升，C 的模型实测接近 A。首次打开设置仍有较大步长，不能承诺所有入口都无卡顿。C 和 D 是定时提前执行的实验，不能视为系统回调已结束，也没有替换正式菜单。正式采用前需另测真机高刷新率、快速再次打开菜单、切换对话和辅助功能。此次未打包或安装真机。

### 取消 200 ms 固定等待的补充实验

用户看过 C 组录屏后认为衔接延迟过大。以下版本都只用于独立 iOS 模拟器副本，保留完整 UIKit 动画。补丁均以未修改的 `NativeMenus.swift` 为基准，不能叠加。应用代码中没有启用这些做法。

- E 使用 `zero.patch` 和 `probe.dart`。在 UIKit 发出 `willEnd` 时直接打开面板。E2、E3 两轮 `testToolbarSheetTransitions` 的四次模型首次位移距开始收起 207.6、88.9、142.7、87.5 ms。录屏最大步长为 18.6%、14.0%、10.2%、10.2%。首次准备的 `e1` 实际执行了 0 个测试，未使用其旧数据。混用两个 Xcode 测试项目时要分别指定独立的 DerivedData。`sample.sh` 支持通过 `UI_DERIVED` 指定并核对测试名。
- F 使用 `first_frame.patch` 和 `first_frame.dart`。选择时立即派发，Flutter 返回本次 `endOfFrame` 后请求系统自然收起。1 秒仅用于失去回调时的兜底。`endOfFrame` 是当前或下一帧的结束信号，未核实具体路由的首帧内容。`selected` 为 UIKit 选中动作开始，`laidout` 是 Flutter 返回信号的时间，`closing` 和 `closed` 仍是 Dart 收到的系统事件。`measure.py times` 中 `selected_to_motion` 是从选中到 Flutter 首次布局可见位移，`closing_to_motion` 从收到关闭开始事件算起。实际画面单独对照录像。
- G 使用 `first_frame_settings.patch` 和 `first_frame.dart`。`settings()` 会调用 `dismiss()`，随后发送 `dismissNativeMenus()`。F 两次设置打开均出现 `closing` 早于 `laidout`，因此 G 只在等待首帧信号的窗口内抑制无展示标识的通用关闭请求。此实验只用于隔离因素。生产实现仍需区分主动取消和重复关闭，并验证目标路由、快速连续操作、切换对话与辅助功能。

| F 组模型样本 | 选中到首次位移（ms） | 关闭开始到首次位移（ms） | 录屏最大步长 |
|---|---:|---:|---:|
| F1 首次 | 127.4 | 27.0 | 9.8% |
| F1 再次 | 95.8 | 29.1 | 10.6% |
| F2 首次 | 143.9 | 30.3 | 12.5% |
| F2 再次 | 97.8 | 30.2 | 10.2% |

F1 第四次打开的完整片段位于 `output/menu-synced/model-first-frame.mp4`。取 F1 原始录像 30.000–36.450 秒，1206 × 2622，按原速输出 60 fps，未做运动插帧。第 189 和 191 帧可同时看到右上角回缩与底部面板进入。此为重复打开样本。`testModelControls` 和 `testComposerModelAfterToolbarDismissal` 通过。

单独轮换设置、模型的 `ToolbarOnly/testAlternatingSheets` 在 F 组通过。`track.py` 按拖动条测得 F 首次与再次模型的最大步长为 19.2%、15.5%，设置为 22.9%、19.8%。对应模型关闭开始到首次位移为 33.1、25.7 ms，设置为 443.1、116.5 ms。不同操作顺序下仍可出现跳步，不能依据一条录像承诺所有情况都流畅。


G 两轮 `ToolbarOnly/testAlternatingSheets` 共八次打开、命中、关闭均通过。录屏及原始日志位于 `mobile/build/model-layers/g1-settings-only/` 和 `g2-settings-only/`。两轮均采用 `track.py`，同类项目按实际打开先后排列。

| G 组 | 选中到首次位移（ms） | 关闭开始到首次位移（ms） | 拖动条最大单帧步长（%） |
|---|---|---|---|
| 模型 | 133.6、97.7、130.4、74.9 | 28.7、30.9、26.7、24.9 | 10.2、9.8、12.1、9.8 |
| 设置 | 399.5、127.1、213.1、132.2 | 39.6、24.1、50.9、24.6 | 16.5、17.6、19.1、19.6 |

首帧信号能让两段可见运动重叠，四次模型样本均接近即时组的步长。设置页尚有明显的首开准备延迟和录屏跳步。只在测试工程验证，未改正式版菜单。不要将关闭开始到位移的时间解读为用户点选到面板出现的总时间。两次实验的单帧测量方法、冷启动与负载可能影响数值。演示动图与 MP4 均为 F1 同一段 6.45 秒的原速画面，未人为缩短过渡。


## 正式实现 · 构建 48

上述 A 至 G 补丁基于构建 47 时的 Swift 源码，仅作历史实验材料。构建 48 复用 `action` 通道的原请求回复。在 `IosSurface` 处理选中后等待 `endOfFrame`，`NativeMenuButton` 在本次展示内发起自然收回。只在 `settings`、`tasks` 和 `pickWorkspace` 的顶栏路径跳过重复的 `dismissNativeMenus()`。显式取消和其他入口保持原逻辑。正式版本没有实验通道，未加入 200 ms 固定等待。

Dart 专项分析通过，Flutter 六组加 `MobileNavigationRecovery` 和 `MobileWelcomeWheel` 共 78 项通过。iOS 26.2 模拟器 `testAlternatingSheets`、`testToolbarSheetTransitions`、`testModelControls`、`testComposerModelAfterToolbarDismissal` 均通过。对正式逻辑的两份前台录屏报告运行以下命令，八次均满足面板先入栈、菜单开始收起、面板开始移动、菜单完成关闭。旧即时关闭 A3 和固定延时 C3 对照按预期未通过。

```sh
python3 -B test/2026-12-29_MobileModelLayers/measure.py handoff mobile/build/model-layers/prod48-{toolbar,settings-only}/events.txt
```

菜单开始收起到面板首次布局位移 24.8–48.3 ms。上下文与模型交替录屏最大步长依次为 17.1%、9.8%、14.1%、10.2%。设置与模型交替时拖动条测得 19.8%、18.5%、19.8%、18.9%。真机安装回读 48 后用户确认仍有明显掉帧。上述检查验证功能与时序，不足以验证显示平滑度，未定位具体瓶颈。
