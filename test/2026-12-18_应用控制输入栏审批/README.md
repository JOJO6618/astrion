# 电脑操作的输入栏审批与界面文案

2026-12-18，macOS 15.6.1，Apple Silicon。工作树 `experiment/computer-use-macos-drivers` 基于本地 `main` 的 `b37523ca`。本轮调整前端、成品验证和文档，沿用原有 Electron 授权策略与 Rust 主任务。

## 使用与复核

首次控制应用时，普通 Agent 和 Asta 使用同一个[输入栏审批容器](../../static/src/components/input/ComposerApprovalDock.vue)和[审批面板](../../static/src/components/panels/ToolApprovalPanel.vue)。名称、应用标识和完整路径分开显示。按下箭头保留请求，在普通对话状态栏或 Asta 输入栏上方点「待审批操作」恢复。只有「本对话允许」使用主按钮样式。窄面板可以横向滚动操作区以保留按钮完整文字。

| 选择 | 桌面决定值 | 作用范围 |
| --- | --- | --- |
| 不允许 | `0` | 拒绝本次请求，不新增授权 |
| 本对话允许 | `1` | 工作区和对话二元组，重开同一对话或压缩后保留 |
| 以后都允许 | `2` | 同一份资料的所有工作区和对话，可在设置中撤销 |

[授权状态](../../static/src/components/computer-use/useComputerApproval.ts)只提交请求 ID 和选择。桌面侧校验当前会话、可见视图和请求，按真实应用标识及路径保存许可。受限窗口范围、接管与撤销仍由[桌面策略](../../desktop-electron/src/computer-use/policy.js)和[管理入口](../../desktop-electron/src/computer-use/index.js)核验。收起标记绑定请求 ID，迟到的决定不会落到另一项请求。已展开的普通人工审批优先，仍待人工处理的应用授权优先于只读历史和自动审核进度。临时菜单让位后恢复原请求。Chat 不挂载审批容器。

按 [DESIGN.md 第 3 节第 18 条](../../DESIGN.md)清理电脑操作的中点拼接。应用名称与授权范围按间距分组，应用标识和归属分行，只有真实的工作区与对话层级使用斜杠。虚拟屏名称与应用窗口数分开，权限按钮的读屏名称和接管报错使用完整文案。30 项工具摘要按语言显示动作名，工具详情保留原参数。应用名、路径、用户正文和外部报错按原文呈现。

## 构建与签名

| 项目 | 记录 |
| --- | --- |
| 应用 | `desktop-electron/dist-test-computer-LYSDFY/mac-arm64/Astrion Computer Use.app` |
| 版本 | 1.0.4 arm64，`com.astrion.computeruse`，Apple Development 本地签名，未公证、未发布 |
| 构建号 | `0e585870-c134-4235-b1be-adad97c7bd01` |
| ZIP | `desktop-electron/dist-test-computer-LYSDFY/Astrion-Computer-Use-Composer-Approval-mac-arm64.zip` |
| 大小 | 148476846 字节 |
| SHA-256 | `45b50fbbde4415632e252672af1f10e8b3c4510d564229138066a1fb705ebc50` |

正常启动与正式版共用桌面资料。先用 ⌘Q 退出其他版本，再从当前工作树根目录执行下列命令。仅测试脚本显式设置独立资料根。

```bash
/usr/bin/open "$PWD/desktop-electron/dist-test-computer-LYSDFY/mac-arm64/Astrion Computer Use.app"
```

`npm run build --silent` 通过，含 TypeScript、Stylelint 和 Vite，1576 个模块。`node scripts/i18n_audit.mjs` 通过。对照 `HEAD` 检查 12 个所涉 TS 和 Vue 文件，ESLint 无错误和新增警告，保留原有 30 条格式提示。`vue-tsc 1.8.27` 的命令行入口在 TypeScript 5.9.3 的 `tsc.js` 中找不到 `supportedTSExtensions`，该变量已在 `_tsc.js` 中。没有改动依赖。直接使用 `vue-tsc/out/index.js` 的 `createProgram` 检查 7 个所涉 Vue 组件，6 个无诊断，`InputComposer.vue` 的 7 条与基线的代码、消息和源行一致。

原包与 ZIP 解压件通过严格深度验签、上一版 `dFDR6X` 的指定签名要求、应用标识和 Apple 证书要求、内嵌 Cua 驱动验签。ZIP 完整性和解压后递归比对通过。ASAR 中 122 个桌面源文件、170 个前端产物、8 个原生组件的 Mach-O UUID 已核对。两种输入栏的新授权分支、设置分组和双语词条已进入成品，旧独立授权选择器已移除。

## 回归

[授权状态](approval.test.mjs)覆盖收起、恢复、菜单、跨对话失效、取消、重复提交、过期回执及与普通审批并存。[双语渲染](presentation.test.mjs)检查两种语言的设置模板、所有动作、单复数和带中点的外部数据。[标签切换](visibility.test.mjs)直接运行设置组件及桌面可见性模块，验证无焦点事件时也能更新列表，隐藏或卸载后不重复查询。

以下命令共 111 项通过、0 失败。Chat 脚本内部的 12 种模板组合包含在其中。历史审批回归同步到现有 `taskPolling/approvals.ts` 和状态栏恢复入口，保留原断言。

```bash
node --experimental-vm-modules --test --test-concurrency=2 \
  test/2026-10-07_审批面板交互/test_approval_motion_state.mjs \
  test/2026-10-25_Chat模式/composer_approval.cjs \
  test/2026-11-09_审批人工与残留修复/frontend.cjs \
  test/2026-11-07_无限制单次完全访问/frontend.cjs \
  test/2026-10-07_子智能体权限与单次完全访问/test_approval_state.mjs \
  test/2026-12-17_ComputerUse集成/*.test.mjs \
  test/2026-12-17_电脑操作授权/*.test.mjs \
  test/2026-12-17_电脑操作共用桌面数据/*.test.mjs \
  test/2026-12-18_菜单焦点接入/*.test.mjs \
  test/2026-12-18_电脑操作预览与状态/*.test.mjs \
  test/2026-12-18_应用控制输入栏审批/*.test.mjs \
  test/2026-12-18_单行文件名与状态栏/overflow.test.mjs
```

## 成品联调

[隔离程序](../2026-12-17_ComputerUse集成/package.mjs)使用本机回环模型、新建资料和自建计数器。运行前检查 Astrion 位于前台、没有正在进行的用户输入。工具只操作经进程、应用标识、应用包路径和窗口编号核对的夹具。[交互断言](dock.mjs)在实际输入栏内查找面板，收起和恢复时直接比对桌面的请求 ID，检查三种按钮并通过设置界面撤销。每次 Asta 测试从当前会话重新列出窗口、读取控件。测试不修改系统隐私授权，不与正式版共用测试数据，不代替视觉验收。

中间包 `aQQvJ0` 实测普通对话允许后计数加一，Asta 拒绝返回 `application_denied` 且计数不变，下一轮长期许可后计数加一。返回已打开的设置页时，主进程已有授权，界面没有及时更新。修正版 `LYSDFY` 在[电脑操作设置](../../static/src/components/settings/tabs/ComputerTab.vue)监听桌面视图重新显示事件，独立刷新授权，不要求用户重新打开设置页。

修正版首次实测中，普通 Agent 的授权、撤销与两路预览通过。Asta 首次探测出现「状态未确认」，随后补发一次关闭通知并拒绝 `status`。该次没有满足测试要求的首次「已关闭」断言，未将其计为整包通过。详见[初态与状态通知](../../backend-rust/src/runtime/computer_use/state.rs)。

另以 `LYSDFY` 包内的 `SettingsShell-BVgX0KAR.js` 执行编译后的电脑操作设置组件，使用 Vue、实际授权策略与保存队列，模拟桌面可见性通知和 IPC。隐藏期间新增长期许可，切回后能看到原名 `Unit·Test`，触发撤销按钮后列表与授权策略同时清空。两包的桌面授权、预览、策略及管理文件逐字节一致，普通输入栏和 Asta 对应脚本在忽略静态资源引用哈希差异后内容一致。这项内存验证与完整桌面联调分别记录。
