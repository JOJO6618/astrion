# Astrion 的 Cua macOS 驱动适配

[产品说明](../../../../docs/computer_use.md) · [实机验收](../../../../test/2026-12-18_菜单焦点接入/README.md)

## 版本与装配

[原生构建入口](../../../scripts/build_computer_use.mjs)负责核验 `cua-driver-rs-0.76.3-darwin-arm64.tar.gz` 与归档内的主程序。两种架构保留相同的应用资源、双架构 `cua-cursor-theme`、MIT 许可和第三方声明。归档名中的 `arm64` 指原始主程序。两种架构都会替换该程序。[源码装配](../../../scripts/cua_driver.mjs)使用 [trycua/cua](https://github.com/trycua/cua/tree/c41cbc0c629bcf7eafea959a6ed4919b9717eecf) 的 `cua-driver-rs-v0.76.3` 标签，要求 HEAD 等于 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`。

- `ASTRION_CUA_ARCHIVE` 指向可选本地发行包，`ASTRION_CUA_SOURCE` 指向包含 `libs/` 的干净源目录。源码允许列表覆盖 Rust 工作区、相关本地依赖、技能和编译期 JSON。文件按相对路径排序，以路径、NUL、文件 SHA-256 和换行累计计算 SHA-256。上游输入摘要为 `4fb50590a2cd34f65cf8e7612b5f7ad72398b89a01a988a8fde8a643f79c04fb`。
- macOS 构建依次将 [driver.patch](driver.patch) 和 [mac-input.patch](mac-input.patch) 应用到独立副本的 `libs/cua-driver/rust/crates/`。[astrion_focus.rs](astrion_focus.rs) 和 [astrion_click.rs](astrion_click.rs) 放入 `cua-driver-core/src/`，[dedicated.rs](dedicated.rs) 放入 `platform-macos/src/key_focus_guard/`。只修改仓库中的正式输入。不要叠加实验补丁或修改缓存来交付。
- 源码和编译目标分开缓存。每次重新装配、计算补丁后摘要，再比对同名源码缓存。运行 `cargo +stable build --release --locked -p cua-driver --bin cua-driver --target <目标>`。Apple Silicon 用 `aarch64-apple-darwin`，Intel 用 `x86_64-apple-darwin`。本机使用 stable 1.98.1，上游工具链文件指定 1.97.1。指纹标识源码，不承诺不同工具链或重签名的程序逐字节相同。
- 保留调用方的原生工具临时目录。实测 Swift 驱动在此工作树继承 Rust 的嵌套构建临时目录时发生过 `SIGTRAP`。用 `lipo` 校验新主程序、主题助手、Swift 宿主和显示器程序。驱动临时签名并严格验签后将目标 `arch`（`arm64` 或 `x64`）和源码信息写入 `cua-build.json`，桌面包按自身签名链重新签名。暂存失败不切换已用驱动，替换时按逆序撤销已完成的移动。元数据与程序一起进入应用的 `Contents/Resources/computer-use/`。

## 请求和保护的生命周期

1. [平台层](../../../src/computer-use/platform.js)首次握手检查 `serverInfo.version`、`astrionMenuFocus = 1`、`astrionClick = 1` 和 `astrionMacInput = 1`。旧二进制返回 `driver_version`。每个对话独立复用 embedded MCP 驱动。
2. [输入适配](../../../src/computer-use/menu-focus.js)在实际调用前复查权限、接管和虚拟屏进程状态。仅后台且目标完整落在本会话单块虚拟屏时，由桌面端写 `params._meta["astrion/menu-focus-v1"]`。会话、PID 和窗口号与这一次工具参数匹配。屏幕 ID、序列号、UUID 来自持屏进程和实际清单。模型无此参数。该字段只决定焦点保护策略，不授予控制权。
3. Rust 从请求本身读取绑定。在进入阻塞线程前显式复制任务局部状态。请求结束或取消时使所有副本失效。驱动核实屏幕在线、非主屏、非内建、非镜像，厂商 `0x4153`、产品 `417`，核对目标窗口及其隔离、另一屏的前台窗口、指针和按键状态。
4. 坐标派发会进入内层保护时避免重复计数。命中原生 `AXPress` 的提前返回分支同样建立保护。只在隔离成立且唯一保护生效时登记快速归还标记。通知回调取走该次标记，释放线程复核屏幕、激活代次、前台、键盘持有者和鼠标按住状态。取走标记后线程仍可能尚未执行。坐标命中分支按请求实际进度等待，最长额外等待约 50 ms，避免此时提前丢弃保护。
5. 快速归还后继续执行原有菜单窗口和窗口顺序检查。快速标记不延续到上游的三秒尾期。缺少证据时保留上游路径，不改 `menu_raise.rs`。内部 `standard`、`armed`、`released` 只表明保护进度，业务结果仍需回读。

### 点击信号

[astrion_click.rs](astrion_click.rs) 随正式输入放入 `cua-driver-core/src/`，握手字段 `astrionClick = 1` 表示驱动支持该通道。只有 direct stdio 的 `click` 工具请求带有与本次请求 ID 匹配的 `_meta["astrion/click-v1"]` 才派发 `notifications/astrion/click`，参数为 `requestId`、`tap` 和 `startedAt`。原生按下或控件动作发出时同步记录毫秒时间作为 `startedAt`。投递前被拒则没有信号和动画。已按下后的失败保留反馈，实际结果另行核对。连击逐个原生按下触发，按请求号和按下序号去重，被拒绝的请求不会恢复旧点击。Chromium 预热按下不触发该信号。原菜单保护和授权判断保持不变。

### 单窗输入中断

桌面主进程为每个 macOS 驱动创建独立的空临时目录，通过 `ASTRION_CU_INPUT_LEASE` 告知驱动。这个目录只传递取消信号，应用许可和窗口接管仍由桌面策略检查。取消前台输入时立即移除目录，驱动在下一次字符、文本块、组合键、点击对或滚动刻度前停止，已按下的键或鼠标仍走配对释放路径。已经送达应用的输入无法撤销。

取消后不再复用该驱动，最多等待 1.5 秒让它释放并退出，仍未响应才强制回收。下一次请求使用新驱动及新目录。Swift 移动和拖动各自使用管道控制，拖动结束时由原生宿主配对抬键。

## 升级核对

升级时一起核对标签与提交号、发行包与主程序摘要、源码允许列表和摘要、Cargo.lock、本地依赖、两份 macOS 补丁涉及的上游文件、握手版本及 Electron 资源清单。检查 `spawn_blocking` 和嵌套保护的调用路径是否变化。用干净源重新生成补丁后，审阅差异再更新 [source.mjs](../../../../test/2026-12-18_菜单焦点接入/source.mjs) 的预期指纹。按验收说明重跑原生回归、真实换屏、错误回执与解压验签。
