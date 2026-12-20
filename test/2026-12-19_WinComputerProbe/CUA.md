# Windows Cua Driver 0.76.3 直接实测

2026-12-19，基于 `f78b4ef9`。Windows 沿用 Cua 做实际执行器，Astrion 负责平台适配、驱动补丁、权限和接管。本文覆盖未打 Astrion 补丁的官方 Windows x64 发行物。原生 API 对照见 [README](README.md)。未改产品、未安装服务。

## 如何复核

使用 [对应发行版](https://github.com/trycua/cua/releases/tag/cua-driver-rs-v0.76.3) 的 `cua-driver-rs-0.76.3-windows-x86_64-binary.zip`，33,415,973 字节。实测归档 SHA-256 为 `be2aee04a0cb2b9167910f1a34e5a42c7d01d6493dd3123de315cd63ad0899a4`，与官方清单一致。仅提取主程序、UIA 和光标助手到工作树 `_experiments/cua-win-0763/`。通过 `mcp --direct --embedded` 启动，临时目录隔离，关闭遥测，stdin 关闭后退出。仅向测试程序给出的 PID、HWND 发起观察，写操作绑定其控件令牌。窗口自身回读文字和计数。

在本目录使用 Windows Python 执行 `python -B cua_test.py`、`python -B cua_electron.py`、`python -B cua_activate.py`。单独设置 `CUA_PROBE_FOREGROUND=1` 后执行 `cua_electron.py` 可复现后台点击后的前台检查。环境要求同原生实验。

## 直接证据

- [驱动握手与三次 WinForms 冷启动](cua.json)中，握手只含名称和版本。Mac 调用中的 `screenshot_format` 被明确拒绝，去掉后返回 PNG、8 个元素和操作令牌。3/3 写入中英文及 emoji，3/3 后台点击仅命中一次，3/3 后台 `type_text` 追加中文。没有连续监测鼠标和焦点，不能由后台请求推断绝对不干扰。另一次 Electron 的 `set_value` 报 UIA `0x80040200`，页面没有写入。
- [三次独立 Electron 冷启动](cua-electron.json)中，应用没有在读数前手动开启无障碍。首帧 6 个节点，约 300 ms 后再读均为 9 个，新增普通编辑框、密码框、按钮。两次均标为 `elements_complete=true`。按钮后台点击 3/3、页面各收到一次。Cua 对 `Chrome_WidgetWin_1` 的后台 `text_input` 明确拒绝 3/3。不能将一次快照的完整标记解释为应用内所有内容都已加载，也不能仅凭可见控件推断支持写入。
- [背景点击后检查](cua-foreground.json)均未满足前台保护条件。[显式激活](cua-activate.json)三次均报告窗口层次上移但没有获得系统前台。两组均在输入前停止，前台文字输入未验证。

## 接入启示

1. 保留 [现有驱动改造](../../desktop-electron/native/computer-use/cua/README.md) 的源码固定和扩展握手机制，按平台核对补丁能力。原版没有 `astrionMenuFocus` 和 `astrionClick`，不能直接通过现有校验。Mac 焦点逻辑与 Windows 投递逻辑需要分别验证。
2. 按平台工具声明构造请求。窗口绑定、控件令牌与树版本继续沿用。控件只有标题栏时，做有上限的再次观察，仍缺失时交给截图判断。保留 `is_password` 保护，过滤敏感值。Cua 快照的像素边界和 WGC 预览可能不同，本次 WinForms 分别为 500×350、502×352。使用各自截图坐标，不混用。
3. 按具体动作记录支持范围，区分控件未出现、明确拒绝、已投递待确认、前台未获得。允许前台时也要核对目标。不能自动重发可能已成功的点击。此实验只覆盖两类自建程序，尚无微信、WPS 或其他实际应用的覆盖率结论。
