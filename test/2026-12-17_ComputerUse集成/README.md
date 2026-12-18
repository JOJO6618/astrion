# Astrion Computer Use 集成验收记录

> 本页保留首轮构建和实验结果。「关闭时 0 个、开启后 1 个」只描述当时的工具声明。当前两个状态都提供完整定义，开关控制执行。最新签名包和更新后的成品测试见[快捷窗口验收](../2026-12-18_电脑操作快捷窗口/README.md)。[输入栏审批](../2026-12-18_应用控制输入栏审批/README.md)、[预览与开关](../2026-12-18_电脑操作预览与状态/README.md)、[共用桌面数据](../2026-12-17_电脑操作共用桌面数据/README.md)及[权限归属](../2026-12-17_电脑操作授权/README.md)另有记录。

2026-12-17 在 macOS 15.6.1、Apple Silicon、内建 2× 屏幕上验证。本次为 Astrion 1.0.4 本地构建。使用方法、授权规则与实现决定见[电脑操作说明](../../docs/computer_use.md)。

## 交付物与判定

| 项目 | 实际结果 |
| --- | --- |
| 代码基线 | `experiment/computer-use-macos-drivers`，起点已快进到本地 main 的 `f216aa0127acea9be6045505087a10baf7c6ed40`。本次修改在工作树中，基线提交本身不包含新功能。同步前归档的 179 份文件逐项核对 SHA-256 通过。 |
| 运行环境 | Node 24.8.0，Electron 35.7.5，electron-builder 25.1.8，Rust Host，Cua Driver 0.76.3 |
| 最终构建 ID | `2927e8d5-30de-44cd-bb10-1e0ee335816d`，arm64，ad-hoc 本地签名 |
| 目录包 | `desktop-electron/dist-rust/mac-arm64/Astrion.app` |
| ZIP | `desktop-electron/dist-rust/Astrion-Computer-Use-mac-arm64.zip`，161,300,677 字节 |
| ZIP SHA-256 | `a957709fd6a4086af80503e61770e2a5e2b155e0757037b37ae8b90cd2ea5841` |
| 包内 Rust SHA-256 | `980365a9da525c730b239d29f148515a419cb9236e4ce29e0a9a4f3ee5e62376`，42,740,560 字节 |
| 产物校验 | 目录包与全新路径解压包均通过 `codesign --verify --deep --strict`。`unzip -tq` 通过。解压前后递归比较文件及链接无差异。检查主程序、原生辅助程序、驱动和 Rust 可执行位，核对两份第三方许可文件存在。 |
| 源码比对 | 从 `app.asar` 读取实际构建 ID 和版本。13 个电脑操作模块及 4 个接入文件逐字节匹配工作树，包内 Skill 和 Vite manifest 分别匹配源文件与本轮前端构建。 |

**核心结论**　实际成品包通过普通 Agent 和 Asta 联调，三个分辨率的两种缩放全部通过。26 项 Node 离线回归、2 项 Rust 专项测试通过。系统通用剪贴板覆盖、跨应用粘贴、前台跨窗拖动、真人并行使用和视觉体验未作实机通过判定。全库测试与全仓 lint 仍有下文所列的基线问题。

## 成品应用包联调

[package.mjs](package.mjs) 启动成品 Electron 应用，使用独立 HOME、Electron 资料、Host 数据、配置、日志和测试工作区。模型为本机回环地址的 SSE 测试服务，按脚本返回工具调用，并检查后续请求。实际执行经过 Astrion UI、Rust 主任务与模型协议、凭据桥、Electron 主进程、原生辅助程序及 Cua。未使用外部付费模型，未修改正式授权或覆盖现有安装。

| 检查 | 观测 |
| --- | --- |
| 开关与技能 | 空白资料默认关闭。技能目录包含 `computer-use`。普通 Agent 真正的「＋」菜单开启后，模型请求中该工具由 0 个变为 1 个，`status` 返回完全范围、辅助功能与屏幕录制均可用。 |
| 真实目标与图片 | 只筛选自建夹具并复核 PID。执行 `list` 和带图 `snapshot`。本轮后续请求及下一轮请求均收到 PNG `image_url`。仅验证图片传输，未测外部模型的识图准确率。 |
| 许可与动画 | 看到三个选择，核对自建夹具包路径后点「本对话允许」。等待指针动画回执后实际点击，夹具计数增加 1。设置页读到对应应用的 1 条许可，撤销后为 0。拒绝、长期许可和审批中接管另有离线回归。 |
| 双预览 | 同一 2× 虚拟屏打开两次只生成一个独立窗口。整屏与应用小窗均成功解码。隐藏悬浮窗时独立窗仍存在。移除操作返回已验证。 |
| 停用与删除 | 新建 1× 屏并打开预览，停用工具后仍可查到 1 块屏。用真实 API 删除临时对话后独立窗关闭，设置页无遗留屏幕。带未归还窗口的保留和恢复分支见下方离线测试。 |
| Asta | 初始化隔离 Asta，在其「＋」菜单开启工具，进入消息任务，收到 `status` 回执。没有将普通 Agent 的其余实测结果视为 Asta 逐项重测。 |

联调通过 UI 点击入口与授权面板，部分管理命令通过真实受管页面的 IPC 或后端 API 发出。检查的是状态、输入结果及图像解码，未用截图或布局断言代替视觉验收。

## 30 项动作的验证矩阵

[技能](../../agentskills/computer-use/SKILL.md)、Rust 枚举和 Electron 动作集合的名称与数量一致。下表区分成品包、生产控制器实机、底层实机和离线模拟。生产控制器使用正式分派和原生驱动，夹具对授权进行定向模拟。返回 `dispatched_unverified` 的操作按独立回读判断。

| 动作 | 主要证据 |
| --- | --- |
| `status`、`list`、`connect` | 成品包实测前两项。[夹具](desktop.mjs)和[文本编辑](textedit.mjs)按真实窗口引用连接，读到对应控件。 |
| `launch_app`、`quit_app`、`force_quit_app` | 受限模式新开文本编辑，核对新进程、唯一 AX 窗口和合成文档，最后正常退出。强退只针对本轮自建夹具，确认进程退出。 |
| `control_window`、`set_window_frame` | 窗口水平位移 6 点后复原。虚拟屏往返后回读原边界 `(40, 615, 360, 218)`。文本编辑最小化和还原分别读取 AX 状态。未穷举每个应用的全屏及关闭变体。 |
| `list_displays`、`virtual_display` | 物理屏 2×，独立屏创建、移除及编号复用校验。成品原生程序的六档回读见下表。 |
| `snapshot`、`find`、`take_screenshot`、`wait_for` | 单窗 PNG 与控件、只读静态文字、Vision 文字区域、虚拟屏截图宽 2560、`Alpha` 立即满足。真实计算器中文按钮执行 2 加 3，由观察项读回 5，见[原始记录](../2026-12-17_ComputerUse实机/second.json)。 |
| `get_cursor_position`、`move_pointer` | 文本拖选前后系统指针坐标一致。生产后台移动回执 `real_pointer=false`。定向悬停的独立夹具收到事件且鼠标未动，见[悬停实验](../2026-12-17_ComputerUse实机/Hover.swift)。 |
| `click`、`drag`、`scroll` | 受限拒绝既有窗且不申请许可。授权后真实点击计数增加。移屏后旧截图返回 `expired_capture`，新截图坐标命中。文本编辑后台拖选 320 ms，AX 选区起点 28、长度 14，滚动首个可见位置 0 → 214。前台点击只在底层夹具验证。 |
| `type`、`press_key`、`select_text` | 后台输入「星河 Astrion 42」由夹具匹配。文本编辑选中 7 个 UTF-16 单位，再通过连续步骤执行方向键和菜单。接管后按键被 `user_in_control` 拒绝。 |
| `set_value`、`perform_action`、`invoke_menu` | 输入框整值改为 `Alpha` 并读回。交还后 `AXPress` 使 Flag 勾选。文本编辑的「编辑 → 全选」回读长度等于整份合成文档。 |
| `clipboard_read`、`clipboard_write`、`paste` | 通用板只读取类型和变更计数，中文输入前后计数一致。独立 `NSPasteboard` 真实写入、读取及 `NSTextView` 粘贴均为真，见[独立板记录](../2026-12-17_ComputerUse实机/third.json)。生产控制器的定向粘贴、未写入和并发变化用内存模拟。 |
| `run_steps`、`run_script` | 真实文本编辑执行组合步骤并回读选区。独立 JavaScriptCore 运行两次查找和点击，实际计数增加 2，脚本中 `typeof process` 为 `undefined`。 |

### HiDPI、双路采集和恢复

[DisplayModes.swift](DisplayModes.swift) 直接调用最终 `Astrion.app` 内的持屏程序。每个组合单独创建和释放，检查序列号、在线状态、非镜像、主屏不变、实际逻辑尺寸、像素宽高及 `backingScaleFactor`。每次结束均恢复基线。

| 请求与实际逻辑尺寸 | 1× 实际像素 | 2× 实际像素 |
| --- | --- | --- |
| 1280 × 800 | 1280 × 800 | 2560 × 1600 |
| 1440 × 900 | 1440 × 900 | 2880 × 1800 |
| 1920 × 1080 | 1920 × 1080 | 3840 × 2160 |

原 Cua `agent_display` 曾两次将 1440 × 900 变为 1280 × 800，同一进程的另一命名会话也能移除原会话的屏，见[显示器恢复实验](../2026-12-17_ComputerUse实机/recovery.json)。产品使用独立原生持屏进程，本次未再出现上述分辨率偏差。真实混合比例点击见[主屏和虚拟屏回读](../2026-12-17_ComputerUse实机/retina.json)。两块屏虽同为 2×，窗口截图的像素与逻辑点之比各为 2 和 1，两次均命中。

双路 ScreenCaptureKit 同时建流曾出现 `-3805`。调整到首帧依次就绪、之后并行采集，最终控制器复测在采样窗口内收到单窗 4 帧、整屏 9 帧，均大于零。这是本次短采样的帧数，不用于推算帧率。实机接管同时验证阻止后续 AI 按键、移回和请求激活。交还后重新查找再操作。所有实机复测结束时只剩原物理屏 `[1]`，计算器、文本编辑和测试夹具实例均为 0。

## 故障复现与回归

- [policy.test.mjs](policy.test.mjs) 的 18 项覆盖协议对齐、草稿和默认值、持久化与撤销、混合归属的全应用操作、只读和取消、批次提前停止、指针等待、接管与交还、失效引用、裁剪负坐标、删除恢复和剪贴板计数。
- [race.test.mjs](race.test.mjs) 的 8 项使用内存窗口清单和模拟驱动。初次构造的 5 个场景有 4 个失败。驱动返回但剪贴板计数未变时，单步和批次仍发送了粘贴快捷键。自动回收两次读取间新出现窗口，或移窗准备期间用户接管时，旧逻辑仍移动窗口。现在未确认的写入会终止当前步骤，自动回收共用同一份目标清单并在实际投递前复核接管和移窗来源。4 项复测通过。额外检查已验证移动的既有窗准确归还、失败移动不产生证据、其他会话的记录不提供自动移窗权限。
- [protocol.rs](protocol.rs) 的 2 项检查动作名称与外层权限字段。更新后的桌面模块已重新打包，成品包联调、六组显示模式、实际控制器及文本编辑均已重跑。

## 复测入口与全仓状态

从项目根目录执行。实机部分需要图形会话及对应 macOS 权限。先按[驱动实验](../2026-12-16_ComputerUse驱动对测/README.md)和[实机准备](../2026-12-17_ComputerUse实机/README.md)准备自建 AppKit 夹具、`Lab`、`PrivateBoard` 和合成文档，再按[构建说明](../../docs/computer_use.md)生成应用。测试专用材料保存在忽略目录 `_experiments/cu-mac/`。图形用例依次运行，文本编辑测试发现已有实例会拒绝启动。

```bash
node --test test/2026-12-17_ComputerUse集成/*.test.mjs
cargo test --locked --manifest-path backend-rust/Cargo.toml --lib computer_use
python3.11 -B agentskills/skill-creator/scripts/quick_validate.py agentskills/computer-use

node test/2026-12-17_ComputerUse集成/display.mjs
node test/2026-12-17_ComputerUse集成/desktop.mjs
node test/2026-12-17_ComputerUse集成/textedit.mjs
node test/2026-12-17_ComputerUse集成/package.mjs "desktop-electron/dist-test-computer-6GIacu/mac-arm64/Astrion Computer Use.app"
swiftc -swift-version 5 -module-cache-path _experiments/cu-mac/swift-cache \
  test/2026-12-17_ComputerUse集成/DisplayModes.swift -o _experiments/cu-mac/DisplayModes
_experiments/cu-mac/DisplayModes

codesign --verify --deep --strict desktop-electron/dist-rust/mac-arm64/Astrion.app
unzip -tq desktop-electron/dist-rust/Astrion-Computer-Use-mac-arm64.zip
shasum -a 256 desktop-electron/dist-rust/Astrion-Computer-Use-mac-arm64.zip
```

| 检查 | 结果与边界 |
| --- | --- |
| 构建与专项 | Rust release、前端 TypeScript / Stylelint / Vite、桌面目录包、Skill 校验和新增前端文件 ESLint 均通过。Node 26/26，Rust 专项 2/2。 |
| Rust 全库 | 使用 `ASTRION_LEGACY_TEST_PYTHON=/opt/homebrew/bin/python3.11 cargo test --locked --manifest-path backend-rust/Cargo.toml --lib -- --test-threads=1`，629 通过、1 失败、4 忽略。失败项 `runtime::tests::unknown_tool_in_a_batch_prevents_all_results_from_reaching_disk` 在未修改的本地 main 也复现。旧断言预期未知工具导致整批失败，现行行为保留同批有效调用。未修改该用例。 |
| 全仓 `npm run lint` | i18n 通过，0 错误、1596 警告，因警告上限为 0 返回失败。对比改动涉及的既有前端文件，基线和当前各 95 条警告，新增行 0 条。 |
| 验收范围 | 没有测试微信、操作用户私有文档、覆盖系统通用剪贴板、录制桌面或向外部模型传输测试画面。没有对用户安装版执行升级。未验证 Intel、Windows、其他 macOS 版本、第三方应用普遍兼容性、真实付费模型、真人并行键鼠和前台跨窗拖拽。签名校验不保证 Finder 在不同路径继承系统权限。 |
