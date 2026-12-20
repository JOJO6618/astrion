# macOS 实机记录

环境为 Apple Silicon、macOS 15.6.1，Cua Driver 0.76.3，MCP direct embedded。仅测试自建 AppKit 夹具、新启动的系统计算器和文本编辑合成文档。没有对用户原有进程执行强退、向其他应用发送全局输入、录制桌面或改写通用剪贴板。下表按产品动作归并底层实验，不代表产品验收。

|动作|检查和结果|证据|
|---|---|---|
|status、list、connect|宿主辅助功能及录屏授权可用，沙箱内被拒绝。按进程及窗口定位新实例，产品引用待集成|exercise.py、first.json|
|launch_app、quit_app、force_quit_app|新实例读回，正常退出计算器和合成文档。Cua 拒绝其他来源进程，强退只测自己持有的夹具|first.json|
|control_window、set_window_frame|最小化、还原、负原点双向移动后读取边界|first.json|
|list_displays、virtual_display|同时两屏。1440×900 两次实际为 1280×800。同进程另一命名会话能移除原屏。正常结束、交叉移除和测试驱动异常退出后均归位|first.json、second.json、recovery.json|
|snapshot、find、take_screenshot、wait_for|按名称查到按钮，读取真实中文菜单，独立观察项确认 2+3=5，窗口存在条件满足|first.json、second.json|
|get_cursor_position、move_pointer|Cua overlay 在 embedded 不可用。普通 CGEvent 未命中，改用带窗口号的 NSEvent 定向派发，夹具返回 `received=true unchanged=true`。未移动用户系统鼠标|first.json、Hover.swift|
|click、drag、scroll|后台与前台点击计数增加，拖选长度 14，滚动可见位置 0 → 214|first.json、third.json|
|type、press_key、select_text|中文写入合成文档并落盘，选中 7 个 UTF-16 单位后按右键折叠选区|first.json、third.json|
|set_value、perform_action、invoke_menu|字段回读、AXPress 勾选、中文菜单全选 3336 单位|first.json、third.json|
|clipboard_read、clipboard_write、paste|通用板只查类型，存在延迟提供的数据，无法保证原样恢复。独立 NSPasteboard 写入、读取、NSTextView 粘贴均通过。未验证通用板写入与跨应用粘贴|PrivateBoard.swift、third.json|
|run_steps、run_script|夹具计数 13 → 16 → 18。原生整批不能承担逐步授权，产品须单独编排|first.json|

## HiDPI 与预览

`scale.py` 和 `Retina.m` 实测 360×218 点的同一个窗口在主屏返回 720×436 PNG，在系统模式为 1280×800 点、2560 像素宽的原生虚拟屏返回 360×218 PNG。两次按真实图像宽高计算按钮中心，计数均加一，屏幕清单 `[1] → [1,14] → [1]`，见 `retina.json`。不能用屏幕倍数替代截图比例。`Lab.swift` 双路 ScreenCaptureKit 同时采样，整屏 35 帧、单窗 14 帧，变化分别 23 与 12。该结果只验证底层采集。

## 复现与限制

先按前一天的驱动对测目录准备夹具、Cua 和合成文件。Swift 5 模式编译 `Lab.swift`、`PrivateBoard.swift`、`Hover.swift`，用 `clang -fobjc-arc -framework Cocoa -framework CoreGraphics` 编译 `Retina.m`，二进制放 `_experiments/cu-mac`。分别执行 `exercise.py first`、`recheck.py`、`final_lab.py`、`scale.py` 和 `Hover`。仅在独立测试环境运行。历史失败保留在原始结果中。第二轮结束 session 后错误复用会话，第三轮参数重名导致 cycle 中止。`recovery.json` 是修正后独立观察进程的回读。第三轮独立板实验由 `final_lab.py` 的 `isolated` 记录。驱动 `unverifiable` 只表示效果未核实，不能自动重试。真人并行输入、其它系统版本和应用的焦点兼容性仍需分别验证。
