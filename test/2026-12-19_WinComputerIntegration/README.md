# Windows x64 Computer Use 集成验证

2026-12-19 在 Windows 11 x64 使用 `experiment/computer-use-windows-probes` 工作树验证。正式入口为 Rust `computer_use`、桌面 `Controller`、Windows 原生助手及源码编译的 Cua。测试没有启动第二个 Astrion 后端。

## 结果

|范围|实测结果|
|---|---|
|构建|前端 `npm run build`、Windows x64 release 后端、原生助手、定制 Cua 及 Electron 目录包成功。未签名、未安装、未发布。|
|Rust|后端 `--lib computer_use` 7 项通过，原生助手库与二进制共 10 项通过。|
|Node|14 个文件共 93 项通过，含本目录 16 项投递与边界回归。两个语言的设置页测试覆盖 Windows 隐藏 macOS 授权区。|
|正式控制器与 WinForms|自建目标窗及遮挡窗，`list`、`connect`、UIA、密码值过滤、PNG、预览首帧、OCR 标记 `4729`、单次按钮点击、窗口移位后旧坐标失效、接管、受限范围和应用枚举通过。|
|目录包实际二进制|未激活时直接调用驱动，遮挡滚轮被拒绝，两窗计数均为 0。正式控制器激活并复核后，目标窗计数 120，遮挡窗计数 0。操作后前台和指针位置与操作前相同。同窗拖动回读 120 像素。|
|临时 Electron 应用|通过正式控制器执行 Ctrl+A 和中文替换，回执均为前台。测试页独立读取选区长度为 4，替换后内容精确等于 `UIA-中文`。|
|Word|仅在无既有 Word 实例时用 `DispatchEx` 新建临时文档。两次后台点击各观察到 163、161 个元素，驱动均返回 `dispatched_unverified`。COM 独立核对加粗切换、恢复和正文不变。|
|产物检查|ASAR 内 23 个相关文件和包内技能逐字节匹配，构建脚本校验驱动及配套资源。收尾检查无 Fixture、Cua 主程序、UIA 和 Word 进程残留。|

上游为 Cua Driver 0.76.3，提交 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`。Windows 协议标记 `astrionWindows=2`，本轮补丁后源码摘要 `b86dc61153eb6854fca1d913e7cd06626f1659f9e45eab2c1a72a64f7ae0e030`，本次目录包驱动 SHA-256 为 `78d3264a196da0f16cb71673bf8cf2ac0d36f5e2ed1be6ec32bfa3a6f3b96362`。本机 MSVC 缺少 Spectre CRT，使用 Visual Studio 本机组件清单匹配并校验的微软 x64 防护库，在工作树缓存中编译。未修改系统 VS 安装。构建使用本地已校验源码与 ZIP，未完整验证空缓存自动下载流程。

## 复测

在项目根目录的 Windows 命令提示符中执行。需要 [Windows 构建依赖](../../docs/windows_electron.md)、Python、pywin32、Pillow、psutil 和 .NET Framework 4。先构建前端、后端和原生资源。已分别构建成功时可对本轮目录包构建指定 `--skip-native --skip-frontend`。

```cmd
node desktop-electron/scripts/build_windows.mjs --dir
node --test test/2026-12-19_WinComputerIntegration/delivery.test.mjs
cargo test --locked --manifest-path backend-rust/Cargo.toml --lib computer_use
cargo test --locked --manifest-path desktop-electron/native/windows-helper/Cargo.toml --target-dir desktop-electron/.cache/windows-native-target
```

以下步骤要求桌面已解锁且空闲，会短暂使用前台和鼠标。测试授权回调只接受本轮创建的应用 PID。测试通过临时设置与空白文档隔离数据，Word 测试会在已有实例时中止。

```cmd
python -B -c "from pathlib import Path;import sys;sys.path.insert(0,'test/2026-12-19_WinComputerProbe');import probe;dest=Path('_experiments/cua-win-0763/Fixture.exe');dest.parent.mkdir(parents=True,exist_ok=True);probe.compile_fixture(dest)"
node test/2026-12-19_WinComputerIntegration/live.mjs _experiments/cua-win-0763/Fixture.exe output/windows-electron/build/win-unpacked/resources/computer-use
python -B test/2026-12-19_WinComputerIntegration/word.py
```

## 验证边界

实机测试从正式 `Controller.call()` 发起，使用真实驱动和助手，界面授权由测试回调代替。未启动完整目录包主窗口，未通过真实模型发起操作，未验收弹窗、动画或预览视觉效果。未实测启动与退出任意第三方应用、强退、不同显示缩放、高权限应用或 macOS 真机。当前 Windows 仅支持单窗采集，具体动作见[产品说明](../../docs/computer_use.md)。
