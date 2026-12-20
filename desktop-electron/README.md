# Astrion 桌面壳（Electron / Chromium）

macOS 和 Windows 共用 Electron 桌面壳，安装包内嵌 Rust Host 后端。线上版本以[官网下载页](https://astrion.cyjai.com/download.html)读取的下载清单为准。源码中的 Windows 版本与说明维护在 `windows-release.json`，macOS 分别维护在 `package.json` 和 `DESKTOP_CHANGELOG.md`。

## 架构

- `src/main.js` 是 Electron 入口。`src/lifecycle.js` 编排正式包的更新检查、按需迁移数据、启动 Rust Host 和创建主窗口。
- `src/rust-backend.js` 解析后端二进制和静态资源位置。正式包从 `resources/runtime/rust` 启动 `astrion-headless`（Windows 为 `astrion-headless.exe`），后端提供同源页面、API 和桌面本机登录。
- `src/window.js` 和 `src/views/manager.js` 管理窗口与多视图。标签条和侧栏拥有独立的常驻视图，对话视图由同一管理器按标签切换。标签导航的命令、快照和所有权见[桌面导航](../docs/desktop_navigation.md)与[桌面多视图](../docs/desktop_multi_view.md)。
- `src/bridge.js` 提供本机版本、更新、窗口和数据迁移等原生能力。渲染器使用同源 API 和 preload 暴露的桌面接口。macOS 的 `src/shell_env.js` 从登录 shell 限时读取 `PATH`，读取失败时继续使用原来的 `PATH`。

## 源码开发

在仓库根目录构建前端和 Rust 后端，再安装桌面壳依赖并启动。

```bash
npm ci
npm run build
cargo build --locked --release --manifest-path backend-rust/Cargo.toml
npm ci --prefix desktop-electron
npm --prefix desktop-electron run dev
```

开发壳从 `backend-rust/target/release/` 优先取二进制，并加载仓库的 `static/dist/`。设置 `CARGO_TARGET_DIR` 时会从对应目录查找，也可以用绝对路径 `ASTRION_RUST_BACKEND_BIN` 指定已有二进制。修改前端后重跑根目录的 `npm run build`。开发版本可从 View 菜单为当前聚焦视图打开 DevTools。

## 打包与发布

从 `desktop-electron/` 执行 macOS 打包命令。

```bash
npm run build
npm run build:dir
npm run build:rust:app
bash scripts/release_mac.sh [版本]
```

- `build` 生成 `dist/Astrion-<ver>-arm64.dmg`、`Astrion-<ver>-arm64-mac.zip` 和 `latest-mac.yml`。`build:dir` 生成目录包。两者通过 `desktop-electron/scripts/prepare_rust_backend.mjs` 准备 Rust 和 Web 资源。
- `build:rust:app` 用于本地验收，使用 ad-hoc 签名，输出 `dist-rust/mac-arm64/Astrion.app`。macOS 正式更新依赖匹配的 Apple 签名身份和更新清单。
- Windows 在原生 x64 环境从仓库根运行 `node desktop-electron/scripts/build_windows.mjs`。仅生成目录包时加 `--dir`。构建、安装、跨壳升级与验收见 [Windows Electron](../docs/windows_electron.md)。
- 共用启动门槛、构建编号与更新服务见[桌面更新策略](../docs/desktop_update_policy.md)。正式更新包与清单托管在 `https://astrion.cyjai.com/downloads/`。

## 快捷对话

在「设置 → 快捷对话」选择双击修饰键、默认工作区和图片模型。留空时继承全局设置，每次唤起刷新。按系统提示授予平台所需权限。显式启动 Astrion 时会打开主窗口。关闭主窗口后后台继续运行，退出应用时关闭自有后端。源码调试见[快捷模式](QUICK_ENTRY.md)。

## 迁移记录

macOS 于 2026-09-28 从 Tauri/WKWebView 切换到 Electron。Windows 的 Tauri/WebView2 迁移于 2026-11-14 合入，首个 Electron 正式包为 0.10.0。原生模块、图标、迁移扩展和打包脚本均由本目录维护。旧 Windows 客户端的升级补签由 [legacy-updater](legacy-updater/README.md) 独立提供。历史安装包与验证报告沿用当时的版本号。
