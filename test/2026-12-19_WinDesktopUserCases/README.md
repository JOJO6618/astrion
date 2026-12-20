# Windows 桌面用户案例回归

本次使用 Windows x64 测试目录包中的 Cua Driver 0.76.3（协议 3）和原生助手，Electron 控制器从工作树加载。目录包自检核对了 ASAR 的 24 个电脑操作文件、驱动、助手、Rust 后端和前端 manifest。未安装、签名或发布。

- Cua 补丁树 `a32f2b1b93b774dd16912ecd3bb0a438d78886513191eff452fbe2431c56918f`
- Cua 可执行程序 SHA-256 `a6dac0a1c35493c6cdd2f199f5bb20af1e960739c32eb267c2e55af5bbbab836`

后续版本已将桌面查看与真实键鼠合并为一次授权。下表保留旧版记录，最新结果见[Windows 电脑操作授权回归](../2026-12-19_WinComputerPermissions/README.md)。

## 实测结果

| 用例 | 结果 |
| --- | --- |
| `Wrapper.exe` 退出，`Surface.exe` 显示主窗 | Cua 返回的 PID 对应子进程。控制器报告 `possible_handoff`，未授予窗口所有权 |
| 两层可穿透的置顶窗口覆盖目标 | 通过原生命中核验。旧坐标换算时，真实按下只收到 `(36,815)` 一次，第二下被位置保护拦截。更新 Cua 的 `virtualdesk.rs` 后两次均为 `(37,815)`，独立的 WinForms 双击计数为 1 |
| 桌面 → 单窗 → 桌面 | 桌面观察和真实键鼠各确认一次。授权使用仅限测试程序的回调，未操作产品审批界面 |
| 真实遮挡、受保护窗口和接管 | 真实覆盖按钮收到 0 次，保护区域拒绝输入。中途接管拖动后鼠标左键松开 |
| 其他操作 | 2560×1440 桌面预览、点击、滚动、拖动、键入、启动参数、工作目录和替换快捷方式保护通过 |
| 目录搜索 | 原神两个启动入口、米哈游启动器一个。系统清单来源仍报告部分失败，目录结果不保证完整 |

## 运行

前两项不发送桌面输入。`coordinates.mjs` 使用 `desktop-electron/.cache/computer-use/driver.json` 的指纹定位实际编译源码，执行 6 项上游测试与逐像素映射测试。最后一项短暂显示全屏夹具并使用真实鼠标，只允许测试窗口接收双击，Esc 可关闭测试窗口。

```powershell
node --test test/2026-12-19_WinDesktopUserCases/cases.test.mjs
node test/2026-12-19_WinDesktopUserCases/coordinates.mjs
node test/2026-12-19_WinDesktopUserCases/live.mjs
```

另运行了 `WinDesktopIntegration` 的 `package.mjs --local-catalog`、`launch.mjs` 和 `live.mjs`。相关 Node 非浏览器回归共 162 项通过，含本目录 9 项。Windows 助手测试 11 项通过，项目标准前端构建和四个变更前端文件的 ESLint 通过。

## 验证边界

安全桌面短暂不可用、枚举失败、跨完整性输入和 UIPI 错误使用模拟回执验证。最终实机清单中 13 个可识别应用均未高于驱动，未实际运行高权限测试程序。未提权、未更新游戏、未通过真实 VS Code 图标启动应用。未验证真实模型和用户点击审批的完整流程。普通权限驱动遇到权限更高的目标时返回 `elevation_required`，仍需用户在该窗口亲自操作。
