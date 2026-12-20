# macOS 电脑操作增强验证

2026-12-20 在 macOS 15.6.1、Apple Silicon、Node 24.8.0 和 Rust 1.98.1 上验证。基线为 `experiment/computer-use-macos-drivers` 的 `94d9c8411`。Intel 目标在本机交叉编译，`sysctl.proc_translated` 返回 `1`，运行结果来自 Rosetta。未启动 Astrion 桌面应用，未向真实应用投递输入、读取剪贴板、截屏或修改系统权限。

## 行为与边界

- [指针与接管](pointer.test.mjs)覆盖 `delivery` 独立决定移动方式。省略或指定 `background` 时向窗口定向投递，旧 `real:true` 不提升权限。只有显式 `foreground` 移动系统指针。后台失败不自动重试前台。动画开启为 175 ms，关闭为 0 ms，停留时间 `hover_ms` 默认 500 ms，合法范围为整数 0–5000 ms。到达后不点击、不回原位。`pointer_arrived` 无法证明菜单展开。
- [原生夹具](Native.swift)验证路径仅沿连续合法的末段移动、移动分段和停留时间。真实指针超出允许偏差或检测到按键干预时停止。夹具使用临时合成应用检查中英文别名、包与可执行文件身份和自身排除，不枚举用户的应用和窗口。
- Esc 只在前台输入期间临时注册。它会中止当前指针、按键、文本、点击、滚动或拖动及所属序列，并按进程实例和窗口号接管该窗口。其他对话同样不能继续写入它。其他窗口的独立请求可以继续。显式交还不复活已排队的旧输入。写盘失败会报告错误，内存中的接管仍有效。向应用明确发送单个 Escape、等待许可或观察时不占用 Esc。
- [传输回归](transport.test.mjs)验证移动须等原生宿主就绪并通过最后一次守卫。前台请求取消后移除驱动的临时目录，给已经按下的事件保留配对释放机会。接管后迟到的点击通知不会触发特效或提前结束驱动。撤销的驱动不复用，最长等待 1.5 秒回收。已经送出的输入无法撤销。
- [应用发现和启动](launch.test.mjs)覆盖中文与英文名、Bundle ID、别名、同一应用多份安装、目录来源不完整、分页刷新、跨会话引用和授权期间替换文件。目录缓存 90 秒，优先使用与版本及规范路径对应的 `launch_ref`，拒绝失效引用。
- 启动确认核对回执、进程身份、实际路径、可见窗口与辅助功能窗口，连续稳定至少 450 ms。进程、窗口或辅助功能记录中断会重新计时。对无窗口进程、启动画面、旧窗口激活及启动器 A 退出后进程 B 打开窗口 C 等场景，保留候选而不授予额外权限。`pending_launch` 最长保留 120 秒。新候选仅凭时间关联的窗口期为 15 秒。直接启动时，窗口归属仍要求新实例、唯一窗口和文档证据相符。
- Windows 保留原有投递、桌面授权和管理员驱动规则。快捷窗口测试按 Electron 预加载设置 `darwin` 或 `win32`，同时检查 Mac 能创建虚拟屏以及 Windows 不显示该入口。未进行 Windows 原生实机验证。

## 实测结果

| 检查 | 结果 |
| --- | --- |
| Node 联合回归 | 207 项通过，0 失败，0 跳过。含本目录 24 项，指针与接管 12 项、应用启动 8 项、传输 4 项 |
| 隔离页面测试 | Node 报告 15 项通过，含快捷窗口的父测试和 8 个子测试。三个入口均在独立无头 Chromium 中拦截页面请求，以模拟接口运行 |
| Rust 电脑操作测试 | ARM 与 Intel 各 7 项通过，含工具声明与 HTTP 桌面桥。两个目标的 release 后端和 Cua 驱动均编译成功 |
| Swift | 两个目标的完整宿主类型检查通过，合成路径、干预判断和应用包测试通过。正式装配均编译了最新宿主 |
| 前端及桌面脚本 | `npm run build` 通过，28 个桌面脚本通过 `node --check`。修改的前端文件 ESLint 无错误，`settingsNav.ts` 既有 Dream 搜索项有一条换行警告。构建仍有大分块及原有编译警告 |
| 发行资源装配 | `prepare-rust-backend` 在两个架构均通过。每个目标检查 9 个原生组件的架构，逐文件核对 171 个前端产物，并比对后端二进制和内置技能 |
| 装配驱动握手 | 仅发送 `initialize`，ARM 1,377 ms、Intel 5,405 ms，均低于产品 15 秒上限。两个目标均返回 `0.76.3` 及 `astrionMenuFocus=1`、`astrionClick=1`、`astrionMacInput=1` |
| [隔离启动](../2026-11-24_Rust后端/desktop_startup.test.mjs) | 装配后的 ARM 与 Intel 后端各 3 项通过。使用临时数据、模拟桌面和回环端口，测试启动、重启恢复及拒绝非空隔离目录 |

[固定源码校验](../2026-12-18_菜单焦点接入/source.mjs)离线重复装配一致。修改缓存、修改上游输入和插入链接三种异常均被拒绝。两个目标的 `cua-build.json` 记录 `protocol=1`，`arch` 分别为 `arm64` 和 `x64`。

| 输入 | 标识 |
| --- | --- |
| Cua 上游提交 | `c41cbc0c629bcf7eafea959a6ed4919b9717eecf` |
| 上游源码 SHA-256 | `4fb50590a2cd34f65cf8e7612b5f7ad72398b89a01a988a8fde8a643f79c04fb` |
| 两份 macOS 补丁应用后 SHA-256 | `c4af10ba8128da7647967a51651dbf54f8597356c0d5390cb085ac8bae1a9e2d` |

## 复测入口

以下命令从工作树根目录执行。离线源码测试依赖已准备好的固定版本 Cua 源码，页面测试需要可访问本机 Playwright Chromium 缓存。

```bash
node test/2026-12-18_菜单焦点接入/source.mjs
node --test test/2026-12-20_MacComputerUse/*.test.mjs
node --test --test-concurrency=1 \
  test/2026-12-18_电脑操作快捷窗口/dock.test.mjs \
  test/2026-12-19_电脑操作反馈稳定性/feedback.test.mjs \
  test/2026-12-20_电脑操作悬停样式/hover.test.mjs
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml \
  -p astrion-headless --lib computer_use -- --test-threads=1
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml \
  -p astrion-headless --lib --target x86_64-apple-darwin computer_use -- --test-threads=1
```

完整联合回归使用以下测试集，包含上述 24 项新增测试，不重复计数。

```bash
node --test test/2026-12-19_Win*/*.test.mjs test/2026-12-20_WinHover/*.test.mjs \
  test/2026-12-20_MacComputerUse/*.test.mjs test/2026-12-19_电脑操作Intel/*.test.mjs \
  test/2026-12-17_ComputerUse集成/*.test.mjs test/2026-12-17_电脑操作*/*.test.mjs \
  test/2026-12-18_应用控制输入栏审批/*.test.mjs test/2026-12-18_电脑操作预览与状态/*.test.mjs \
  test/2026-12-18_菜单焦点接入/*.test.mjs test/2026-12-18_电脑操作点击特效/*.test.mjs \
  test/2026-12-18_电脑操作按下同步/*.test.mjs test/2026-12-18_电脑操作自身保护/*.test.mjs \
  test/2026-12-19_实例隔离/*.test.mjs test/2026-12-18_沙箱数据保护/*.test.mjs
```

Apple Silicon 上的 Swift 及装配件检查需要已安装 Rosetta 和两套原生组件。构建方法见[电脑操作文档](../../docs/computer_use.md#开发和验证)。

```bash
set -e
for cpu in arm64 x86_64; do
  out="desktop-electron/.cache/mac-native-test-$cpu"
  swiftc -typecheck -parse-as-library -target "${cpu}-apple-macos13.0" -swift-version 5 \
    -module-cache-path desktop-electron/.cache/cu-modules desktop-electron/native/computer-use/*.swift
  swiftc -parse-as-library -target "${cpu}-apple-macos13.0" -swift-version 5 \
    -module-cache-path desktop-electron/.cache/cu-modules \
    desktop-electron/native/computer-use/{Pointer,Applications,SelfProtection}.swift \
    test/2026-12-20_MacComputerUse/Native.swift -o "$out"
  "$out"
done
for stage in .cache .cache/mac-x64; do
  runtime="$PWD/desktop-electron/$stage/rust-app/build/runtime"
  ASTRION_HEADLESS_BIN="$runtime/astrion-headless" ASTRION_RUST_STATIC_ROOT="$runtime/static" \
    node --test test/2026-11-24_Rust后端/desktop_startup.test.mjs
done
```

## 成品与真机验收边界

本轮已验证两套装配目录，尚未使用 Apple Development 证书签署独立桌面应用。签名应用、ZIP 解压件、签名链和解压后启动仍待核验。[成品检查脚本](../2026-12-19_电脑操作Intel/verify_preview.mjs)要求本轮新增的第三个握手字段，旧包按其构建时的协议验证。

真机重点检查单独 Esc 的系统注册和冲突、用户中途移动鼠标、连击或拖动时接管、单窗交还、真实菜单悬停、Retina 与多显示器、虚拟屏、Spotlight 索引以及真实应用的启动转交。Intel 交叉构建及 Rosetta 运行结果不代表 Intel 硬件上的手感、权限或屏幕采集结果。
