# Windows Computer Use 实机实验 · 2026-12-19

基线为 `origin/experiment/computer-use-macos-drivers` 的 `f78b4ef9fadc47f98041937e54c9864cb90524aa`。独立工作树分支 `experiment/computer-use-windows-probes`。仅在本目录新增实验资产。没有接入产品、启动第二个 Host、安装驱动、改系统设置或操作用户文档。Mac 侧依据分支源码和原有记录，本轮只在 Windows 实跑。

## 执行器选型与直接对照

Windows 复用 Cua Driver 作为实际执行器，Astrion 负责适配和改造。**以 [Cua Windows 实测](CUA.md) 为执行器结论**。以下为独立原生 API 实验，用于定位问题、补充预览和对照结果。原生 SendInput 测试不能评判 Cua 的表现。Cua 的 Electron 二次观察在应用主动启用辅助功能前已找到了页面控件。

## 原生 API 对照结果

### 1. 窗口、坐标与实例隔离

- Windows 11 x64，系统报告 build 26300，交互会话，2560×1440，96 DPI，单活动屏。设备查询还列出 Oray、i4Remote、ToDesk 显示适配器，未看到其他活动分辨率。没有尝试启用、移除或接管它们。现有设备不构成 Astrion 虚拟屏的创建或所有权凭据。
- [双实例记录](identity.json)中两个同路径进程有不同的 PID 和创建时间，4 个窗口只有 1 种标题。排除一个进程后仅剩另一实例的两个窗口。退出前者后旧窗均消失，后者完整。此处只测合成进程，未覆盖真实 Electron 的所有子进程、辅助窗口及 HWND 被系统再次分配。Windows 原生端应持有进程创建时间、镜像身份和窗口生命周期。窗口授权与应用许可分别判断，不能只匹配标题、路径或 PID。对话受限范围的创建证据需另测单实例应用和代启动场景。
- [原生截图记录](native.json)中普通 `GetWindowRect` 为 516×359，DWM 可见边界和 PNG 都是 502×352，左边相差 7 px。移动缩放后可见边界和截图均为 570×402。原生按钮中心 UIA 回报 (182,195)，和控件矩形一致。已关闭的测试窗和故意不匹配的 PID 均被仓库 helper 拒绝。
- [Electron 记录](electron.json)中 WGC 图像与 DWM 一致，1× 为 526×353，1.5× 为 799×533。根据客户区原点和 CSS 中心乘设备比例，预测约 (179,297) 和 (265,430)，UIA 回报 (179,297) 和 (264,429)。第二组是强制 Electron 渲染比例，未更改系统 DPI。建议采集进程使用 per-monitor v2，以可见物理边界和实际帧尺寸映射裁剪点，窗口移动、尺寸或屏幕布局改变后废弃旧图引用。多屏负原点、混合系统 DPI 和跨屏拖动仍待实机验证。

### 2. 控件、菜单和输入

| 试验 | 本机结果 | 对设计的影响 |
|---|---|---|
| [WinForms 定向消息](targeted.json) | 3/3 选中 4 字符，中文、英文和 emoji 逐字一致，按钮每次只触发 1 次，滚轮 +120，拖动位移 120 px，原生菜单各打开和选中 1 次 | 只证明该夹具处理了消息。拖动是窗口内事件，不代表跨应用文件拖放。菜单是同线程独立 `#32768` 窗口，需绑定临时窗口和所有者 |
| [WinForms UIA](targeted.json) | 3/3 发现普通文本框、密码框和按钮。`ValuePattern` 写入由目标自身复核，`InvokePattern` 计数增量均为 1。调用后前台状态有变化 | 屏蔽密码值，不承诺控件调用保留原焦点。切到同 PID 另一个窗口后应中断旧操作 |
| [Electron 35.7.5](electron.json) | 1×、1.5× 默认均有 16 个节点，找不到页面编辑框和目标按钮。仅在自建测试应用中启用无障碍支持后，均得到 26 个节点、4 个编辑框匹配和 2 个同名按钮匹配，页面实际只有 2 个输入框和 1 个按钮。即时读值两次均未确认，稍后页面独立读值和点击计数都正确 | 树不全要报告，重名节点须消歧。对用户应用不能假定能启用辅助功能。动作后限时重新观察，避免未确认就重复点击 |
| [全局输入首测](native.json)、[延长回读](inputs.json) | `SendInput` 返回请求计数，但 Ctrl+A 选区仍为 0，Unicode 文本未匹配，绝对移动未命中，后续点击被挡住。延长回读后仍未通过 | 无法凭 API 返回值推断动作成功。这里没有验证真实全局点击、滚动、拖动或快捷键成功 |
| [诊断](diagnosis-uia.json)、[独立 Rust](rust-input.json) | Python 两轮均看到 Default 桌面，`SetCursorPos` 2/2 到位，`SendInput` 单字后长度不变，滚轮为 0。独立 Rust 两轮都看到控件焦点匹配但前台不匹配，均未发送 | 未确认全局输入失效根因，不能归因于权限、远控软件或系统。下一轮在用户主动激活的隔离窗口中核对原生消息到达、进程完整性等级和前台变化，不提升权限 |

### 3. 截图、自身保护和实时预览

- [合成窗口](synthetic.png)被红窗完整遮挡时，单窗 WGC 仍取到蓝色目标。屏幕采样对照只分析夹具内 10×10 区域，helper 在内存采集显示器后裁剪，未保存桌面画面。红窗开启 `WDA_EXCLUDEFROMCAPTURE` 后同一点变成下层蓝色。直接捕获被保护窗口约 5.5 秒后超时。Electron 测试窗 `setContentProtection(true)` 两档均回读 17，1× 直捕也超时。详见 [native.json](native.json) 与 [electron.json](electron.json)。
- 此开关作用在窗口上，会影响其他正常录屏或分享。它不具备 Mac 按一次采集排除当前进程的相同语义。不能静默对整个产品常开。应先按本实例及从属进程拒绝列举、引用、UIA、控制及单窗捕获。整屏输出须能证明自身全部排除，无法证明时拒绝该帧，保留单窗观察。尚未验证完整 Astrion 窗口集合和窗口新增竞态。
- 最小化后 UIA 仍列出 10 个节点，按钮中心变成 (-31916,-31916)，WGC 约 5.43 秒后超时，恢复后可采集。先核对 `IsIconic`、可见性、遮蔽状态和屏幕交集，最小化时快速报告。不能把任意负坐标直接判无效。
- 现有 `.cache/astrion-windows-helper.exe` 实测单次调用 6 次为 432.3–520.8 ms，中位数 459.85 ms，含进程、采集和 PNG 输出，未重新构建该二进制。该分支与本地主目录的 helper 和截图模块源码无差异。
- [常驻 Rust 探针](stream.json)在同一合成窗约每 30 ms 改一次文本。502×352 单路 2 秒编码 66 帧。1280×720 同源双路各开独立采集进程，约 2 秒各编码 66、67 帧，变化帧各 66（含首帧）。首帧从探针进入采集函数起 389–436 ms。包含 GPU 读回和 PNG 编码，不含桌面桥、前端解码和绘制。该短测不能推断复杂画面的最大帧率、持续资源消耗或整屏并发性能。建议复用采集会话，同源按订阅分发，队列只留最新帧。
- [本机 OCR](ocr.json) 对 [同一合成图](synthetic.png) 单次识别 en-US 18 ms、zh-Hans-CN 32 ms。英文读出 `WINDOW 4729`，中文还读到 `中 文 测 试`。小字存在漏读、误读。语言包应按运行时探测，提供原始文本和框，匹配时可规范化空格。结果仅用于定位候选。

## 源码接入建议（本轮未实施）

1. 沿用 [Rust 主任务校验](../../backend-rust/src/runtime/computer_use.rs) 和 [Electron 策略](../../desktop-electron/src/computer-use/policy.js)，保留 Agent、Asta 共享的工具、对话归属、接管、取消、逐步复核、截图回放。Windows 支持条件需同步覆盖 Rust、`src/platform.js`、主进程、`preload-view.cjs` 和设置入口。预加载中的语音入口与电脑操作当前同属 Mac 条件，要分别处理。
2. [windows.js](../../desktop-electron/src/computer-use/windows.js) 是通用窗口逻辑。在 [平台层](../../desktop-electron/src/computer-use/platform.js) 接入 Windows Cua Driver，沿用控件快照、元素令牌和动作投递。对项目专属的身份复核、预览和自身保护按实测需要补充原生能力。驱动按平台声明实际支持的扩展。停用和取消后不得继续派发。
3. 单独适配 [输入逻辑](../../desktop-electron/src/computer-use/input.js) 的 Cmd、粘贴、全局快捷键限制、菜单归属和前台交互提示。Mac 保留默认后台。Windows 明确允许前台的路径应报告实际投递方式。用户要求后台时，不能悄悄转为全局输入。每一步核对焦点、命中窗口和接管，失焦后停止，未确认时先重读。
4. 当前 [脚本宿主](../../desktop-electron/native/computer-use/Script.swift) 依赖 JavaScriptCore。Windows 需另验受限脚本执行、取消和逐步授权，不能直接放进主进程执行。虚拟显示器需要独立方案验证创建、移窗、归还与回收。未验证前应明确报告不支持。剪贴板竞争、UAC 和高权限窗口、锁屏切换、真正的多显示器、跨应用拖放和打包端到端都未覆盖。

## 回归与复现

在 Windows 原生 Node 22.14.0 运行 `node --test`，选择 `test/2026-12-17_ComputerUse集成/` 下 `policy.test.mjs`、`race.test.mjs` 和 `test/2026-12-19_实例隔离/instances.test.mjs`。30 项中 29 项通过。唯一失败是 [instances.test.mjs 第 146 行](../2026-12-19_实例隔离/instances.test.mjs#L146) 对 Unix 绝对路径的固定断言。单独以 `path.resolve`、`path.join` 构造 Windows 预期路径，4 项等价断言通过。原用例未修改，仍会失败。

本目录 Python 脚本使用 Windows x64 Python 3.12、pywin32、Pillow、.NET Framework 4 编译器，依赖主仓已有 helper 缓存。`electron_probe.py` 使用主仓 Electron，`stream_probe.py` 需要与 rustc 匹配的 Windows helper release 依赖缓存。建议在无其他输入的测试桌面逐项运行。每次仅启动临时夹具，部分测试会尝试移动鼠标或切换焦点。重跑会写入对应结果文件。

```powershell
python -B probe.py
python -B targeted.py
python -B diagnose.py
python -B input_check.py
python -B identity.py
python -B electron_probe.py
python -B stream_probe.py
powershell -NoProfile -File ocr.ps1
```

`native.json` 为首次测量。更新回读计时后全量重跑输出 `native-retest.json`，设置进程环境变量 `INPUT_ONLY=1` 时只跑输入对照并写 `inputs.json`。`diagnosis.json` 和 `diagnosis-repeat.json` 记录初版无 UIA 的激活失败，当前 `diagnose.py` 测 UIA 后的对照。所有定量结果限本次机器和样本。
