# 启动 / 构建 / 打包命令（完整）

> 对应 `AGENTS.md` §2，初版从 2026-10-08 的规范拆出，后续随实现更新。
> 用途：`AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单在此查阅。
> 若与代码冲突，一律以代码为准，并回来同步本文与 `AGENTS.md`。

---

## 2) 当前可用启动/构建命令（已按代码核对）

### Host Web

- 构建 Rust 后端：`cargo build --locked --release --manifest-path backend-rust/Cargo.toml`。
- Ubuntu 24.04 x86_64 在完成 `npm ci`、前端构建和上述 Rust 构建后执行 `sudo bash scripts/setup-linux.sh`，默认包含沙箱、Chrome 及密码服务。预检与离线方式见 [Linux 浏览器](../linux_browser.md)。
- Host Web 通过 `./start.sh` 或 `start.bat` 启动 Rust 服务，沿用 `.env`、`settings.json` 和环境变量。
- 可选参数：`--path ./project --port 8091 --thinking-mode`。未指定监听地址时使用 `127.0.0.1`。`--bind`、`WEB_SERVER_HOST` 或 `server.host` 可显式指定 IP。`--debug` 为 Rust 进程启用诊断。
- 自备的二进制和资源通过 `ASTRION_RUST_BACKEND_BIN` 和 `ASTRION_RUST_RESOURCE_ROOT` 配置。资源目录包含已构建的 `static/dist`。
- 独立 headless 使用 `astrion-headless --workspace DIR --data-dir DATA_DIR --port 8092`，与 Web 共用相同数据目录时只运行其中一个进程。
- 旧 Flask 对照测试需要相应历史版本的测试依赖及源码，可用提交 `fb0a27032` 作为参考；源码版和安装包均不加载该实现。

### Frontend（根目录）
- 安装依赖：`npm install`
- 构建：`npm run build --silent 2>&1 | tail -n 5`（默认只看最后 5 行，减少 Vite 构建资源列表等无关输出）
- 开发监听（当前脚本是 build watch）：`npm run dev`
- Lint：`npm run lint`

### 手机应用（`mobile/`）

在 `mobile/` 运行 `flutter pub get`、`dart analyze lib`，使用 `flutter build apk --release` 或在 macOS 配置 Xcode 签名后运行 `flutter build ipa --release --export-method development`。用 `python3 tool/export_ios.py <签名归档> --model <硬件型号> --output <新目录>` 同时导出并验证通用和机型裁剪开发包。本地签名、平台测试和离线资源验证见 [构建说明](../../mobile/README.md)。手机应用的构建不依赖 Web 的 Vite 产物。

### CLI（opentui / bun）
- 运行环境：bun ≥1.3（opentui FFI；node ≥26.4 亦可，本机 node v24 不可用）
- 开发启动：`bun cli/src/main.tsx`（或 `npm --prefix cli run dev`）
- 类型检查：`cd cli && ./node_modules/.bin/tsc --noEmit`
- 可执行命令名：`astrion`（已装到 `/opt/homebrew/bin/astrion` → `cli/bin/astrion` symlink，bun wrapper 支持 symlink 解析；`--version`/`--help` 快速退出不启 TUI；后续 `bun build --compile` 单文件分发）
- CLI 自启动默认使用 Rust。源码安装先运行 `cargo build --locked --release --manifest-path backend-rust/Cargo.toml`；CLI 与 Host Web 共享源码 `.env`、部署设置和环境变量的解析规则，默认使用源码资源。可通过 `ASTRION_RUST_BACKEND_BIN` 和 `ASTRION_RUST_RESOURCE_ROOT` 指定二进制和资源。显式连接已有 Gateway 不加载源码 `.env`；Rust 实验模式仍使用隔离数据目录和经 `node desktop-electron/scripts/prepare_rust_backend.mjs` 准备的 staging 资源。
- 依赖安装：沙箱网络受限时不跑 npm/bun install，从 `cli-redesign-demo/node_modules` 铺平（版本以 `cli/package.json` 为准）

### Desktop（`desktop-electron/`，macOS 与 Windows 共用 Electron/Chromium）
- **引擎迁移记录**：macOS 自 2026-09-28 起使用 Electron（`b53e8c3a`）。Windows 迁移于 2026-11-14 合入（`7cb8f769`），同日首次正式发布 0.10.0。测试包沿用迁移时的编号，历史更新验收见 `test/2026-11-14_Windows更新实机/README.md`。
- **Windows 构建**：Windows x64 原生环境执行 `node desktop-electron/scripts/build_windows.mjs`，`--dir` 仅生成目录包，已有本次前端及 helper 可加 `--skip-frontend --skip-native`。目录包与 NSIS 均内嵌 Rust Host 后端，固定 `--publish never`。版本与说明独立于 macOS，权威为 `desktop-electron/windows-release.json`。NSIS、Job 回收、一次性 stdin 凭据与隔离烟测见 `docs/windows_electron.md`。
- 形态：Electron 主进程与 Rust Host sidecar，主窗口由独立标签条、独立侧栏和按标签管理的内容视图组成。控制桥负责更新、窗口和数据目录等原生能力，标签导航走后端命令与版本快照。见 [桌面导航](../desktop_navigation.md)与 [Electron 开发说明](../../desktop-electron/README.md)。
- **迁移失败记录**。设置页「运行数据目录」从 `/api/desktop/rundata/info` 读取 `last_error`，只在详情中显示上次失败。点击「清除此记录」才向 `/api/desktop/rundata/dismiss-error` 提交 `error_id`。桌面壳串行处理配置写入，拒绝清除已变更或待迁移的记录。查看详情和关闭浮层不写配置。回归见 `test/2026-12-20_RunDataError/`。
- 开发：根目录依次执行 `npm ci`、`npm run build`、`cargo build --locked --release --manifest-path backend-rust/Cargo.toml`、`npm ci --prefix desktop-electron` 和 `npm --prefix desktop-electron run dev`。开发壳优先使用 `backend-rust/target/release/` 的 Rust 二进制。
- macOS 的 `npm run build` 与 `npm run build:dir` 按 `ASTRION_MAC_ARCH`（默认 Node 进程架构）打包 Rust 后端及[电脑操作组件](../computer_use.md#开发和验证)。交叉编译 Intel 时在运行 npm 前设置 `ASTRION_MAC_ARCH=x64`，原生文件进入 `.cache/mac-x64/`。本地目录包用 `npm run build:rust:app`，Apple Silicon 输出 `dist-rust/mac-arm64/Astrion.app`，Intel 输出 `dist-rust/mac/Astrion.app`，包含原生 Quick Chat 组件与更新策略界面资源。该入口使用 ad-hoc 签名并运行严格校验。
- **构建编号与更新策略**：Windows 构建入口与 macOS `npm run build` / `npm run build:dir` 为每次构建生成独立 UUID，写入打包元数据 `astrionBuildId`；Windows 构建回执同时记录 `build_id`。可用 `ASTRION_BUILD_ID` 显式指定 1–128 位安全 ASCII 标识，不同构建应保持唯一。macOS 必须经 `scripts/run_builder.mjs`（npm 脚本已接线）传入编号。修改壳、策略客户端或内嵌后端后必须完整构建，禁止仅用旧 `win-unpacked --prepackaged` 重包安装器来交付这些修改。启动门槛、官网独立策略服务与先服务后客户端的部署顺序见 `docs/desktop_update_policy.md`；旧客户端不具备新策略能力。
- 关键差异：窗口拖拽走 `app-region` CSS（_tab-strip.scss）；红绿灯 `trafficLightPosition` 一行配置；菜单不占 Cmd+W/Cmd+T（留给前端标签条，关窗=Cmd+Shift+W）；子进程 `ASTRION_IGNORE_DOTENV=1`（防仓库 .env 强制覆盖数据根）；Ctrl+Enter/拖放原生正常（WebKit 特有问题全消）
- 打包发布：`electron-builder`（dmg+zip+latest-mac.yml，签名=Apple Development 证书）；`bash desktop-electron/scripts/release_mac.sh [版本]`；安装后 ~458MB（Chromium 244MB 为换引擎固有代价）。详细坑与决策见 `desktop-electron/README.md` 与项目记忆 `desktop_electron_shell`
- **快捷对话**：macOS 和 Windows 共用 `/settings/quick-chat` 设置。快捷默认工作区/模型留空分别继承 host 工作区目录的 `default_workspace_id` 与个性化 `default_model`，每次唤起刷新；模型须支持图片，不可用时提示，不擅自换模型。启用后保留现有单一 Host 后端与菜单栏；**显式启动应用自动打开主窗口，启动期间的程序坞激活意图保留到后端就绪**，关闭主窗口隐藏而不退出。macOS 快捷窗及截图覆盖层不设置 `skipTaskbar=true`，避免将整个应用转为 UIElement；主应用保持 regular 身份。当前必须先启动应用，登录自启动延后实现。原生 Swift 监听与截图辅助程序由 `build:quick-native` 编译并随包签名，快捷对话来源为 `metadata.quick_entry=true`，快捷菜单按工作区仅查询该来源且先过滤后分页。详细说明见 `desktop-electron/QUICK_ENTRY.md`。
- **macOS 浮窗跨桌面身份（2026-10-05）**：快捷窗与截图覆盖层统一调用 `desktop-electron/src/quick/workspace-visibility.js`，`setVisibleOnAllWorkspaces` 必须同时设置 `visibleOnFullScreen: true` 和 `skipTransformProcessType: true`。只禁用 `skipTaskbar` 不足以阻止 Electron 将应用切换为 UIElement；默认全屏兼容变换也会隐藏程序坞并影响运行点。真实 Electron 的 Foreground 身份检查见 `test/2026-10-05_程序坞全屏浮窗/`。

- macOS 的 `build:quick-native` 同时生成双架构 `speech.node`。使用 `npm --prefix desktop-electron run build:rust:app` 验收主包的语音和麦克风用途声明。详见[语音输入与测试](../macos_voice_input.md)。

### Windows 旧客户端更新兼容

桌面运行与构建统一在 `desktop-electron/`。`scripts/prepare_rust_backend.mjs` 从仓库根读取资源，图标位于 `assets/`，Windows 键盘与截图模块在 `native/windows-helper/src/`。正式 Windows 安装器仍支持旧客户端的升级参数、原位替换和用户数据保留。

`desktop-electron/legacy-updater/` 只为 Windows 旧版更新提供签名工具、原公钥与发布历史，独立安装，禁止打入客户端。补签、双清单和旧版安装回归见 [Windows Electron](../windows_electron.md)。旧壳的实际 0.9.3 发布基线为 `e8493697`，退役前的源码记录见 `89f08d6f`。

### 本地视频工具构建

桌面 `stageRustBackend` 按目标架构调用 `desktop-electron/scripts/build_video_tools.mjs`，只在 `runtime/rust/video-tools` 装入本包的 FFmpeg、FFprobe、共享库和许可证。无需在最终用户设备上下载或修改 PATH。缓存位于 `desktop-electron/.cache/video/`，首次构建从 ffmpeg.org 获取 FFmpeg 8.1.2 并校验固定 SHA-256，离线构建可预置同名源码包 `ffmpeg-8.1.2.tar.xz`。macOS 需要 Xcode 命令行工具，分别用 `node desktop-electron/scripts/build_video_tools.mjs arm64` 和 `node desktop-electron/scripts/build_video_tools.mjs x64` 检查。Windows 本机构建需要 MSYS2 UCRT64、make、tar、bzip2、xz、MinGW-w64 GCC、pkgconf 及 zlib，默认 `C:\msys64`，可设置 `MSYS2_ROOT`。

AV1 软件解码使用目标架构的 dav1d 7 ABI。macOS 需有 `pkg-config`，优先读取 `ASTRION_DAV1D_PREFIX` 或目标架构 Homebrew `opt/dav1d` 下的头文件、pkg-config、动态库及 COPYING。未指定前缀且没有对应 Homebrew 动态库时，`video_sources.mjs` 用 Python 3.9+、Ninja 和 clang 在构建缓存内编译 dav1d，不需要 Rosetta、NASM 或全局安装 Meson。离线构建可在同一缓存预置 VideoLAN 的 `dav1d-1.5.4.tar.xz` 和 PyPI 的 `meson-1.9.1-py3-none-any.whl`，脚本会验证 SHA-256。Windows 构建机需要 UCRT64 的 `mingw-w64-ucrt-x86_64-dav1d`。缺失必要的解码库会中止打包。

发布前逐平台检查随包依赖和许可文件，并按 FFmpeg 许可要求提供对应源码与构建说明。源码 Host 使用本机提供的 FFmpeg/FFprobe，需支持 `fd:` 协议。纯浏览器或手机控制端无需安装。验证见 `test/2026-12-21_Agent视频理解/README.md`。
