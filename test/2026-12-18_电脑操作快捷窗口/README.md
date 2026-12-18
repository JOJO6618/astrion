# 电脑操作快捷窗口验收

2026-12-18 在 macOS 15.6.1 arm64 的 `experiment/computer-use-macos-drivers` 工作树验证，基于 `b37523ca`。本次只调整快捷窗口和无卡片时的手动管理入口，鼠标样式、移动轨迹、点击反馈和原生输入逻辑未改动。

## 显示与动画

- [电脑操作状态](../../static/src/stores/computerUse.ts)把手动管理入口和快捷窗口内容分开判断。当前对话有可预览的目标窗口，或仍有本对话的虚拟屏，才有电脑操作卡片。开启工具、无效窗口引用、其他窗口或仅待交还记录都不足以展开快捷列。
- 主动隐藏悬浮窗保留有效目标和恢复开关。没有卡片时，从输入栏「＋」可创建首块虚拟屏或交还已接管的窗口。创建时复用[同一套分辨率和 HiDPI 控件](../../static/src/components/computer-use/DisplayCreator.vue)。Asta 的手动管理按钮和预览刷新仍可在尚无目标时使用。
- [快捷窗口](../../static/src/components/chat/quickdock/QuickDock.vue)按桌面会话首次状态和后续变化区分历史恢复与实时出现。实时出现走现有 [300 ms 整列过渡和 300 ms 卡片入场](../../static/src/components/chat/quickdock/quickdock.css)，退出卡片立即禁用交互，240 ms 完成退场。已有其他卡片时只加入新卡片。尊重自动展开偏好、窄布局、手动收起和减少动画设置。
- [快捷窗口缓存](../../static/src/stores/quickDock.ts)仅记录可恢复内容，避免把上一轮临时预览当作下次启动时的内容。

## 测试结果

[组件测试](dock.test.mjs)和[隔离环境](fixture.js)用真实 Vue、Pinia、快捷窗口、输入菜单和生产样式，替换无关数据源与桌面 IPC。无头 Chromium 中 7 个场景通过。检查 `transitionend` 与 `animationend` 事件、收起和恢复、重复刷新、首屏静态恢复、菜单创建、远端切换、窄布局与减少动画。另有 137 项电脑操作、审批、预览、状态栏与窄布局回归通过。前端构建通过，1578 个模块。改动涉及的 7 个 TS 或 Vue 文件 ESLint 无错误和警告，5 个 Vue 组件直接调用 `vue-tsc` 的 `createProgram` 无类型诊断。

```bash
node --test test/2026-12-18_电脑操作快捷窗口/dock.test.mjs
node --test test/2026-11-10_快捷窗口窄布局/auto_expansion.test.mjs
npm run build --silent
```

[签名包隔离联调](../2026-12-17_ComputerUse集成/package.mjs)在本机回环模型和新建资料中执行。只开启工具后，电脑操作卡片数、快捷列展开次数和卡片入场次数均为 0。首次选中自建计数器并收到画面后，实测整列宽度过渡完成 1 次、卡片入场完成 1 次，后续请求没有重复播放。普通 Agent 15 次、Asta 11 次请求均通过，冻结文本和工具定义各自保持稳定。两路预览独立更新。

同时补验了[上版审批流程](../2026-12-18_应用控制输入栏审批/README.md)。普通对话允许后计数加一，Asta 拒绝后不变，下一轮长期允许后加一。收起和恢复保留请求身份，切回已有设置页可读到授权，两种范围均可通过界面撤销。未改变系统权限和用户资料。测试结束时自建计数器及测试包进程均为 0，保留原来的 1 块屏幕。目测体验由用户验收。

## 本机签名包

| 项目 | 当前构建 |
| --- | --- |
| 应用 | `desktop-electron/dist-test-computer-HvXytq/mac-arm64/Astrion Computer Use.app` |
| 版本 | 1.0.4，macOS arm64，`com.astrion.computeruse`，Apple Development，未公证、未发布 |
| 构建编号 | `43b63483-2dee-4056-9d5b-59ee26349ae4` |
| ZIP | `desktop-electron/dist-test-computer-HvXytq/Astrion-Computer-Use-Quick-Dock-mac-arm64.zip` |
| 字节数 | 148477292 |
| SHA-256 | `5d18d190e5f9b4d3e179d1cb4c79e17d50007c91cedeceb9294dbc7c25d2bc7e` |

原包与 ZIP 解压件通过完整性、递归比对、严格深度验签、前一版 `LYSDFY` 指定签名要求、应用标识和内嵌 Cua 驱动验签。122 个桌面源文件、170 个前端产物和 8 个原生组件的 Mach-O UUID 核对通过。正常启动沿用正式版桌面资料，先用 ⌘Q 退出其他版本，启动方法见[电脑操作说明](../../docs/computer_use.md)。
