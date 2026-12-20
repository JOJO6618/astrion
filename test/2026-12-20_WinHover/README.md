# Windows 悬停操作回归

2026-12-20 在 Windows x64 目录包 `bdfcb91d-91f9-43b1-ac87-6999f3fe63a0` 上验证。Cua Driver 0.76.3，Windows 协议 4，输入租约协议 1。工作树控制器与目录包内的 ASAR 已逐文件核对，测试使用包内的原生助手和 Cua。

## 行为

工具 `computer_use` 的 `move_pointer` 接受窗口控件、窗口截图坐标或桌面截图坐标。未指定投递方式时单窗优先后台，明确要求后台时禁止自动改投前台。桌面走真实鼠标。悬停不发送鼠标按键，不自动移回。到达后默认停留 500 毫秒，可传 `hover_ms` 整数 0 至 5000。用户设置决定是否启用 175 毫秒的平滑移动，关闭预览不影响此设置。跨越其他应用的路径只对目标内连续可达的末段发送移动。

一次移动成功只代表投递完成。若后台菜单没有保持展开，应回读当前状态，再根据用户允许的范围决定是否使用真实指针。操作独立弹窗时重新确认目标窗口和许可。详见[电脑操作说明](../../docs/computer_use.md)。

## 验证记录

| 检查 | 结果 |
| --- | --- |
| 相关 Node 测试 | 179 项通过，无跳过，含本目录 7 项。旧投递、桌面和用户案例 36 项另行复跑通过 |
| Rust | Windows 后端 7 项通过，原生助手 15 项通过，含管理员悬停的目标、坐标、模式和停留时间校验 |
| 前端 | 标准构建、设置页和两个语言文件的 ESLint 通过 |
| 目录包 | 26 个 ASAR 模块、技能、助手、后端、前端清单和 Cua 匹配。两份驱动摘要均在助手内 |
| 后台投递至被遮挡窗口 | 动画关时收到 1 次移动，开时 12 次。两次均展开菜单，真实指针位置和前台窗口保持不变 |
| 后台投递至活动窗口 | 测试控件收到移动并展开一次，随后窗口收到真实指针位置的移动消息，最终菜单已收起。此行为与应用实现有关 |
| 前台控件与桌面 | 单窗瞬移及桌面平滑移动均到达 `(640, 380)`，停留结束后菜单仍可见，UIA `observations` 读到静态菜单文字。测试未收到鼠标按下事件 |
| 移动取消 | 从横坐标 640 向 900 移动，控制器发出取消，实测停在 656。具体位置随调度而变化 |

测试窗口的菜单在最后一次移动后 160 毫秒展开。窗口消息计数可能因系统刷新发生变化，不作为真实鼠标路径的固定步数承诺。管理员投递使用模拟路由和原生参数测试，未对真实管理员窗口执行。工具内取消已实测，人工 Esc 接管、真实使用者移鼠标、预览视觉效果和第三方应用需另行验收。自动审核无法核实另一个旧版桌面集成脚本的输入范围，拒绝该脚本的真实点击、滚轮、按键和拖动回归，本轮没有执行这些额外动作。

## 复现

在工作树根运行。最后一项在 Windows 上创建临时全屏窗口及遮挡窗口，实际移动系统指针。仅在桌面空闲时执行，Esc 可关闭测试窗口。脚本限制为自建程序的路径与 PID，不调用真实管理员驱动。

```powershell
node --test test/2026-12-20_WinHover/hover.test.mjs
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib computer_use
cargo test --offline --locked --manifest-path desktop-electron/native/windows-helper/Cargo.toml --target-dir desktop-electron/.cache/windows-native-target
node test/2026-12-19_WinDesktopIntegration/package.mjs --files-only
node test/2026-12-20_WinHover/live.mjs output/windows-electron/build/win-unpacked/resources/computer-use
```
