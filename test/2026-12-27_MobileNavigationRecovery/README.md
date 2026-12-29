# 手机界面回归

在 `mobile/` 目录执行 `flutter test --no-pub --concurrency=1 ../test/2026-12-27_MobileNavigationRecovery/`。用例使用合成会话、模拟 Keychain 和模拟的系统剪贴板，不读取手机上的个人数据。

| 测试文件 | 验证行为 |
|---|---|
| `navigation_test.dart` | 从更多、Asta 回到原对话。工作区、草稿、固定 Agent、显式 Chat、重启与换电脑分别检查。设置前进与交互返回逐帧检查前后两个页面。 |
| `picker_test.dart` | 80 个提供商、960 个模型，默认选中序号 893。首帧含选中行，屏幕外的组头也计数。检查滚动、搜索恢复、无关通知及隐藏模型缓存失效。 |
| `menu_touches_test.dart` | 连续 8 次模拟系统收走触摸结束事件。页面按下时发出的关闭请求应携带当次展示标识，关闭期间不再发出请求。每次都要能点下一个 Flutter 控件。拖动、后续触点及过期回调另测。输入栏上沿的真实触点见[顶栏与输入栏对照](../2026-12-28_MobileMenuHandoff/README.md)。 |
| `markdown_test.dart` | 检查新增文字绘制范围、纠正、减弱动态效果、代码块复制内容和压缩摘要。摘要引用卡片标签不执行脚本。 |
| `progress_test.dart` | 三种圆形指示器尺寸、颜色及减弱动态效果。检查正文滚动到底时的余量，覆盖键盘展开及 130% 字号。 |

## iOS 交互

真实 UIKit 控件走[原生交互工程](../2026-12-27_MobileNativeMenus/README.md)。`testRepeatedNativeMenusLeaveFlutterUsable` 在附件、顶栏和模式之间交替 8 次。`testRapidAttachmentMenuTaps` 连续 5 轮在菜单外双击，再操作正文、复制和输入。`testRepeatedPressesOnMenuOrigin` 连续 3 组各 8 次点击原按钮坐标。iOS 展开后「文件」可能占用原按钮位置，测试确认系统文稿选择器出现时先取消，再继续验证。不能把文稿选择器挡住消息区当成 Flutter 卡死。

设置页白块需检查过渡中的画面。用专用模拟器的 `simctl io` 录制 `testSettingsMenus`，逐个解码原始帧，不按固定帧率重采样。对照旧版本，在出现设置标题、右侧开关和底部内容的帧中检查左侧图标与正文。只测动画结束时控件是否存在会漏报。真机观感由设备使用者复核。
