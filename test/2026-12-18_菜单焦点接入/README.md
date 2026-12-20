# macOS 后台菜单焦点接入验收

2026-12-18 · macOS 15.6.1 arm64 · Astrion Computer Use 1.0.4 · 基线 `f216aa01` 上的本地工作树

[产品说明](../../docs/computer_use.md) · [驱动实现](../../desktop-electron/native/computer-use/cua/README.md) · [签名包匿名记录](results.jsonl) · [前期多应用实验](../2026-12-18_后台菜单并发/README.md)

## 本机测试包

**测试版与正式版默认共用桌面数据。** 先用 `⌘Q` 退出正式版和旧测试版。以下命令从本工作树根目录运行。无需替换正式安装。系统授权归独立应用标识 `com.astrion.computeruse`，实际批准状态以系统设置为准。

```bash
/usr/bin/open "desktop-electron/dist-test-computer-BmHDet/mac-arm64/Astrion Computer Use.app"
```

| 核对项 | 实测值 |
| --- | --- |
| 构建 ID | `113c8e95-a4e3-4478-92f8-ead84935586a` |
| ZIP | `desktop-electron/dist-test-computer-BmHDet/Astrion-Computer-Use-Menu-Focus-mac-arm64.zip` |
| ZIP SHA-256 | `423fa3b959c793581ebb54f51c3bc63fdb15eca7364d21865c278967b7e8b82d` |
| 补丁后源码 SHA-256 | `12cd887d0e40a64b8604a64bf5c05c0bcf05d07eae07f6d6fc162ae157291474` |
| 包内重签名后驱动 SHA-256 | `36b1a1f9f3e1edf781ebb4c8635e4221ee3cbd38a53202b69262b50c6716c3fd` |
| 包内 Rust 后端 SHA-256 | `84fdf358b5bdb00eeb66a32f50d5285b3f9372f5d0974e5643045f7f41aa1895` |

Apple Development 本地签名，未公证、安装或发布。原包和解压包通过 `codesign --verify --strict --deep`，两份应用递归比对无差异。新包满足上一份共用资料测试版的指定签名要求。包内驱动和后端的 Mach-O UUID 分别与构建产物一致。ASAR 中 Controller、Windows、Input、Menu Focus、Platform、Policy、Preview Profile 七个模块与工作树逐字节一致，另核对了技能、前端清单、构建元数据、许可与第三方声明。未启动连接真实用户数据库的 Electron 主界面。

## 实机结果

[测试程序](product.mjs)通过真实 `Controller → Platform → embedded Cua` 调用上述包内的 host、display 和驱动，使用内存策略，仅授权自建 Matrix 应用。前台是另一进程的空白对照窗。逐次核对 PID、窗口、显示器和前台身份。只对自建窗口取坐标图像，不保存截图或实际输入。先启动驱动，再创建虚拟屏。换屏时序列号和 UUID 均更新，驱动实例保持不变。未改系统权限。

[原始记录](results.jsonl)含三组共 12 次动作、一次换屏和三次回收。前两组使用签名目录包，第三组使用 ZIP 解压件。11 个入口中 `pull.point` 在重建屏幕前后各执行一次。8 次菜单打开并保持到观测点，均收到驱动内部 `released`，两套探针均确认键盘已回到前台。所有动作均未观察到前台应用切换或指针移动。三次回收后显示器集合及原前台均恢复。

| 动作 | 独立探针的最长连续偏离，毫秒 | 实际结果 |
| --- | ---: | --- |
| 普通按钮 `plain.ax` | 未采到 | 命令执行一次 |
| 下拉控件 `pull.ax` | 3.000 | 打开 |
| 下拉坐标 `pull.point` | 1.681、2.453 | 换屏前后都打开 |
| 工具栏 `toolbar.point`、`toolbar.ax` | 4.461、3.547 | 打开，分别回报遮挡和调用失败 |
| 菜单栏 `bar.ax` | 3.822 | 打开 |
| 完整路径 `bar.invoke` | 未采到 | 命令执行一次，观测时菜单已收起 |
| 多级菜单入口 `nested.point`、`nested.ax` | 8.106、2.571 | 打开，分别回报遮挡和调用失败 |
| 弹出按钮 `popup.ax`、文本区 `editor.right` | 未采到 | 两次均预检拒绝，未打开 |

**8 个样本的独立探针中位数为 3.274 ms**，另一套 Monitor 为 3.761 ms。数字是离散采样估计。`timing.lower`、`timing.upper` 和 `timing.edgeGap` 以微秒记录采样边界，最大边缘间隔 4.628 ms，单次上界最高 11.449 ms。整个采样期也出现过 74.496 ms 的间隔，未采到偏离不能推导为完全没有偏离。此处只统计自建程序，不能据此保证固定时延或推算所有应用的提速比例。

4 次菜单已打开但驱动报错。`target_occluded` 与 `tool_invocation_failed` 各两次，均保留失败和 `dispatched_unverified`，要求重新观察，目标旧控件、截图引用及当前截图均清空。2 次明确预防性拒绝保持 `not_dispatched`。所有测试均未重发点击或转到前台。未放宽上游右键策略。早期独立驱动测试发现前台点击仍可能关闭后台菜单，且 Word 字体曾有 150.101 ms 慢样本。真人实体键鼠并发未验收，本轮未在新包重跑第三方应用全矩阵。

## 复现与检查

从本工作树根执行。Node 24.8.0，Rust stable 1.98.1，Python 3.11.13。两份旧实验数据保持不变。

```bash
suite=test/2026-12-18_菜单焦点接入
node --test test/2026-12-17_ComputerUse集成/*.test.mjs test/2026-12-17_电脑操作授权/*.test.mjs test/2026-12-17_电脑操作共用桌面数据/*.test.mjs "$suite"/*.test.mjs
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml --lib computer_use
python3 -B agentskills/skill-creator/scripts/quick_validate.py agentskills/computer-use
node "$suite/source.mjs"
node "$suite/source.mjs" --online
```

- 45 项 Node 测试通过，含 3 项[实测复算](evidence.test.mjs)。Host 专项 2 项和技能校验通过。桌面相关 ESLint 使用 Node 与 ES2022 模块环境，0 错误。原 `build_rust_app.mjs` 在 HEAD 和修改后均有 19 条原有格式警告。
- [源码测试](source.mjs)使用独立临时目录。默认读取本地固定源码，`--online` 从空目录获取固定公开标签。两次装配指纹一致，修改缓存、修改输入和添加符号链接均被拒绝。实际发布编译使用本地已缓存 Cargo 依赖及官方发行压缩包。原版 0.76.3 在发工具前被 `driver_version` 拦截，签名新包握手通过。
- Cua 原生 48 项通过。进入装配出的 `libs/cua-driver/rust`，设置独立 `CARGO_TARGET_DIR`，使用 `cargo +stable test --locked -p <包名> --lib <过滤词> -- --test-threads=1`。`platform-macos` 的 `key_focus_guard` 15 项、`menu_raise` 3 项、`tools::click::tests` 25 项、`background_right_click` 2 项，`cua-driver-core` 的 `astrion_focus` 3 项。右键单测使用 Capture 拦截，宿主环境执行。
- 早期联调记录未混入成品数据。首次坐标点击采到焦点已回但状态仍为 `armed`，代码审查发现通知移交与保护析构的竞态。现在等本次请求的释放进度。测试调度器退出时显式关闭输入管道。键鼠忙时停在预检，未发目标动作。

实机复测需已有 macOS 权限、已构建的原生组件和[合成程序](../2026-12-18_后台菜单并发/build-fixtures.sh)。先保持 Astrion 在前台且键鼠空闲。每次启动会短暂显示自建空白对照窗，遇到用户活动中止。使用新构建时将 `res` 改为对应资源目录，不传 `--resources` 时使用本地暂存目录。

```bash
res='desktop-electron/dist-test-computer-BmHDet/mac-arm64/Astrion Computer Use.app/Contents/Resources/computer-use'
python3 -B "$suite/smoke.py" --resources "$res" plain.ax pull.ax pull.point recreate pull.point toolbar.point
python3 -B "$suite/smoke.py" --resources "$res" popup.ax editor.right bar.invoke bar.ax toolbar.ax
python3 -B "$suite/smoke.py" --resources "$res" nested.point nested.ax
```
