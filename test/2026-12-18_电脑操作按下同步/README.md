# 电脑操作按下同步验收

## 点击时序

用户要求真实点击和点击动画一起开始。[上一版 Ja6CKy](../2026-12-18_电脑操作点击特效/README.md) 在驱动返回后才播放一组动画。当前版在原生驱动提交目标鼠标按下事件或执行控件按压时记录时间，并即时报告这一击。驱动继续处理输入和回读，无需等动画结束。悬浮窗也无需等回读结果。

- 「等待指针动画」仅控制到达目标前的移动。投递前照常复核窗口身份、授权、接管和焦点保护。保留既有投递方式与真实按键次数。
- [驱动握手](../../desktop-electron/src/computer-use/platform.js)要求 `0.76.3`、`astrionMenuFocus = 1` 和 `astrionClick = 1`。有落点且存在可见订阅时，桌面端在 `click` 请求的 `_meta["astrion/click-v1"]` 中写入本次请求编号。显式的 `perform_action` 按压也走这一通道。其他控件动作不订阅。
- [原生信号](../../desktop-electron/native/computer-use/cua/astrion_click.rs)通过 `notifications/astrion/click` 发送 `requestId`、`tap` 和 `startedAt`。同一请求的多个按下共享请求编号，序号从 1 递增，每击独立取毫秒时间戳。Chromium 离屏预热不计入目标按下。重复、越序和其他请求的通知不会触发额外动画。
- [悬浮窗](../../desktop-electron/src/computer-use/floating-preview.js)只向原先就可见且仍在同一窗口的订阅发送反馈。[前端](../../static/src/components/computer-use/pointerFeedback.ts)按每击已经过的时间推进指针按压与扩散，过期直接跳过。短线和圆环各击独立保留落点和回收。连击时 155 ms 只控制指针回弹，按下次数和间隔由实际输入决定。
- 按下前拒绝不触发特效。按下后回读失败仍保留该击，原始错误继续返回。特效只表示已发出操作，应用是否生效需另行核实。设置仍默认短线，可切换为圆环。

## 回归方法和结果

在 macOS arm64 上从工作树根目录执行。原生测试需要准备好上游源码和离线 Cargo 依赖。此机 SwiftPM 在外层沙箱内启动构建沙箱时收到 `sandbox_apply: Operation not permitted`，改在宿主机复跑相同离线测试通过。

```sh
CARGO_NET_OFFLINE=true \
CARGO_HOME="$PWD/_experiments/cu-menu-lab/build-cache" \
CARGO_TARGET_DIR="$PWD/_experiments/cu-menu-lab/src/libs/cua-driver/rust/target" \
CARGO_BUILD_JOBS=4 node test/2026-12-18_电脑操作按下同步/native.mjs

node --test \
  test/2026-12-17_ComputerUse集成/*.test.mjs \
  test/2026-12-17_电脑操作*/*.test.mjs \
  test/2026-12-18_应用控制输入栏审批/*.test.mjs \
  test/2026-12-18_电脑操作预览与状态/*.test.mjs \
  test/2026-12-18_菜单焦点接入/*.test.mjs \
  test/2026-12-18_电脑操作点击特效/*.test.mjs \
  test/2026-12-18_电脑操作按下同步/*.test.mjs

node test/2026-12-18_菜单焦点接入/source.mjs
```

| 检查 | 本次结果 |
| --- | --- |
| [原生隔离测试](native.rs) | `platform-macos` 48 项、`cua-driver-core` 3 项，共 51 项通过。临时源码副本内使用 `post_sink::Capture` 拦截投递，核对原生三击、Chromium 双击与预热、快速返回时消息只发一次。测试先读取按下消息才放行最终结果。 |
| Node 回归 | 86 项通过，无失败或跳过。[传输测试](transport.test.mjs)模拟驱动管道，延迟最终回执并逐次断言悬浮窗已收到通知。覆盖提前拒绝、迟到的错误、隐藏和旧驱动拒绝。 |
| [前端时钟测试](../2026-12-18_电脑操作点击特效/renderer.test.mjs) | 模拟延迟首帧，过期的第一击跳过，后两击分别抵扣 77 ms 和 17 ms，圆环抵扣 42 ms。另核对扩散重叠、落点和独立释放。数值由测试时钟给定。 |
| 驱动装配 | 干净补丁检查通过，离线重复装配指纹一致，拒绝 3 类篡改。Cua release 编译、`npm run build` 和 `prepare-rust-backend` 通过。Vite 有大分块提示。 |
| 握手 | 对装配件和签名应用内的驱动分别只执行 `initialize`，版本及两个能力字段均符合预期，退出码均为 0，标准错误为空。 |

## 构建与核验

| 项目 | 值 |
| --- | --- |
| Cua 上游提交 | `c41cbc0c629bcf7eafea959a6ed4919b9717eecf` |
| 上游源码 SHA-256 | `4fb50590a2cd34f65cf8e7612b5f7ad72398b89a01a988a8fde8a643f79c04fb` |
| 补丁后源码 SHA-256 | `cc8c289083d20950ebdfc456c95f8769448c4f0c2c053d10494527b58666bf0e` |
| 测试应用 | `desktop-electron/dist-test-computer-2vX4BT/mac-arm64/Astrion Computer Use.app` |
| 构建编号 | `c0ce1036-a878-45b6-8310-12a669a7fd0f` |
| ZIP | `desktop-electron/dist-test-computer-2vX4BT/Astrion-Computer-Use-Press-Sync-mac-arm64.zip` |
| 字节数 | `148496545` |
| ZIP SHA-256 | `00510e7cd26346db3e0af67b593565f346692fb5f01cfd35c900d3de5e0c8a09` |

ZIP 完整性检查和解压后目录递归比对通过。原应用与解压件均符合上一版 Ja6CKy 的签名要求，应用和内嵌驱动均通过严格深度验签。核对了 122 个桌面源码文件、170 个前端产物、8 个原生组件 UUID 和驱动指纹。上一版保留，归档摘要未变。

本机手动试用与正式版共用桌面资料，请先用 ⌘Q 退出其他版本。自动化联调须使用隔离资料。本轮仅运行测试和驱动初始化，未启动桌面应用、向真实应用发送输入或做视觉验收。时间戳可补偿消息延迟，实际显示还受渲染调度和屏幕刷新影响。测试包使用本机 Apple Development 签名，未安装、公证或发布。
