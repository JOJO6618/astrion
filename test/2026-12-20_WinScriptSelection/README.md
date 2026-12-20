# Windows 脚本与精确选区回归

2026-12-20，Windows x64，Astrion 1.0.6 目录包。Cua 0.76.3 固定提交 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`，Windows 协议 5。测试只使用自建窗口和合成文本。

## 权限与执行

- `run_script` 使用独立的普通权限 Cua QuickJS 进程。Windows 助手报告宿主完整性，权限过高或未知时不启动脚本。脚本入口先于 MCP 工具注册，只允许 `desktop(action, arguments)` 回调 Electron。Windows 和 macOS 使用相同的 `Controller.sequence` 和 `Controller.step`。每次实际操作都检查当时的权限及目标，复用有效应用许可。整个 Computer Use 不调用 Astrion 审核智能体。Cua 保留原有能力分类和未知动作拒绝策略。
- 默认 30 秒、100 步，上限 120 秒、500 步。步骤继承外层投递方式。脚本拒绝、取消或超时会停止后续操作，`completed` 记录此前已完成的步骤。脚本没有 Node、网络或文件系统接口。
- `select_text` 支持 `all:true`、字面量 `text` 配从 1 开始的 `occurrence`、从 0 开始的 UTF-16 `location,length`。零长度移动光标。省略控件引用时使用唯一候选，候选不唯一时必须由目标窗口中的真实键盘焦点确定。明确传入空引用、过期引用或密码控件会拒绝。选区通过原生消息或 UIA TextPattern 设置，回读起止位置和原文，结果不明不重发。

## 真实窗口

[Selection.cs](Selection.cs) 创建 WinForms 窗口，在标准 TextBox、嵌入的 WPF TextBox、RichTextBox、两行 RichTextBox 及密码框上验证。[live.mjs](live.mjs) 仅允许临时程序真实路径和子进程 PID，逐步检查 HWND 和前台状态，拒绝管理员调用。窗口未激活或中途失焦会停止。单独运行，避免同时操作桌面。退出时清理驱动、临时进程和文件。夹具通过标准输出从控件自身返回选区起点、长度和原文是否不变，独立于驱动回执。

| 验证 | 实测结果 |
|---|---|
| 多个候选，不指定控件 | 命中真正有焦点的标准框，首个 `test` 位于 `(4,4)` |
| 标准框、WPF TextPattern、Unicode RichEdit20W | 对 `中🚀 test test` 选中第二次 `test` 得 `(9,4)`，前缀 `(0,3)`，Emoji `(1,2)`，光标 `(3,0)`，全选 `(0,13)`，原文未变 |
| 连续业务拒绝 | 找不到文字返回 `text_not_found`，拆开代理对返回 `invalid_text_range`。两次均为 `not_dispatched`，选区保持全选，普通驱动实例和控件引用保留 |
| 多行 RichEdit | 前缀 `abc` 加一个换行，第二次 `test` 得 `(13,4)`，全选 `(0,17)`。按 RichEdit 的段落标记计一个 UTF-16 单位 |
| 密码框 | 拒绝并返回 `protected_text_field` |
| 真实 QuickJS 联动 | 一次快照后循环发出两次选区，返回 `[4,9]`，`completed` 长度为 3。夹具授权回调总计一次，最终选区 `(9,4)`，原文未变 |

## 回归边界

- 相关 Node 用例在 WSL 运行 192 项，190 项通过，两项 Windows 专属 QuickJS 测试跳过，在原生 Windows 专项中单独运行。Windows 专项 13 项全部通过，与前述集合有重叠。覆盖应用拒绝、撤销许可、受限范围、只读、接管、关闭工具、嵌套、保留参数、投递覆盖、时限、步数、脚本异常和错误回执。真实引擎测试中的授权目标使用模拟平台。
- Rust 后端 `computer_use` 测试 7 项通过。Windows 助手两组 4 和 12 项通过。[管理员参数测试](admin_selection.rs) 校验单窗身份，拒绝脚本和无关参数。管理员重观察和分流采用模拟，未触发真实 UAC，未操作真实管理员窗口。
- 测试未控制用户应用，未模拟键鼠或使用剪贴板。未启动第二个完整 Astrion 实例。没有对 Word、VS Code 或其他自绘编辑器作兼容性保证。未提交、推送或发布本轮功能。

## 复测命令

在 Windows 工作树根目录使用已准备的原生构建环境。`--skip-native` 和 `--skip-frontend` 仅用于已准备好当前驱动、绑定摘要的助手及前端产物的场景。

```powershell
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib computer_use
cargo test --offline --locked --manifest-path desktop-electron/native/windows-helper/Cargo.toml --target-dir desktop-electron/.cache/windows-native-target
node desktop-electron/scripts/build_quick_native.mjs
node desktop-electron/scripts/build_windows.mjs --dir --skip-native --skip-frontend
node test/2026-12-19_WinDesktopIntegration/package.mjs --files-only
$env:TEST_DRIVER_DIR = 'output/windows-electron/build/win-unpacked/resources/computer-use'
node --test test/2026-12-20_WinScriptSelection/permissions.test.mjs
node test/2026-12-20_WinScriptSelection/live.mjs $env:TEST_DRIVER_DIR
```

## 目录包核验记录

- 版本 `1.0.6`，构建 ID `c7e8c51d-5ebb-4f1e-9f48-895cb3c10260`。本地目录包未进行代码签名。官方更新策略接口对该构建返回 `required=false`、`latest_version=1.0.6`，此结果仅代表查询时状态。
- Cua 源码指纹 `0ca0f0bf291df21372a821006a96f81a791610b86129f7afa57b8a9a8e3ec1b0`，驱动 SHA-256 `724b28d5673a43a5af10d22a577dc7c8fcf3aa36cba42ca100901cde0e9f3c10`。目录包的两项驱动摘要与助手内嵌值一致。ASAR 中 27 个电脑操作模块与源码逐字节一致。主程序和后端摘要符合构建回执，前端清单、技能、助手和后端与构建输入一致。
- 原生缓存驱动完整跑通一次真实窗口用例。包内驱动与助手复测时，首次未取得前台，未派发动作。第二次通过 WPF 和标准框后因失焦中止。随后使用 `node test/2026-12-20_WinScriptSelection/live.mjs $env:TEST_DRIVER_DIR --rich-script` 单独通过富文本、多行、密码框拒绝及脚本联动。两段合计覆盖全部断言，未放宽前台检查。包内驱动的 13 项专项用例全部通过。
