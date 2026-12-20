# Intel Mac 电脑操作验证

2026-12-19 在 macOS 15.6.1 Apple Silicon 主机上交叉编译。Intel 可执行文件通过 Rosetta 运行。本次没有启动桌面应用、向其他应用发出输入、采集屏幕或更改 macOS 授权。

## 运行范围

- Rust 在 macOS `aarch64` 和 `x86_64` 上共用平台判断，覆盖工具声明、初始状态、运行时通知、执行、媒体引用和会话删除后的释放请求。
- Electron 对 `darwin/arm64` 和 `darwin/x64` 注册管理接口。预加载脚本只在主框架暴露 `astrionComputer`。Windows、Linux 和其他 CPU 不增加入口。
- 仍要求本机桌面桥、有效任务作用域及当前对话开启。应用许可、只读标记、当前实例保护和对远程绑定、Chat 与 Quick Chat 的限制保持不变。

## 可复现检查

在仓库根目录执行。Intel 目标要先安装到 Rust 工具链，Apple Silicon 上运行 Intel 测试需要 Rosetta。

```bash
cargo test --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib computer_use -- --test-threads=1
cargo test --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib --target x86_64-apple-darwin computer_use -- --test-threads=1
node --test test/2026-12-19_电脑操作Intel/platform.test.mjs
```

[后端测试](platform.rs)用独立数据库和本机模拟 HTTP 桥验证开关探测、工具声明、只读标记、关闭时返回拒绝、移除审批作用域及删除后释放。未调用模型或真实桌面。[Electron 测试](platform.test.mjs)运行实际预加载脚本和管理处理器，检查平台、主框架、事件退订、可信来源、缺失驱动、设置权限和默认关闭。

## 构建和检查本机测试包

先按[构建说明](../../docs/computer_use.md#独立签名测试版)准备依赖和本机开发签名证书。以下命令的架构变量只在括号内生效。

```bash
(
  set -e
  export ASTRION_MAC_ARCH=x64
  npm --prefix desktop-electron run build:quick-native
  npm --prefix desktop-electron run prepare-rust-backend
  node desktop-electron/scripts/build_computer_preview.mjs
)
```

将生成的应用路径作为第二个参数传给 `node test/2026-12-19_电脑操作Intel/verify_preview.mjs x64`。[验证脚本](verify_preview.mjs)在对应源码工作树中检查应用和内嵌驱动签名、CPU 架构、构建信息、壳源码、前端资源和内置技能。随后只在临时目录中发送驱动初始化请求，校验版本与两个扩展字段。

## Intel 真机验收范围

在 Intel Mac 上实际检查系统授权、窗口识别、键鼠投递、截图和虚拟屏。ScreenCaptureKit 采集路径要求 macOS 14 及以上。测试版默认复用正式版的桌面资料和单实例锁，打开前先用 `⌘Q` 退出已运行的正式版或旧测试版。两个版本的应用标识不同，系统权限分别管理。[原 ARM 测试包 LQWItw](../2026-12-19_实例隔离/README.md)保留。

## 本轮记录

| 检查项 | 结果 |
|---|---|
| Rust Host 与 Cua 主驱动 | `arm64` 和 `x86_64` 的 release 构建通过，两种驱动均完成协议初始化 |
| Rust 电脑操作回归 | 两种架构各 7 项通过，含本目录的目标检查和桌面桥回归 |
| Node 回归 | 电脑操作、审批、实例隔离和沙箱等共 108 项通过，含本目录 7 项 |
| 原生辅助程序 | Swift 双目标类型检查、两种快捷组件构建通过。Intel 目标会拒绝传入的 ARM 单架构后端 |
| 签名与完整性 | Apple Development 签名。原件、解压件及各自的 CuaDriver 通过严格深度验签。ZIP 自检和解压后递归比对通过 |
| 成品核对 | 24 个 Mach-O 文件均含 `x86_64`，9 个组件的 Intel UUID 与构建输入一致，含上游双架构主题助手。核对 123 个 Electron 源文件、171 个前端文件、内置技能和许可文件 |
| 驱动协议 | 签名原件和解压件均返回 `0.76.3`，`astrionClick` 和 `astrionMenuFocus` 都为 `1` |
| [隔离启动](../2026-11-24_Rust后端/desktop_startup.test.mjs) | Intel 后端及解压后的包内后端分别通过同一组 3 项测试，包含会话启动与重启恢复 |

未签名测试阶段的 Intel 编译产物第一次初始化超过了探测脚本设置的 7.5 秒，重试为 322 毫秒，原因未确认。最终签名原件及解压件按产品的 15 秒窗口检查，初始化进程分别用时 6,907 和 6,629 毫秒。这些是 Apple Silicon 主机上的 Rosetta 数据，不能推算 Intel 真机延迟。

| 本机产物 | 值 |
|---|---|
| 输出目录 | `desktop-electron/dist-test-computer-d8gT4J/` |
| 应用 | `mac/Astrion Computer Use.app` |
| 应用标识 | `com.astrion.computeruse` |
| 构建号 | `96fbe62a-3d33-4215-812f-09931f626c79` |
| 压缩包 | `Astrion-Computer-Use-Intel-mac-x64.zip` |
| 字节数 | `156913156` |
| SHA-256 | `f82d436bb8be328b5ecabc60fe9c6a8dfc81b0fc7918c5bc80b77b657613a07b` |

测试包仅在本地生成，未公证、安装或发布。Git 不包含应用、ZIP 和构建缓存。
