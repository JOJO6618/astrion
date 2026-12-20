# Astrion Computer Use

## 电脑操作开发约束

对应 `AGENTS.md` §32。macOS（Apple Silicon arm64、Intel x64）和 Windows x64 桌面端的 Agent 与 Asta 共用单一 `computer_use` 工具。出厂默认关闭，窗口控制范围默认完全，投递默认后台。受限模式按具体窗口创建证据判断，应用许可单独校验。既有 `browser_*` 工具保持独立。

- 电脑操作不走审核智能体。`run_script` 和 `run_steps` 的每一步都复用单步权限校验及应用授权。禁止将整段脚本直接交给具备操作权限的驱动执行。Windows 仅在独立普通权限进程使用 Cua QuickJS。
- macOS 不隐式转前台。`move_pointer` 仅由 `delivery` 选择真实或后台移动。前台键鼠期间 Esc 只接管当前窗口，交还后不得重放旧输入。
- Windows 单窗省略投递模式时，只有驱动明确拒绝后台且建议前台才可对单步复核并改投一次。显式后台禁止改投，未确认结果禁止重发。用户通过受管界面或对应平台的 Esc 接管，交还只走受管界面。两路预览只读，主动截图独立保存和回放。
- 自身保护（方案 B）永久适用于发起操作的实例，依据主进程、当前 Electron 进程清单与所属原生助手识别。只可知道自身正在运行，禁止取得其窗口列表、引用、标题、状态、控件树或图像，禁止控制自身和从属窗口。其他独立实例即使同名、同 Bundle ID、同应用路径，也按普通应用范围和授权处理。
- macOS 整屏采集由 ScreenCaptureKit 按进程排除本实例。Windows 单窗禁用桌面像素回退。整屏使用 WGC，受保护和未共享区域在原生助手内遮罩。桌面观察与真实键鼠一次授权，应用控制另验。管理员级应用授权涵盖普通操作，反向不继承。独立高权限 Cua 按需启动，随本实例退出，UAC 始终由用户本人处理。桌面输入绑定显示器、一次性截图与目标窗口，派发前由定制 Cua 再验命中或焦点。
- 启动只接受可信目录引用或唯一标识。启动转交候选不继承许可或窗口归属。

## Windows x64

本机桌面 Agent 和 Asta 可在输入栏开启电脑操作。授权、只读、接管、会话隔离和逐步执行与 macOS 共用。Windows 系统权限由当前登录会话决定。锁屏、最小化或身份失效时停止对应窗口输入。浏览器沿用独立工具。

- [原生助手](../desktop-electron/native/windows-helper/src/computer_use.rs)通过进程创建时间、路径、PID 和 HWND 绑定目标，排除本实例进程及所属窗口。显示器与 DWM 边界使用物理像素。WGC 单窗预览持续核对身份，OCR 使用本机语言包。窗口截图由定制 Cua 提供，禁用桌面裁剪和显示器复制回退。
- [投递逻辑](../desktop-electron/src/computer-use/windows-delivery.js)默认尝试后台。只有明确拒绝且代码为 `background_unavailable` 或 `background_occluded`、建议前台时，才复核并尝试一次前台。显式模式不改投。可能短暂移动指针、切换焦点。前台滚轮在控制器及驱动派发前都核对落点。若用户已切走或接管，不抢回前台。未确认效果的操作需要回读。
- [应用目录](../desktop-electron/src/computer-use/windows-apps.js)合并 Cua、当前用户的开始菜单、AppsFolder、包清单、用户和公共桌面及程序菜单的本地链接和运行实例。固定的只读 PowerShell 查询不拼接模型内容。目录缓存 90 秒，支持刷新、来源错误、分页和独立启动引用。包入口须有完整 AUMID 和公开注册证据。普通 exe 使用核验后的实际路径。只允许有限格式的简单参数以及空目录或 exe 所在目录。复杂链接、维护入口和无法核验的入口不可直接启动。拒绝直接传 `.lnk`。转交候选不能授予所有权。
- [桌面操作](../desktop-electron/src/computer-use/windows-desktop.js)使用 `display_ref` 选择物理显示器，WGC 连续预览和独立按需快照共用[原生遮罩](../desktop-electron/native/windows-helper/src/computer_use/desktop.rs)。桌面观察和键鼠合并授权，支持本对话或以后都允许。许可与显示器接口、布局和获准的应用身份绑定，新应用仅在刷新扩大范围或获得应用许可后可见。遮罩在宿主原生进程内部、编码前执行，并非操作系统级排除。画面变化时清除缓存。关闭共享或撤权终止预览。浏览器窗口按常见程序名遮罩，网页继续走浏览器工具。
- 桌面操作仍须核对具体应用许可。只接受新鲜的一次性 `capture_ref` 和具体窗口引用，裁剪图坐标按原点还原后只换算一次。控制器串行派发，动作前复核显示器、布局、控制范围、局部图像、命中或键盘焦点。定制 Cua 在输入线程验证原生实例、子句柄和物理坐标。桌面键鼠操作时 Esc 可接管。派发时在本机临时目录创建随机命名的空目录，只在本动作有效。撤销时移除，驱动在各次投递前检查，拖动取消后先松开按键。未确认动作回读后再决定下一步。锁屏或系统切换导致光标读取失败时仍允许获取窗口清单，禁止真实桌面输入。
- 同一会话切换到单窗会停止桌面预览并作废截图，保留已批准的桌面观察和键鼠许可。单窗面板可撤销桌面授权。停止共享同时撤销该显示器对当前对话生效的桌面许可，包括该显示器的长期许可。关闭工具会终止活动共享，设置中可单独撤销持久授权。`refresh:true` 仅在请求扩大共享范围时再次询问。重叠矩形仅用于限定候选，实际命中由 `WindowFromPoint` 与根窗口决定。授权前后核对重叠点的子窗口和实例，随后交由 Cua 执行。
- Windows 启动后优先核对 Cua 的进程和窗口回执。桌面暂时不可用时在回执后 15 秒内等候恢复，超过时限可继续 `list` 或 `wait_for`。本会话保留最近一次未确认启动的线索两分钟。新建进程的同目录线索仅供观察，不确认启动成功或授予控制权。运行窗口按名称、exe、包标识、标题和已缓存的目录别名搜索。`input_blocked: elevation_required` 表示目标完整性级别高于当前内嵌驱动，跨权限输入停止，用户本人操作。原始驱动错误只透传已知诊断码。单纯发现或激活已有窗口不能证明之前的双击生效。
- 管理员窗口标记 `administrator:true`。管理员应用授权包含该应用普通操作，普通授权不能升级。许可绑定可执行文件路径和文件身份，文件更换后重新确认。首次受权输入由 [Windows 助手](../desktop-electron/native/windows-helper/src/computer_use/elevation.rs) 请求 Windows 系统确认。只能由用户操作 UAC。被拒绝时返回 `uac_cancelled`，`admin_ready_reobserve` 表示本步未派发。单窗输入（含直接按键和文本）要求当前管理员会话已取得目标窗口相同版本的快照，桌面输入要求重新获取一次性截图。仅支持同一 Windows 用户 SID 的提升。仅观察不拉起高权限驱动。后续按对话隔离 Cua 会话，每次复验应用权限、控制范围和实际窗口。管理员级操作限同一窗口，普通程序仍走普通驱动。主程序完全退出或中继断开时回收独立驱动。
- `move_pointer` 仅移动和停留。单窗接受控件或截图坐标，桌面绑定一次性截图和窗口。设置中的「指针动画」决定悬停移动时间（开 175 ms，关 0 ms），与预览是否可见无关。预览在派发时同步启动。`hover_ms` 为到达后停留时间，默认 500 ms，允许 0–5000 的整数。后台沿用 Cua 的子窗口定位和 `WM_MOUSEMOVE`，前台与桌面复用 `move_cursor_desktop`。真实路径只投递落在目标窗口内且连续可达的末段，途中接管、遮挡或窗口变化时停止。到达后不移回，不发鼠标按键。回读窗口或桌面后再判断是否出现新菜单。见[悬停回归](../test/2026-12-20_WinHover/README.md)。
- `run_script` 在独立的普通权限 Cua QuickJS 进程执行。启动前检查与主程序继承相同令牌的助手，完整性为高或无法确认时拒绝启动。模型仅能通过 `desktop(action, arguments)` 提交动作。与 macOS 的 JavaScriptCore 共用 [单步分派](../desktop-electron/src/computer-use/controller.js)，不调用审核智能体。逐步检查应用授权、当前控制范围、只读、取消和接管。子步骤不得嵌套批次或覆盖投递方式。首次 UAC 成功仍要求重新观察。超时、拒绝或取消后保留 `completed`，不自动回滚。默认 30 秒和 100 步，上限 120 秒和 500 步。Windows 引擎内存 32 MiB，栈 1 MiB，脚本 UTF-8 上限 64 KiB，单步请求和最终值各限 512 KiB。
- `select_text` 通过 [Cua 选区模块](../desktop-electron/native/computer-use/cua/windows_select.rs) 定位 UIA 文本控件。标准 Edit 和已识别的 Unicode RichEdit 20W、50W 使用原生选区消息，RichEdit 的段落换行按一个 `\n` 计。其他文本控件使用 TextPattern。可选择全部、文字第 N 次出现或 UTF-16 范围，返回 `location,length` 和核验状态。按当前窗口和实例限制，不读取密码字段，不模拟按键或使用剪贴板。文本上限 1,048,576 个 UTF-16 单位。仅省略控件引用时才自动定位。找不到文字或范围无效等明确未派发的业务拒绝保留当前驱动和快照引用。控件不支持或端点无法匹配时停止，不更换目标。见[脚本与选区测试](../test/2026-12-20_WinScriptSelection/README.md)。
- Windows 支持 `run_steps`、单窗拖动和同屏桌面拖动。不开放虚拟屏、跨屏拖动或切换全屏。详见 [Windows Electron](windows_electron.md)、[单窗验证](../test/2026-12-19_WinComputerIntegration/README.md) 与 [桌面验证](../test/2026-12-19_WinDesktopIntegration/README.md)。

## macOS

本页记录本机 macOS 桌面版（Apple Silicon 和 Intel）的使用方法、权限边界和实现决定。产品验收见[集成报告](../test/2026-12-17_ComputerUse集成/README.md)，模型调用参数见[内置技能](../agentskills/computer-use/SKILL.md)。[设计评审稿](../test/2026-12-16_ComputerUse驱动对测/computer-use-full-design.md)保留方案形成时的状态与上游接口映射。

## 从哪里开始

**测试版和正式版共用桌面数据，请用 `⌘Q` 退出当前版本后再打开另一版。** `Astrion Computer Use.app` 的 macOS 应用标识仍为 `com.astrion.computeruse`，与正式版 `com.astrion.desktop` 分开管理系统权限。最新本机测试包见[独立签名测试版](#独立签名测试版)，资料范围见[共用桌面数据验收](../test/2026-12-17_电脑操作共用桌面数据/README.md)。

1. 退出正式版和正在运行的旧测试版，打开此次构建的 `Astrion Computer Use.app`。已有桌面对话、工作区和模型配置会直接复用，改动也会写回同一份数据。旧测试版单独保存的资料不自动合并。无需替换正式版。
2. 在测试版打开 **设置 → 电脑操作 → 系统权限**。辅助功能用于读取控件和操作窗口，屏幕录制用于截图和预览。对每项「未授权」点 **打开授权**，把独立小窗里的应用图标或名称拖进 macOS 系统设置的对应列表，打开 `Astrion Computer Use` 旁边的开关。若列表中已有该应用，直接检查开关即可。若系统提示重新打开，只需重启测试版。回到「电脑操作」确认两项都显示「已授权」。
3. 普通 Agent 在输入栏点 **＋ → 电脑操作**，Asta 点 **＋ → 开启电脑操作**。当前对话用一个开关管理全部 30 项动作，出厂默认关闭。设置里的「新对话默认开启」只决定后续新会话的初始值。即使关闭，模型也会收到完整工具定义。当前开关决定能否执行，切换后模型会在下次请求收到状态通知。
4. 仅观察时不申请应用控制权限。首次控制符合范围的窗口时，普通 Agent 和 Asta 都会从输入栏上方展开审批面板。核对应用名称、标识和完整路径后，选择「不允许」「本对话允许」或「以后都允许」。收起面板会保留待处理请求。普通对话在状态栏点「待审批操作」恢复，Asta 在输入栏上方点同名入口。可在「设置 → 电脑操作 → 应用授权」撤销许可。即使长期授权，受限模式也只允许控制本对话有创建证据的窗口。
5. 仅开启电脑操作不会展开右侧快捷窗口。当前对话有可预览的目标窗口或虚拟屏时才显示「电脑操作」卡片，遵循快捷窗口的自动展开偏好和空间限制。手动隐藏悬浮窗后，只要目标仍然有效，就能从卡片重新打开。没有卡片时，可从输入栏「＋」创建首块虚拟屏。创建时可选分辨率和 HiDPI，已有屏幕仅显示逻辑分辨率。每块屏幕的更多菜单列出可移回或接管的窗口。Asta 保留手动管理入口。

首次试用可以让智能体只检查权限，再新开一个计算器实例，计算 2 加 3 并读回结果。受限模式下已有同名实例或目标不明确时，先核对窗口清单。不要让测试任务关闭正在编辑的文档。

### 看画面、拿回窗口与停止任务

| 操作 | 实际效果 |
| --- | --- |
| 显示操作悬浮窗 | 平时只看应用画面。悬停时外框向四周展开，顶部在画面上方露出标题、接管和关闭按钮。拖动画面或标题可移动，单击画面切换大小，直接拖右下角等比缩放。显隐按对话记忆。软件指针仅画在这里。 |
| 在独立窗口中打开 | 固定观看选中的整块虚拟屏。重复打开会前置已有窗口并检查采集。关闭悬浮窗不停止独立预览，关闭独立预览也保留虚拟屏及悬浮窗。 |
| 移回桌面 | 从虚拟屏的更多菜单选择具体窗口。移动后保留虚拟屏和原来的控制归属。智能体下次操作需重新核对窗口。 |
| 前台键鼠期间按 Esc | 停止当前动作及所属批次或脚本，接管本次操作的窗口。窗口留在原处，其他窗口仍可在后台工作。 |
| 点击「接管操作」 | 先阻止智能体继续输入，再尝试移回物理屏并激活。用户在真实应用中操作。移回或激活失败时仍保留接管。 |
| 交还给智能体 | 从悬浮窗顶栏或卡片标题旁的菜单交还。没有卡片但仍有待交还窗口时，可用普通对话输入栏「＋」内的交还菜单。旧输入不重放，后续操作依据新的观察结果。 |
| 停止任务或关闭工具 | 中止相关操作，不自动退出目标应用。关闭工具后仍能管理未归还的窗口和显示器。 |
| 移除虚拟屏 | 逐窗移回并复查。仍有窗口时保留屏幕。已删除会话若留下屏幕，进入设置里的「已删除对话保留的虚拟屏」，确认后点「移回窗口并移除屏幕」。 |

两种预览能同时显示、分别关闭。画面都只读，不转发点击、键盘、滚轮、粘贴或文件拖放。接管后同样如此。预览只在本机传输，不录制、不自动附给模型。主动截图及其后续回放另走下文的媒体通道。

## 谁能观察，谁能操作

- 仅普通 Agent 和 Asta 的本机主任务使用该工具。Chat、Quick Chat、子智能体和远程工作区目前均不接入。远程绑定变化时拒绝旧调用。定时触发仍取执行时目标对话的有效配置，计划本身不赋予电脑权限。
- 工具开关、Astrion 的只读限制、窗口控制范围、应用许可、投递方式和用户接管分别判断。只读或计划模式下，写操作被拒绝。macOS 授权仍须有效。
- **完全**为默认范围。应用获准且目标身份可信时，可操作用户或其他对话打开的窗口。**受限**只允许操作本对话有创建证据的窗口。两档观察能力一样，都可以列出、连接、读控件、查找、观察窗口或屏幕。受限模式不会隐藏用户窗口内容。**例外：Astrion 自身始终受保护，见下节。**
- 选择窗口、截图、取得长期许可、移入虚拟屏均不产生窗口所有权。已经接管的窗口对所有对话保持受保护状态。窗口关闭、调整、移动、正常退出和强退受同一策略约束。退出与强退要检查整应用的受影响窗口，全应用菜单和组合键也需检查。强退无额外开关或第二层审批，可能丢失未保存内容，需明确强退意图。
- 两档均支持共享剪贴板和本对话虚拟屏，无额外专属开关或审批。粘贴还要有目标窗口的控制权。读剪贴板默认只取类型和变更计数，需要正文才传 `include_text`。写入会覆盖共享内容，无法保证恢复延迟提供的数据。移除虚拟屏只允许本对话创建的屏，涉及移窗时继续检查窗口权限。
- 屏幕是同一登录会话中的扩展显示器。应用进程、剪贴板和部分焦点仍共享。将窗口移入虚拟屏不隐藏应用，也不保证点击 Dock 图标就能移回窗口。

### Astrion 自身保护

Computer Use 可以知道发起操作的 Astrion 实例正在运行，但不能观察或控制它及其从属窗口。此规则永久生效，应用长期授权、窗口范围和[沙箱数据目录开关](agents_details/permission_and_sandbox.md)均不能解除。独立运行的另一个 Astrion 即使同名、同 Bundle ID、同安装路径，也按普通应用的窗口范围和许可处理。`browser_*` 照常操作网页。

- [桌面进程清单](../desktop-electron/src/computer-use/platform.js)在每次启动原生宿主前合并本实例主进程、`app.getAppMetrics()` 返回的进程和仍在运行的原生助手 PID。[原生宿主](../desktop-electron/native/computer-use/SelfProtection.swift)加入自身和直接父进程，结合真实父 PID 与包内可执行文件位置识别刚启动的助手。窗口操作复核进程启动身份。[桌面策略](../desktop-electron/src/computer-use/self-protection.js)使用主进程 PID 和原生归属标记。
- `list` 对当前实例只保留名称、应用标识和空窗口列表。标题匹配先排除受保护窗口。对已有引用的观察和控制直接返回 `self_window`，不弹授权。重新核对时若发现目标受保护，清除当前连接、元素和画面缓存。步骤与脚本逐次执行相同检查。
- 选择已运行的另一个实例时使用其实际窗口或应用引用。`launch_app` 的 `bundle_id` 或 `launch_ref` 解析到本包或命中本实例时拒绝启动，避免单实例锁把焦点交回自身。
- 保护范围包括连接、控件树、单窗截图、键鼠、菜单、拖放两端、启动、退出和窗口管理。虚拟屏上仍有受保护窗口时，移除与自动回收都会保留该屏，避免间接移动窗口。
- [整屏采集](../desktop-electron/native/computer-use/Screen.swift)用 ScreenCaptureKit 按进程排除当前实例及其助手，保留其他实例。生成截图前后复核可见窗口归属，发现遗漏就丢弃画面。单窗预览只接受已核验的外部窗口。

验证范围见[实例隔离验收](../test/2026-12-19_实例隔离/README.md)。

## 模型工具协议

支持的本机主对话在开关两种状态下都声明同一份 `computer_use`。开关关闭时连 `status` 也返回 `computer_disabled`。先读取初始状态和最新一条电脑操作通知。状态尚未确认时等待确认。工具定义不会授予操作许可。

唯一工具 `computer_use` 要求 `action` 和对象形式的 `arguments`，可选 `intent` 和 `delivery`。模型应省略 `delivery` 或填 `background`。只有用户明确允许前台或当前操作确实必须在前台完成时才可指定 `foreground`。后台失败应重新观察，虚拟屏同样共享焦点。`run_steps` 和 `run_script` 整批沿用外层投递方式，确需前台的步骤单独调用，之后恢复后台。此规则写入工具和技能说明，执行层仍默认后台，不自动升级或延续。已有网页操作走原有 `browser_*` 工具。

```json
{"action":"list","arguments":{"app":"TextEdit"},"intent":"定位文本编辑窗口"}
```

| 用途 | 动作 |
| --- | --- |
| 诊断、选择 | `status`、`list`、`connect` |
| 应用 | `launch_app`、`quit_app`、`force_quit_app` |
| 窗口、显示器 | `control_window`、`set_window_frame`、`list_displays`、`virtual_display` |
| 观察 | `snapshot`、`find`、`take_screenshot`、`wait_for` |
| 指针 | `get_cursor_position`、`move_pointer`、`click`、`drag`、`scroll` |
| 输入、选区 | `type`、`press_key`、`select_text`、`paste` |
| 控件与菜单 | `set_value`、`perform_action`、`invoke_menu` |
| 共享剪贴板 | `clipboard_read`、`clipboard_write` |
| 连续执行 | `run_steps`、`run_script` |

通常按 `list → connect → snapshot → 操作 → 回读` 执行。连接只选目标，系统前台单独报告。快照中的 `elements` 可提供控件引用，`observations` 还包含计算结果等只读静态文字。注意 `truncated` 和 `degraded`，空树无法证明界面为空。`find` 也能对最近的截图进行 Vision 文字或矩形识别。矩形只表示候选位置。窗口标记 `delivered` 与 `continue` 不改变控制权。

### 如何理解回执

| 返回值 | 解释与处理 |
| --- | --- |
| `verified` | 读取已返回或动作取得对应证据。仍按所需业务结果检查字段，例如 `exited`、`display_verified` 或 `condition`。 |
| `dispatched_unverified` | 已进入派发阶段，实际效果仍不确定。先读回计数、选区、值、窗口位置等，再决定下一步，避免重复输入。 |
| `reobserve_required` | `click` 或经点击执行的 `perform_action` 遇到 `target_occluded`、`tool_invocation_failed` 时保留失败，标记 `menu_may_be_open` 和 `dispatched_unverified`。该窗口旧控件、截图引用和快照失效。先取新快照，不重发原动作。 |
| `not_dispatched` | 本步未派发。包括菜单预检拒绝及 `user_busy`。先处理用户活动、权限、取消、身份变化或参数问题。批次之前的步骤可能已生效。 |
| `window_changed`、`stale_element`、`expired_capture`、`stale_or_invalid_capture` | 重新列窗、连接、获取快照或截图。不要沿用旧坐标。 |
| `user_in_control`、`window_out_of_scope` | 停止对目标写入。接管须由用户明确交还，受限窗口不能靠重连或反复申请越权。 |
| `clipboard_write_unverified`、`clipboard_changed` | 新内容没有可核实的变更，或在粘贴前又发生变化。停止派发粘贴快捷键。计数变化只能说明剪贴板发生过写入，无法证明所有并发写入者的身份。 |

`run_steps` 最多 64 步、60 秒，支持前置 `wait_for`、每步最多 4 个 `expect` 和最后的 `observe`。等待条件区分 `satisfied`、`not_satisfied`、`unknown`。批次失败返回 `completed`、`remaining`，不会撤销已发生的动作。`run_script` 每次新建独立脚本进程，macOS 使用 JavaScriptCore，Windows 使用 Cua QuickJS，经 `desktop(action, arguments)` 逐步回调同一分派器。默认 30 秒、100 次调用，上限 120 秒、500 次，脚本最多 65,536 个 UTF-8 字节。限制内存，不注入 Node、网络、环境变量、文件或 Cocoa 绑定。无共享 REPL、`js_reset` 或录制入口。两类连续执行都不能嵌套批次或在子步骤改变投递方式。

## 实现决定与依据

### 测试版身份和 macOS 系统权限

- [产品入口](../desktop-electron/src/desktop-product.js)识别包内 `astrionComputerPreview` 标记。常规启动沿用[正式桌面数据设置](../desktop-electron/src/rundata.js)，优先采用 `ASTRION_DESKTOP_DATA_ROOT`，其次读取 `~/.astrion/rundata_settings.json`，默认根为 `~/.astrion/astrion-desktop`。Electron 沿用 `astrion-desktop-electron` 资料和单实例锁，快捷对话使用原有配置。测试版不通过正式更新安装器覆盖正式版。并行测试时显式指定 `ASTRION_COMPUTER_PREVIEW_ROOT` 绝对路径可使用[独立测试资料](../desktop-electron/src/computer-use/preview-profile.js)，自动化必须使用隔离资料。
- [设置外壳](../static/src/components/settings/SettingsShell.vue)提前挂载支持电脑操作的分区，用 `v-show` 切换。偏好和系统权限分别查询。分区可见时才检查辅助功能和屏幕录制，切回应用后复查。等待结果时保留原卡片和已有状态，丢弃过期响应。首次检查失败显示「尚未确认」，后续刷新失败标明上次结果，重新确认后才清除异常。授权面板打开失败单独通知。
- 电脑操作的预览、菜单和设置遵循 [DESIGN.md](../DESIGN.md) §2.9、§3 第 19 条和 §6.11。接管和交还复用同一个标题栏按钮，停止提示只在当前画面内显示。无快捷卡片时，「＋」菜单中的交还入口与电脑操作开关同行。状态刷新失败保留上次目标，通知结束后在卡片或菜单原行提供详情与重试。见[隔离交互测试](../test/2026-12-19_电脑操作反馈稳定性/feedback.test.mjs)。
- [主进程](../desktop-electron/src/computer-use/permissions.js)仅接受受管设置页发起的两种授权请求。[原生浮窗](../desktop-electron/native/computer-use/PermissionPanel.swift)从父进程读取应用包路径并核对可执行文件，主进程再与自己的真实路径比对。校验通过才打开对应系统设置页。拖动图标或名称会提供当前 `.app` 的文件 URL，普通剪贴板不受影响。用户在 macOS 中决定是否授权。切换权限、关闭所属视图或复查确认该项获准时收起对应小窗，旧请求不能关掉新开的窗口。

### 任务身份和应用许可

1. **按执行位置划分职责。** [Rust 适配器](../backend-rust/src/runtime/computer_use.rs)核对运行中主任务、工作区、执行根、对话、只读状态、架构及远程绑定。[状态同步](../backend-rust/src/runtime/computer_use/state.rs)在首次冻结或压缩重建时读取初态。每轮请求前比较已通知状态，整批工具结果回填完再插入紧凑的 `user` 通知。通知和基线同事务保存。旧冻结对话缺少基线时补一次，普通切换不重写 system。派发和后续步骤都核对真实开关，取消会通知桌面侧。
2. **沿用桌面凭据桥。** [本机端点](../desktop-electron/src/browser/ai/endpoint.js)先校验 `x-astrion-browser-token`，再分发 `POST /browser/computer/{probe,call,cancel,release}`。网页浏览器原有操作保留。模型不能指定原生 PID、窗口号、宿主会话或调用用户管理命令。
3. **真实身份由 Electron 主进程持有。** [入口](../desktop-electron/src/computer-use/index.js)和[策略](../desktop-electron/src/computer-use/policy.js)管理本机 `userData/computer-use.json`，以 0600 临时文件原子替换。用工作区和对话的二元组标识会话。默认值按创建时刻取历史记录，新对话页的临时选择用工作区绑定的一次性随机票据 `computer_use_draft` 传递。授权与开关可持久化，窗口归属和显示器实例保存在本轮桌面进程中。
4. **授权绑定实际应用。** 以 bundle ID 与应用包路径共同判断。「本对话允许」跨消息、任务、压缩和重开同一对话保留。「以后都允许」在同一用户资料下跨对话及工作区保留。撤销和控制范围变更中断待执行操作。输入栏面板等待决定时仍可接管。`computer:manage` 和 `computer:event` 供受管视图使用。授权决定核对当前可见视图、会话和随机请求 ID。全局配置、系统权限入口与遗留屏幕恢复还须来自设置页。
5. **窗口身份独立于应用许可。** 用 PID、启动时间、应用路径和窗口号区分进程重启与窗口复用。直接启动的夹具可能缺少稳定的 LaunchServices 时间，优先用 `sysctl` 读取进程启动时间。仅在新实例、唯一真实 AX 窗口、对应文档均可验证时认领。应用恢复多份文档、复用已有窗口或缺少证据时保留观察能力。仅在 AX 核对后排除无标题、不可见的辅助表面。隐藏的菜单栏副本还要匹配屏幕顶边、全宽和不超过 40 点的高度。

### 为什么分别处理输入、显示器和预览

- **驱动。** [驱动对测](../test/2026-12-16_ComputerUse驱动对测/README.md)中，Cua Driver 0.76.3 在首次后台中文输入和应用重启后原连接定位上分别通过 3/3、2/2。每对话启动独立 `cua-driver mcp --direct --embedded`，禁用遥测，空闲 15 分钟清理。首次握手核对 `0.76.3`、`serverInfo.astrionMenuFocus = 1`、`serverInfo.astrionClick = 1` 和 `serverInfo.astrionMacInput = 1`，不匹配即报 `driver_version`，每次响应另核对请求编号。受限脚本、批次、剪贴板和原生动作都经 [Controller](../desktop-electron/src/computer-use/controller.js) 逐步复核。
- **虚拟屏。** [实机记录](../test/2026-12-17_ComputerUse实机/README.md)中，上游同进程的另一个命名会话可以移除别人的屏，1440 × 900 请求也两次落成了 1280 × 800，且没有满足需求的 HiDPI 开关。产品改由 [Display.m](../desktop-electron/native/computer-use/Display.m) 每屏独立进程持有。以进程、所属会话、屏幕 ID、随机序列号和 UUID 核对身份。回读在线、非镜像、逻辑尺寸、缩放和像素信息，模式不匹配时回收。UI 提供 1280 × 800、1440 × 900、1920 × 1080，均有 1× 与 2×。动作默认 1920 × 1080、2×，逻辑宽 800–3840、高 600–2160，总像素不超过 1700 万。
- **双向移窗。** [窗口管理](../desktop-electron/src/computer-use/windows.js)按交叠面积选主要屏幕，并列出所有相交屏幕。无交集保留 `unknown`。`control_window` 的 `move_to_display` 接受 `physical`、`virtual` 或具体 `display_ref`。只有本会话恰有一块虚拟屏时才可按 `virtual` 自动选择。自动移回先找原物理屏，再找主物理屏及其余物理屏。显式指定的屏失效时报告失败。首次从物理屏移出记住位置、尺寸及最小化状态，目标落点限制在可用工作区，移动后重新读取边界和实际显示状态。到达目标屏和精确匹配几何位置分别报告。全屏窗口可能要先退出全屏。
- **坐标。** 桌面和 AX 以逻辑点表示，允许负原点。单窗截图以实际 PNG 像素表示。先加裁剪偏移，再除以原图宽高得到归一化坐标，映射到窗口逻辑边界。小窗只按预览比例绘制。主屏和虚拟屏都为 2× 时，同一个 360 × 218 点的窗口可能分别返回 720 × 436 和 360 × 218 的截图。[两次点击](../test/2026-12-17_ComputerUse实机/retina.json)都通过独立计数回读。整屏截图只用于观察。换窗、重新观察及布局变化后分别核对控件、截图与几何版本。
- **移除前核对。** macOS 建屏时可能把原本在所有屏幕外、不可见、无标题且没有操作或归属记录的表面移入新屏范围。只在这块屏的管理清单中排除它们，显示、重新出现、接管或取得控制记录后失效。其他隐藏的无标题候选按应用实例查询 AX 窗口编号，不读取文档内容。编号不完整或查询失败时保留候选。快捷菜单、移除和遗留屏计数共用此判断。全局几何清单和输入检查独立保留。
- **并行预览。** [Screen.swift](../desktop-electron/native/computer-use/Screen.swift)从 ScreenCaptureKit 接收 BGRA 完整帧。单窗用透明 PNG 保留原生轮廓，整屏用 JPEG。[每路订阅](../desktop-electron/src/computer-use/capture-stream.js)独立持有辅助进程、心跳与重试计时器。首帧依次建立，避免并发启动触发 `-3805`。停止时先关闭标准输入，留给原生程序 1.5 秒正常停流。系统中断如 `-3821` 退避重连，权限拒绝、用户终止或目标变化不自动重试。独立窗使用隔离 preload 和 CSP。
- **画面连续性。** [悬浮预览](../desktop-electron/src/computer-use/floating-preview.js)只按窗口身份、尺寸与该屏缩放判断采集来源。新建无关屏幕不重启流。相同窗口重新建流时保留最后画面，切换来源、会话或明确停用时清空。每个订阅最多保留一张待解码图和一张最新候选图，旧确认不能放行新来源。输入坐标仍按完整桌面布局校验。
- **预览交互。** [悬浮窗](../static/src/components/computer-use/ComputerSurface.vue)为外框预留顶部 38 px、其余三侧各 6 px。展开与收回期间保持画面原位，标题区始终位于画面之外。缩放角仅保留透明热区和系统光标。状态层不参与内容尺寸计算。[动画](../static/src/components/computer-use/usePreview.ts)按序号取最新位置，重新可见时按经过的时间续播或直接显示终点，尊重减少动画设置。
- **软件指针与拖动。** 点击等坐标输入默认不等待预览。启用指针动画且目标小窗可见时，先等指定视图报告指针到达，超时或中断不继续派发，实际输入前复查窗口与权限。`move_pointer` 独立执行原生移动，不等待小窗。Cua 的 embedded 模式无法提供原生 overlay。后台单窗拖动用已实测有效的 Cua 24 段路径，指针按派发起点和同一时长同步，无逐个系统事件的时间戳。取消或断线时尝试定向抬键。前台跨窗拖动由 [Drag.swift](../desktop-electron/native/computer-use/Drag.swift) 分段处理并配对抬键。
- **点击特效。** 在桌面端「设置 → 电脑操作 → 点击特效」中可选短线或圆环，默认短线。偏好保存在本机，普通 Agent 与 Asta 共用。原生驱动每次发出目标鼠标按下或控件按压时[通知悬浮窗](../desktop-electron/native/computer-use/cua/README.md#点击信号)。真实输入无需等待特效结束，悬浮窗也无需等待最终回执。[指针和扩散](../static/src/components/computer-use/pointerFeedback.ts)按该次按下的时间戳抵扣传输延迟。连击按请求号和按下序号去重，每次扩散留在各自落点独立播完。按下前拒绝不触发特效，按下后回读失败保留反馈，操作结果以实际回执为准。切换窗口、隐藏或特效过期后不补播，系统启用减少动态效果时不播放。
- **数据通道。** 主动 `take_screenshot` 或 `include_screenshot` 返回的 PNG 由 Rust 在当前执行根内落盘，排除结果自报的媒体路径和引用。可信引用经[媒体回放](../backend-rust/src/tools/media.rs)交给支持图像的模型，当前轮避免重复附图。主动截图和工具结果可能随请求发给所选模型，注意先限定目标和区域。
- **会话清理。** [存储删除](../backend-rust/src/runtime/store.rs)成功后异步通知 [release.js](../desktop-electron/src/computer-use/release.js)，数据库锁不等待桌面 I/O。删除本会话许可、停止订阅和驱动，保留长期许可。自动移窗只处理本会话有依据的窗口，检查时及派发前均尊重接管。无法确认归属、出现新窗口或归还失败时保留屏幕给用户处理。设置页显式恢复会重新核对屏幕身份。退出桌面壳时结束持屏辅助进程，屏幕资源不跨进程持久化。

### macOS 指针与单窗接管

`move_pointer` 接受控件中心或当前窗口的截图坐标。只有 `delivery: "foreground"` 移动系统指针。省略 `delivery` 或指定 `background` 时，向目标应用和窗口发送定向移动事件。旧参数 `real` 不改变投递方式。后台失败先重新观察，不自动改投前台。整屏截图只能用于观察。

[指针移动](../desktop-electron/native/computer-use/Pointer.swift)和预览同时开始。「指针动画」开启时按 175 ms、12 段计算路径，关闭时直接到达。真实移动只走最后一段连续命中目标窗口的路径，逐步复核进程、窗口、边界和落点。用户移动鼠标或按住按钮时停止。到达后按 `hover_ms` 停留，默认 500 ms，可设为 0–5000 的整数。移动不会点击或返回起点。`pointer_arrived` 仅表示完成移动，调用方须重新观察菜单或提示是否出现。

[Esc 接管](../desktop-electron/src/computer-use/mac-input.js)只在前台键鼠即将派发时注册。观察、等待许可、后台动作及向应用单独发送 Escape 时不拦截。无法注册则拒绝本次前台输入。接管时取消本次调用及剩余步骤，保留[已按下按键的释放路径](../desktop-electron/native/computer-use/cua/README.md#单窗输入中断)。同一窗口在其他对话也受保护，其他窗口的独立请求继续执行。交还后旧的排队输入仍失效。

### macOS 应用发现与启动确认

`list` 使用 `include_installed:true` 合并[应用目录、运行实例、Spotlight 和 LaunchServices](../desktop-electron/native/computer-use/Applications.swift)，以规范路径区分同一应用的多份安装。`app` 能匹配中英文名称、文件名、可执行文件名和 Bundle ID。目录记录版本、路径、来源和运行状态。默认每页 60 项，上限 100 项。沿用查询，将 `next_cursor` 传给 `cursor`。`complete:false` 时检查 `errors`，不能据此判定未安装。

[会话目录](../desktop-electron/src/computer-use/mac-apps.js)缓存 90 秒，过期或 `refresh:true` 后旧分页和 `launch_ref` 失效。`launch_app` 接受 `bundle_id` 或目录给出的 `launch_ref`。有多个匹配项时按路径和版本选引用。授权前由原生宿主解析应用，派发前再核实规范路径、包目录和可执行文件的设备号及 inode。调用方不能指定任意可执行路径。

[启动确认](../desktop-electron/src/computer-use/mac-launch.js)对比派发前后的实例和窗口。直接确认要求回执 PID、应用路径和标识相符，可见且未最小化的窗口有对应辅助功能记录，并连续稳定至少 450 ms。窗口、进程或辅助功能证据缺失会重新计时。启动画面和一直可见且标题不变的旧窗口不作为成功证据。确认应用与取得窗口控制归属分别判断，后者还要求新实例、唯一窗口和文档证据相符。

启动器退出、子进程接手、旧实例开新窗口或仅发现进程时，保留 `verified:false` 和候选依据。`list` 或按应用等待的 `wait_for` 可在两分钟内查看 `pending_launch`。仅凭时间发现新候选的窗口期为 15 秒。进程祖先、出现时间、标题和激活状态都不能转移应用许可或窗口归属。先核对候选，再决定下一步，不能因没有确认窗口而自动重发启动。

## 开发和验证

[应用授权](../static/src/components/computer-use/useComputerApproval.ts)按工作区、对话和请求 ID 管理收起和提交状态。[输入栏审批容器](../static/src/components/input/ComposerApprovalDock.vue)与[审批面板](../static/src/components/panels/ToolApprovalPanel.vue)复用原有进退场和滚动行为。已展开的人工工具审批优先，应用请求优先于自动审核进度和只读历史。应用授权只向桌面提交请求 ID 与选择，不进入普通工具审批队列。菜单暂时占用输入栏时不丢弃请求。

[设置页](../static/src/components/settings/tabs/ComputerTab.vue)在桌面标签重新可见时重读应用授权。应用名称和范围并排，应用标识和工作区归属分行。工具摘要使用中英文动作名，参数区保留协议原值。遵循[界面规范](../DESIGN.md)保留应用名、路径和外部错误的原文。

其他入口包括 [Vue 状态](../static/src/stores/computerUse.ts)、[悬浮窗](../static/src/components/computer-use/ComputerSurface.vue)、[快捷窗口](../static/src/components/computer-use/ComputerPanel.vue)、[输入](../desktop-electron/src/computer-use/input.js)、[自身保护](../desktop-electron/src/computer-use/self-protection.js)、[观察](../desktop-electron/src/computer-use/observe.js)、[用户管理](../desktop-electron/src/computer-use/management.js)、[原生宿主](../desktop-electron/native/computer-use/Host.swift)和[脚本进程](../desktop-electron/native/computer-use/Script.swift)。

Rust 的工具声明、开关探测、执行和会话删除后释放资源共用[同一平台判断](../backend-rust/src/runtime/computer_use.rs)。Electron 主进程和主框架预加载脚本在两种 CPU 上均提供管理入口。调用仍需本机桌面桥和有效任务作用域，远程绑定、Chat、Quick Chat 不开放此工具。

从仓库根目录构建，环境准备见[构建命令](agents_details/commands.md)。[构建脚本](../desktop-electron/scripts/build_computer_use.mjs)校验 Cua 官方归档和原始程序的 SHA-256，保留应用资源、双架构辅助程序、MIT `LICENSE` 和 `THIRD_PARTY_NOTICES.md`。[驱动构建](../desktop-electron/scripts/cua_driver.mjs)另行校验固定提交的源码，应用[产品补丁](../desktop-electron/native/computer-use/cua/README.md)，用 `cargo +stable build --release --locked` 按目标架构重新编译主程序，校验临时签名并写入 `cua-build.json`。桌面打包时再按应用签名流程处理。

| Mac | Electron / `ASTRION_MAC_ARCH` | Rust Host 和 Cua | clang / Swift CPU | 包目录 |
|---|---|---|---|---|
| Apple Silicon | `arm64` | `aarch64-apple-darwin` | `arm64` | `mac-arm64` |
| Intel | `x64` | `x86_64-apple-darwin` | `x86_64` | `mac` |

[目标选择](../desktop-electron/scripts/mac_target.mjs)默认跟随 Node 进程架构。本机构建保留 `.cache/`，交叉构建的单架构文件放入 `.cache/mac-<目标架构>/`。打包前逐项检查 Rust、原生宿主、显示器程序、驱动、主题助手、快捷组件及通知和语音模块。交叉构建由 electron-builder 解析对应架构的 Electron 发行包。

开发壳单独构建可运行 `node desktop-electron/scripts/build_computer_use.mjs`。首次默认获取固定版本，`ASTRION_CUA_ARCHIVE` 可指向已有发行压缩包，`ASTRION_CUA_SOURCE` 可指向含 `libs/` 的干净源码根。默认源码缓存为 `desktop-electron/.cache/cua-source/<提交号>/`。离线编译还需已备齐依赖的 `CARGO_HOME` 和 `CARGO_NET_OFFLINE=true`。正式运行无需 Python、Rust 或实验目录。

### 独立签名测试版

在 macOS 上把 `ASTRION_COMPUTER_SIGN_IDENTITY` 设为本机可用的 Apple 开发签名证书 SHA-1。交叉构建 Intel 包时先安装 `x86_64-apple-darwin` Rust 目标，再在同一终端执行 `export ASTRION_MAC_ARCH=x64`。本机原生构建无需设置此变量。各步骤保持同一目标架构。

```bash
npm --prefix desktop-electron run build:quick-native
npm --prefix desktop-electron run prepare-rust-backend
node desktop-electron/scripts/build_computer_preview.mjs
```

`prepare-rust-backend` 默认构建 Rust、前端和电脑操作组件。可用 `ASTRION_RUST_BACKEND_BIN` 与 `ASTRION_RUST_STATIC_ROOT` 分别复用已有后端和前端。提供的后端必须包含目标 CPU 架构。

[独立打包脚本](../desktop-electron/scripts/build_computer_preview.mjs)每次创建新的 `desktop-electron/dist-test-computer-*/` 目录，按上表将 `Astrion Computer Use.app` 放入对应子目录。本机测试包使用 Apple Development 签名，未公证或发布。当前版本见[指针、单窗接管和启动确认的双架构验证](../test/2026-12-20_MacComputerUse/README.md)。此前两版分别见 [Intel 构建与验证](../test/2026-12-19_电脑操作Intel/README.md)和 [ARM 版 LQWItw 实例隔离验收](../test/2026-12-19_实例隔离/README.md)。

历史验证见[首版自身保护验收](../test/2026-12-18_电脑操作自身保护/README.md)、[按下同步验收](../test/2026-12-18_电脑操作按下同步/README.md)、[点击特效验收](../test/2026-12-18_电脑操作点击特效/README.md)、[快捷窗口验收](../test/2026-12-18_电脑操作快捷窗口/README.md)、[输入栏审批验收](../test/2026-12-18_应用控制输入栏审批/README.md)、[预览与开关验收](../test/2026-12-18_电脑操作预览与状态/README.md)、[菜单焦点接入](../test/2026-12-18_菜单焦点接入/README.md)、[共用桌面数据](../test/2026-12-17_电脑操作共用桌面数据/README.md)和[授权验收报告](../test/2026-12-17_电脑操作授权/README.md)。

### 普通目录包与平台范围

`npm --prefix desktop-electron run build:rust:app` 将 `Astrion.app` 写入 `desktop-electron/dist-rust/` 下对应架构的包目录。该入口会清空 `dist-rust/`，保留旧包时先另存。普通目录包使用正式版标识、默认资料和 ad-hoc 签名，不适合与正式版并行验收授权。

实测主机为 macOS 15.6.1 arm64。Intel 版本在该机交叉构建，Rosetta 可验证后端和驱动协议，真实桌面交互待 Intel Mac 验收。ScreenCaptureKit 采集路径要求 macOS 14 或更高版本，虚拟屏和窗口编号使用私有 CoreGraphics 类及 `_AXUIElementGetWindow`，系统升级后需复测。第三方应用的后台输入、悬停、菜单和焦点行为取决于其实现。两平台共用工具、引用与视图，捕获、投递、显示器及接管范围按各平台分别验证。

### 后台菜单与用户输入

[菜单并发实验](../test/2026-12-18_后台菜单并发/README.md)分别检查了前台应用、系统键盘归属、指针位置、点击送达与菜单是否保留。用户只要求结果时，优先选择明确的按钮、支持回读的直接赋值或完整菜单路径。菜单展开后，即使键盘归属已经恢复，前台点击仍可能关闭菜单。驱动回报遮挡或调用失败时，先核对实际界面，避免重发。用户指定操作路径时保留该要求，详见 [Computer Use 技能](../agentskills/computer-use/SKILL.md)。

第五版实验中的坐标右键重复保护修正、坐标命中原生 `AXPress` 的保护和提前归还键盘已进入产品驱动。每次后台输入前，[桌面适配器](../desktop-electron/src/computer-use/menu-focus.js)核对应用许可、接管状态、目标窗口和本对话虚拟屏进程。仅为符合条件的调用写入私有 `params._meta["astrion/menu-focus-v1"]`。驱动复查会话、进程、窗口、屏幕序列号和 UUID、窗口隔离及输入状态。当前台和键盘归属与预期一致且保护唯一时，可以在菜单完成绘制前归还键盘。操作结束后该次绑定失效。多屏和换屏都无需重启驱动。

缺少隔离证据时沿用原有保护。原生菜单预检拒绝保持有效，不启用实验夹具放行、不自动切前台。快速归还没有固定时延上限，真人实体鼠标与键盘并发仍待验收。详见[签名包实测和复算入口](../test/2026-12-18_菜单焦点接入/README.md)。
