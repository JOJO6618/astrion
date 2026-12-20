# Windows 真实桌面与应用入口集成回归

2026-12-19，Windows x64 工作树 `experiment/computer-use-windows-probes`。测试包为 [Windows 目录包](../../output/windows-electron/build/win-unpacked/astrion-desktop.exe)，未签名、未安装、未发布。正式设计和使用见 [电脑操作文档](../../docs/computer_use.md) 与 [模型技能](../../agentskills/computer-use/SKILL.md)。[实验报告](../2026-12-19_WinCuaDesktop/README.md) 保留协议 2 时的观察结果，不是当前版本的预期行为。

## 版本与范围

- Cua 0.76.3，原始提交 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`。Windows 端握手 `astrionWindows=3`、`astrionInputLease=1`。最终补丁树 `4f4046cd56a3c2eb4794998edf364c28a3ebe24d610aef1f522a196e6c45f39d`，驱动 SHA-256 `4ccdda55bc9593e72c5b842d7b33f261342a021660ca4aa5cfe4cc532bd12f06`。
- 输入使用定制 Cua。整屏独立截图和实时预览都用 Windows 助手的每屏 WGC 采集及编码前遮罩。控制器用一次性截图引用绑定物理屏、窗口、局部画面和操作，不走 Cua 最近一张桌面图的隐式缩放。驱动按当前动作的原生绑定复查。读写权限、接管、应用许可及窗口范围各自判断。
- 原生助手首次将 `GraphicsCaptureSession::IsSupported()` 调用了两次，每次单独初始化并释放 WinRT，在本机状态查询复现 `0xc0000005`。改为只探测一次并复用值后，连续 5 次新进程读状态通过，最终包也通过。

## 验证记录

| 检查 | 结果 |
|---|---|
| Node 非浏览器回归 | 111 项通过，含 7 项实验索引测试。最后的旧帧清除调整后，定向重跑 21 项通过，属于前述测试的子集 |
| Rust | 后端 `--lib computer_use` 7 项通过，助手 11 项通过，含 [逐像素遮罩裁剪](mask.rs) |
| 前端 | `npm run build --silent` 通过，相关 6 个文件 ESLint 零警告。完整 `npm run lint` 有 0 个错误、3263 个其他文件的格式警告，超过仓库允许值 |
| 包结构 | [package.mjs](package.mjs) 比对 ASAR 中 23 个电脑操作文件、助手、驱动、后端和前端 manifest。任务栏经 Cua 列表及无截图 UIA 读取，样本 19 个元素，12 个 Button。驱动进程没有 `Cua.AgentCursorOverlay` 窗口 |
| 本机应用 | 中文记事本和 `notepad.exe` 返回同一个引用，包注册再核验通过。原神 2 个可申请入口，米哈游启动器 1 个，维护项无启动引用。系统当前用户有一份包清单读取异常，返回 `errors=['manifest']`。系统索引独立测试时去掉 Cua 数据和所有窗口，仍然发现这三个目标。没有关闭用户的记事本或实际启动游戏 |
| 启动 | [launch.mjs](launch.mjs) 构造独立临时程序及链接，将受控记录送入生产转换器，实际经控制器和包内 Cua 启动。参数、工作目录和窗口回读正确，改写快捷方式后原引用被拒绝 |
| 桌面 | [live.mjs](live.mjs) 在 2560×1440 全屏自建窗口通过快照、预览首帧、真实点击、滚轮 +120、拖动 120 px 和数字 7 回读。设置保护 PID 后，目标不在可见对象列表，采样像素为灰色且对应坐标无法投递 |
| 接管与遮挡 | 实际按下后由管理通道接管并中止 300 px 拖动，`GetAsyncKeyState` 确认左键已松开。此时驱动出现中止错误是预期行为。覆盖按钮后旧截图触发 `desktop_pixels_changed`，派发状态 `not_dispatched`，覆盖按钮事件数为 0。只读、仅后台、截图重用、停止共享也已验证 |
| 兼容性 | [单窗实机用例](../2026-12-19_WinComputerIntegration/live.mjs) 在最终包通过单窗截图、预览、UIA、OCR、密码值保护、遮挡滚轮、焦点与鼠标恢复、拖动、接管、范围和 Electron 输入 |
| 清理 | 核对测试夹具、启动标记程序、Cua 和 UIA 进程无残留。动作临时目录剩余 0。`git diff --check` 通过 |

## 复现

工作树根目录，Windows 原生环境，至少准备已构建目录包、Node、Python、pywin32、Pillow、.NET Framework 4.x C# 编译器。`--local-catalog` 依赖本机已知软件，可省略该参数只验证包和任务栏。交互用例会短暂创建测试窗口、使用真实键鼠，请在专用时段依次运行。

```powershell
node --test test/2026-12-19_WinDesktopIntegration/desktop.test.mjs
node test/2026-12-19_WinDesktopIntegration/package.mjs --local-catalog
node test/2026-12-19_WinDesktopIntegration/launch.mjs output/windows-electron/build/win-unpacked/resources/computer-use
node test/2026-12-19_WinDesktopIntegration/live.mjs output/windows-electron/build/win-unpacked/resources/computer-use
cargo test --locked --manifest-path backend-rust/Cargo.toml --lib computer_use
cargo test --locked --manifest-path desktop-electron/native/windows-helper/Cargo.toml --target-dir desktop-electron/.cache/windows-native-target
```

## 尚需实机验收

从正式控制器调用打包的原生程序，授权由测试回调模拟。没有启动第二个完整 Astrion 进程，也没有验证真实模型及人工审批、全局 Esc 按键、动画、持续显示帧率、真实托盘交互、UAC、混合 DPI 多屏和跨应用拖放。已验证模拟负原点。跨物理屏拖放、虚拟显示器、复杂命令行入口和代替用户处理安全确认不开放。原生遮罩是宿主内像素处理，短时间合成窗口回归不能证明所有动态画面都不会发生竞态。
