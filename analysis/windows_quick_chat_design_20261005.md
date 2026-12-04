# Windows 快捷对话实现分析

审查基线：远程 origin/main=d26167b1（macOS 0.5.1），Windows 本地 HEAD=70fbdedf。仅分析，没有同步源码或实现业务改动。

## 1. 已核对的代码链路

远程代码通过 git show / git grep 阅读，避免切换或覆盖工作区。

- desktop-electron/src/quick/controller.js：配置文件 ~/.astrion/quick-entry.json；创建快捷窗；注册设置与业务 IPC；同一个 Gateway；托盘；唤起等待 rendererReady；显示器选取；关闭动画确认；原生监听。
- desktop-electron/src/quick/preload.cjs：注入 window.astrionQuick。
- static/src/quick/runtime.ts：QuickBridge 类型、默认工作区/模型、最近快捷对话、恢复、发送、任务轮询、审批、停止。
- desktop-electron/src/quick/gateway.js：读取 <dataRoot>/host/data/host_api_token，Bearer 请求，工作区头，GET/POST 路由白名单；正式形态共享桌面后端，调试形态才可能启动 headless。
- desktop-electron/src/quick/assets.js、entry-styles.js：固定 astrion-quick 来源，Vite manifest 递归加载共享 CSS。
- static/src/quick/drafts.ts：IndexedDB 保存草稿、附件和对话绑定。固定来源是跨启动保存的必要条件。
- desktop-electron/src/quick/input-regions.js：24ms 检查系统鼠标；根据布局矩形切换整个快捷窗鼠标穿透；推送头像指针坐标。
- desktop-electron/src/quick/visibility.js：requested 标志、show/hide/hidden 握手、300ms 隐藏兜底。
- desktop-electron/src/quick/capture.js：每个显示器一层透明覆盖窗；600ms 串行刷新窗口列表；布局矩形排除输入区域；capturing 互斥与 generation 取消过期结果。
- capture-preload.cjs / capture-ui.js / capture-windows.js：框选、窗外单击关闭、窗口按钮与遮挡裁切。
- native/quick-entry.swift：仅监听；完整纯修饰键释放两次且间隔<400ms才 toggle；普通键、其他修饰键与鼠标点击使候选失效。
- native/quick-capture.swift：ScreenCaptureKit 截图、CGWindowList 窗口枚举；区域截图当前按 Electron 应用 PID 排除应用，窗口截图对普通主窗口单独允许。Windows 方案应明确只排除 quick/overlay，保留普通主窗口。
- QuickEntrySettings.vue：window.astrionQuickSettings；目前把状态限定为 granted/denied/unknown，按 macOS 授权流程设计。
- SettingsShell.vue：quickChatSupported=isMacDesktopShell() && Boolean(window.astrionQuickSettings)。
- Windows main.rs：主窗口 CloseRequested 直接 exit(0)，Exit 清理后端。
- Windows backend.rs：桌面数据根、后端动态端口、主窗口+chrome 双 webview、初始化标记；HTML 拖放已关闭 Tauri 原生拦截。
- Windows bridge.rs：现有本机控制桥；窗口操作应使用 get_window("main")。

## 2. 推荐架构

保留 Windows Tauri + WebView2。复用共享 Vue 快捷页与 Python RuntimeService。增加 Rust quick 模块提供 Windows 原生能力和相同 QuickBridge。正式版快捷窗与主窗共享既有 server.app 子进程、端口、数据根、token和任务事件流；不另开 headless，不复制主任务状态，不把发送转换成主页面点击。

通信分两条：

1. 快捷页 → 受限原生 IPC → Rust Gateway → 既有 Python API。token保留Rust侧，使用配置数据根而不是硬编码默认目录；HTTP只发往启动链记录的回环端口，禁系统代理。
2. 主页面设置 → 同源Python设置代理 → 已有本机控制桥的 quick-settings 路由 → 同一QuickController。保留现行主页面External URL形态，不为整个主页面授宽泛原生权限。注入 astrionQuickSettings 薄适配器。

快捷页使用独立、固定来源的自定义协议，实际WebView2来源映射须用当前Tauri版本验证；仅提供quick.html及允许静态资源。配置能力仅限quick主frame，拒绝iframe与导航后的页面；截图覆盖窗仅允许框选/取消/窗口选择等有限操作，不能请求Gateway或任意文件。使用Tauri命令与定向事件时应配置精确capability与来源限制。现有quick.html CSP需按选定Tauri IPC传输调整，不能一律开放connect-src。

## 3. Windows原生实现

### 键盘

独立线程安装 WH_KEYBOARD_LL 并运行消息循环；回调只更新按键状态并向控制器发送唤起事件，立即 CallNextHookEx。网络、文件、窗口创建、日志不在回调做。实现与Swift相同的纯双击状态机；忽略自动重复和注入事件；重配置时清理旧hook。若保持鼠标点击使候选失效，需要WH_MOUSE_LL或等效原生输入来源，DOM鼠标事件不足以覆盖其他应用。

备用组合用RegisterHotKey或Tauri全局快捷键插件；注册失败必须显示冲突。建议默认双击Ctrl，Alt可选，Win不默认：Alt影响系统菜单、Win影响开始菜单。默认键选择是待确认产品决策，未实施。Windows普通桌面不采用macOS隐私面板授权流程；应显示hook安装、hotkey注册和截图支持等真实能力状态。

### 快捷窗与截图层

快捷窗固定透明画布，底部锚定当前鼠标所在显示器工作区，布局变化仅改变HTML，保留现行960逻辑像素宽度与小屏收窄规则。无边框、不可缩放、隐藏任务栏入口。设置HTML拖放可用。显式唤起可请求焦点；截图层不激活、不抢输入法焦点。

每显示器一个overlay，接收窗外单击/框选及窗口截图按钮。输入热区走上层quick窗，透明空白穿透到overlay而不是底层应用。原生点击穿透优先试Tauri set_ignore_cursor_events按系统鼠标坐标切换；WebView2子窗口和捕获状态必须实机验证，不能只靠CSS pointer-events，也不能假设WM_NCHITTEST HTTRANSPARENT能穿透到任意不同线程窗口。拖选期间锁定对应输入路径。

延续requested/generation/rendererReady状态：显示等待前端ready；隐藏先关闭overlay，再播放前端动画，收到hidden再隐藏quick窗，超时兜底；重唤起取消旧关闭；隐藏不停止任务；退出才清理hook、截图worker与后端。

### 截图

推荐Windows Graphics Capture（WGC）：CreateForMonitor截屏幕后裁区域，CreateForWindow按HWND截目标窗口。Rust windows crate提供WinRT/D3D11投影，windows-sys继续用于Win32。

独立截图worker初始化COM/WinRT与D3D11；创建frame pool/session，等新帧、复制staging texture、处理row pitch、裁剪并编码PNG。处理尺寸变化、窗口关闭、超时和资源释放；不阻塞TauriUI线程。

quick和overlay各自顶层HWND设置SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)，检查返回值与GetLastError。普通主窗口不设置，允许截图主应用。该值Windows10 2004起支持，仅作用于自身顶层窗。透明WebView2窗口是否实际排除、是否出现黑块必须先实测。不能把失败自动降级为隐藏窗口或桌面BitBlt，这会改变已要求的连续覆盖层与完整窗口截图体验。

WGC的边框、光标、HDR、受保护内容、最小化目标行为应探测并纳入验收；不能承诺所有窗口都能获得有效图像。失败用真实HRESULT/Win32错误类别说明，不归因为未授权。

### 窗口枚举

使用Win32枚举顶层窗并形成前到后Z-order快照；用IsWindowVisible、IsIconic、DWM cloaked和DWMWA_EXTENDED_FRAME_BOUNDS过滤并取边界。分开candidate截图目标与occluder遮挡者；非候选系统窗也可能遮挡按钮。排除quick/overlay，保留主应用普通窗。应用名优先进程信息/可用显示名，失败可回退标题。

窗口ID序列化为稳定字符串或短期opaque id，在Rust查表解析HWND；修改共享覆盖层目前Number.isSafeInteger条件。不把64位原始指针盲目当JavaScript数字。提交时重验证HWND、PID、候选身份及请求generation，避免窗口句柄重用和过期选择。

### 坐标

原生快照统一物理桌面像素；前端坐标保留每窗CSS逻辑像素；每个monitor独立origin、DPI scale与帧实际尺寸。转换显式化，不能全局乘主屏scale。保留负坐标。矩形左上floor、右下ceil并裁到帧边界。热区、遮挡、鼠标和截图裁剪走同一转换模块。现mac版框选仅在单显示器overlay内，Windows首轮对齐同语义；跨屏连续框选是额外需求，不能声称现有已支持。

## 4. 生命周期与设置

启用快捷对话后主窗关闭应prevent_close+hide并保留后端；未启用沿用当前退出行为。托盘包含快捷对话、打开主窗、快捷设置、退出。更新安装/数据根迁移重启/显式退出必须走真正退出及清理，不受close-to-tray拦截。重复启动需单实例转发打开意图，避免重复后端和快捷键冲突；建议纳入本次设计确认。

设置保留enabled/modifier/workspace/model配置键；Windows显示Ctrl/Alt等平台标签，避免把option/command当真实Windows键。建议使用能力字段替代强制macOS授权状态，macOS保留原流程，Windows显示实际运行状态。设置保存原子落盘且串行化；采用与数据目录设置类似的跨平台路径规则。

## 5. 文件落点

新增desktop/src-tauri/src/quick/：mod.rs控制器；config.rs；window.rs；ipc.rs；gateway.rs；keyboard.rs；tray.rs；geometry.rs；assets.rs；capture/{mod.rs,wgc.rs,windows.rs,overlay.rs}。每模块职责独立，不将代码堆入backend.rs或bridge.rs。

修改main.rs启动/关闭/退出分流；backend.rs发布实际后端port/dataRoot并启动quick；bridge.rs只路由settings请求。Cargo.toml补WinRT/D3D11、Win32输入/DWM依赖，tauri配置补tray与精确capabilities。

共享前端：QuickEntrySettings.vue与SettingsShell.vue平台能力分流；QuickBridge类型抽离到共享文件；覆盖层JS/CSS从Electron路径提取到静态资源共享，修正窗口ID类型。原mac实现继续使用Electron适配器。

资源：稳定quick来源、Vite manifest共享CSS加载、覆盖层HTML/CSS/JS纳入Windows staging；当前prepare_backend.py主要拷dist，新增资源位置必须明确验证。

## 6. 实施顺序与验收

先建立独立Windows原生验证台，验证透明WebView2热区/overlay、WGC目标窗口截取和排除自身、混合DPI三项。通过后再接共享runtime和设置；接着键盘、托盘、生命周期；最后全功能回归与安装包验收。阶段是实现顺序，最终目标仍是完整快捷对话，没有授权删减功能。

自动化覆盖：双击状态机、generation失效、Gateway白名单、窗口ID重验证、坐标与矩形裁剪、配置持久化、源验证和退出分流。相关共享quick runtime回归继续运行。

用户真机验收：100/125/150/200%缩放混合双屏、负坐标副屏、中文IME、拖入/粘贴图片、连续区域/窗口截图、遮挡按钮、截图排除自身、主窗隐藏仍运行、停止/审批/引导、历史恢复、更新退出与数据根迁移。

## 7. 结论与未验证事项

确定：现有共享QuickBridge/runtime允许平台适配层替换；Windows缺少对应原生模块；主窗口当前关闭退出整个进程。

推荐方案：Tauri+WebView2复用Vue/后端，Rust实现原生键盘、窗口与WGC截图。

待实机验证：透明WebView2截图排除、窗口点击穿透与IME层级、DPI裁切、WGC特殊窗口支持。尚未编译原型，不保证这些关键链路已成立。

官方依据：
- https://learn.microsoft.com/en-us/windows/win32/api/windows.graphics.capture.interop/nn-windows-graphics-capture-interop-igraphicscaptureiteminterop
- https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity
- https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc
