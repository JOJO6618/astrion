# Windows 桌面端云端 Git 适配检查

检查日期：2026-10-05。

## 检查范围与证据

- 实时 `git ls-remote origin refs/heads/main` 返回 `d26167b124899fcee47544dc99105ee8c979e6c6`。
- 已执行 `git fetch origin main`，远程跟踪分支从 `70fbdedf` 更新到 `d26167b1`；没有 pull、切换分支或改动业务源码。
- 本地主线仍为 `70fbdedf`，比远程落后 14 个提交。
- `git diff HEAD..origin/main -- desktop/src-tauri desktop/package.json` 没有输出：这批提交没有更新 Windows Tauri 原生壳或 Windows 版本号。
- 云端 macOS package.json 最新 0.5.1；本地 Windows tauri.conf.json 为 0.4.3。

## 必须适配才能在 Windows 获得的功能

`38a44489` 新增快捷对话，`e4c47cc4` 改善快捷对话并修复通知回放。快捷对话原生实现仅在 desktop-electron/。

1. 全局双击修饰键：desktop-electron/src/quick/listener.js 使用 /usr/bin/swiftc 编译 native/quick-entry.swift；Windows 需原生键盘监听及快捷键注册。
2. 快捷悬浮窗与截图覆盖层：controller.js 使用 Electron BrowserWindow、ipcMain、Tray、globalShortcut；现行 Windows Tauri 没有对应窗口、IPC 或后台生命周期接入。
3. 区域截图、窗口枚举、完整窗口截图和排除自身覆盖层：screenshot.js 调用 Swift quick-capture 辅助程序；文档确认使用 ScreenCaptureKit、CGWindowListCopyWindowInfo。Windows 需系统 API 实现并处理 DPI、多显示器、遮挡、焦点和输入法。
4. 设置桥：SettingsShell.vue 中 quickChatSupported = isMacDesktopShell() && Boolean(window.astrionQuickSettings)。Windows 不能仅放开判定，必须提供对应桥、配置和原生能力。
5. macOS 输入监控与屏幕录制授权、程序坞身份、跨桌面全屏窗口策略为 macOS 特有实现。Windows 需要对应的托盘/任务栏/关窗后台运行与窗口策略，不照搬 macOS 权限流程。
6. 快捷入口的原生辅助程序打包：Electron 构建编译 Swift 辅助程序；Windows Tauri 发布链没有对应资源与编译步骤。

可复用快捷页 Vue/TS 和 Gateway 请求逻辑，但没有 Windows 壳接入时，打包不会生成可用的 Windows 快捷对话。

## 可随共享代码更新的改动（代码检查判断，未做 Windows 实机验证）

- 3a3588f2：摘要展开与底部跟随稳定性。
- 7f9a5e56：流式文本浮现、思考 Markdown。
- a8c9eda8：用户上滚打断历史追底。
- 74f1ca87 / 4cc1c1c8：前端 lint/格式清理。
- 5aa928d4：个人级指令拦截，共享 Python/Vue；Windows 打包脚本仅移除旧 forbidden_commands 私有配置排除项。需验收 cmd/PowerShell 指令和持久终端输入路径，但没有证据证明其必须补 Windows 代码。
- e3fe66bd：压缩任务停止/取消与队列保留。
- d8c2bed5：传统子智能体智能程度分档。
- e4c47cc4：主界面的历史通知回放修复可复用；该提交中快捷窗部分仍需适配。
- a902c806：共享前端启动更新检查可复用；后端清单选择保留 Windows latest-windows-x86_64.json。Electron autoUpdater CJS 导出修复仅属于 macOS 壳，Windows 使用 Tauri updater，不需移植。

## 发布限制与验证状态

只完成远程提交、文件差异和关键实现检查；没有构建、运行测试、安装验收或查询线上安装包清单。Git 版本不等于已发布安装包版本。

若只发布共享改进，可以评估沿用现行 Tauri 壳发 Windows 新版，但需要先同步代码、更新 Windows 独立版本号与日志，并构建验收。若要求 Windows 与 macOS 0.5.1 功能对齐，需先实现快捷对话的 Windows 原生能力与 Tauri 接入。
