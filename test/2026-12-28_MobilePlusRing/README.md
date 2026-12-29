# 手机端交互实验 2026-12-28

只在独立的 iOS 26.2 模拟器和 Flutter 测试环境运行。应用代码使用 1.1.7 构建 26 的工作树副本，入口为 `test/2026-12-27_MobileNativeMenus/menu_preview.dart`，只含合成会话。没有在真机安装或修改正式源码。有效回执位于工作树的 `output/MobilePlusRing-1228/`，编译副本和专用模拟器已移除。

## 侧栏和发送状态

从 `mobile/` 运行以下采样命令。测试记录当前行为，测试用例通过仅说明采样正常。

```sh
flutter test --no-pub -r expanded ../test/2026-12-28_MobilePlusRing/direction_test.dart
flutter test --no-pub -r expanded ../test/2026-12-28_MobilePlusRing/transition_test.dart
```

- `direction.log` 使用 402 点宽，起点 (102, 510)，每步 16 ms。向右 25、向上 8 后，每步向右 6、向上 22，重复十步。两类页面都只拖到 20.2%，松手却完全展开。空白页右移 50、上移 240 时被带出 15.1%，最终回落。相同起点的明确横滑正常展开。
- `transition.log` 中 496 ms 到 512 ms 的消息行高度从 43 变为 64，704 ms 到 720 ms 回执后从 64 变回 43。工作区分组 32 ms 采样首个布局已是终点。整栏有位移控制器。`sidebar1.mov` 为三次点击开合，`sidebar-sample.png` 为第一次的连续帧，`sidebar-samples.txt` 为局部亮度统计。可见文字有部分中间帧和较大跳变。模拟器 Debug 与真机 Release 性能不同，不能据此推断真机必定展示过渡。

## 加号对照

`build.py` 复用原生附件按钮和菜单，剥离 Flutter 通道，仅用于 `Scene.swift` 四组对照。分别采用现有原生按钮、禁用玻璃交互、清空按钮背景并禁用配置自动更新、custom 按钮配模板图。`native1.mov` 对应四次空输入操作。

完整输入栏使用独立副本和同一份合成会话。`Gestures.swift` 由相邻 `2026-12-28_MobileNativeDockLab/project.rb` 在独立构建目录创建的 RingTests 工程运行。`record.py` 检查专用模拟器名称。`sample.py` 生成带时间的缩略图，`measure.py` 用 1206 × 2622 录屏原始帧测量，中心 (44, 770) 点，半径 10–16 点和 16–18.5 点的灰度与右侧同一输入栏比较。比较只适用于静止空白输入栏，菜单移动、键盘、文字压在取样区时使用实际画面核对。

| 录像 | 场景 |
|---|---|
| `phone1.mov` | 原版，空白与输入 draft 后分别收键盘、打开加号、点外部取消 |
| `base3.mov` | 原版，空白输入，连续三次打开和取消 |
| `clear3.mov` | 唯一改动见 `preview-test.diff`，将关闭预览背景清空并使用空阴影路径，同样三次取消 |
| `focused3.mov` | 透明预览版，键盘打开，分别在空白和有草稿时开关菜单，再关闭键盘 |

原版与透明版都出现很短的回收过渡，六次均未复现持续几秒的灰圈。没有证据证明透明预览能消除真机问题。早期聚焦和深色试验曾误点相册或麦克风，权限弹窗和撤权导致的中断均排除。麦克风授权已撤回，未读取任何真机数据。下一步需要对准真机灰圈出现前的操作、持续时间与主题。
