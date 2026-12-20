# Tauri 桌面壳退役与升级回归

在 `cleanup/dead-code-20261220` 工作树上，以首轮清理提交 `89f08d6f` 为基线。当前批次仅本地修改，未提交、未发布，未接触用户数据和正式签名私钥。旧版可构建源码、旧壳退役前快照和本次测试结果分开记录。

## 75 个文件的去向

[逐文件迁移表](migration.tsv) 含旧路径、完整 Git 对象、处置与新路径。18 个文件迁入 `desktop-electron/`，另 57 个旧文件退出当前源码树。其中 `tauri.conf.json` 的应用标识及更新配置单独提取。旧壳入口、WebView2 实现、原壳快捷窗口集成、构建配置和生成文件可从历史获取。

| 数量 | 现位置 | 证据和职责 |
| --- | --- | --- |
| 4 | `native/windows-helper/src/{keyboard,wgc,capture_windows,image}.rs` | 逐字节一致。原 `windows.rs` 对应 `capture_windows.rs`。`main.rs` 直接声明模块，监听、窗口枚举、WGC 和图像裁剪仍由 Windows Helper 调用。 |
| 4 | `assets/` | `.ico`、`.icns`、两份 PNG 逐字节一致。更新两平台打包配置和开发态托盘路径。 |
| 6 | `browser-migration-extension/` | 扩展逐字节一致，Windows 资源包内仍使用 `resources/browser-migration-extension`。 |
| 1 | `scripts/prepare_rust_backend.mjs` | 装配入口随 Electron 迁移，正式与实验目录包、Windows 构建及测试使用新路径。保留 Linux 和 WSL 安装资源分支。 |
| 3 | `legacy-updater/` | 旧更新历史逐字节一致。独立的 `package.json` 与锁文件只用于旧客户端补签。 |

共 15 个迁入文件与原 Git 对象逐字节一致。另外，当前 `desktop-electron/build/installer-windows.nsh` 与 `89f08d6f` 也逐字节一致。正式 Electron 的 `files`、`extraResources` 不包含 `legacy-updater/`。本次 macOS staging 目录中没有该目录。旧 checkout 的本地构建目录继续被忽略。

## 旧版 Windows 如何更新

- `legacy-updater/updater.json` 保留 `com.astrion.desktop`、原公钥、更新端点和 `passive` 安装方式。逐项比对 `e8493697`、`89f08d6f` 的同名配置。测试固定公钥文本的 SHA-256 与端点，避免误换更新身份。
- [独立补签工具](../../desktop-electron/legacy-updater/README.md) 锁定 `@tauri-apps/cli@2.11.5`。`check-key-id.mjs` 比较标准 Minisign 记录中的密钥编号，用于发现误用签名密钥。完整签名验证由更新客户端执行。本次只用了临时密钥与临时文件。
- [Windows 发布说明](../../docs/windows_electron.md) 仍要求旧版的 `latest-windows-x86_64.json`、同名安装包和 `.sig`，以及 Electron 的 `latest.yml`。保留 `/UPDATE`、`/R`、旧安装目录与卸载登记校验。未运行正式签名、安装、上传或发布。

## 验证结果

| 项目 | 本次证据 | 边界 |
| --- | --- | --- |
| Node | 34 项通过，0 跳过。包括临时密钥真实签名、匹配公钥通过、无关公钥编号拒绝、NSIS 保护标记、资源装配、守护进程与启动回归 | 平台分支由 VM 隔离模拟，NSIS 只检查契约 |
| Python | 退出安装保护 11 项通过 | 回归夹具 |
| Web 和 CLI | `npm run build --silent`、`npm --prefix cli run typecheck --silent` 通过，构建仍有大分块提示 | 首轮 Vue 全量类型检查的工具链缺口见[原报告](../2026-12-20_死代码清理/README.md) |
| macOS 装配 | 正式 `prepare-rust-backend` 入口复用当前工作树调试二进制，144 条 manifest 记录涉及的 166 个去重文件全部存在，后端已复制 | 未构建发行包或验收桌面窗口 |
| Windows 原生代码 | 隔离探针直接引用迁入的四个模块，`cargo check --offline --tests --target x86_64-pc-windows-gnu` 通过 | 完整 Helper 的 `libsqlite3-sys` 编译缺少 `x86_64-w64-mingw32-gcc`。探针没有 SQLite，未链接或运行 Windows 程序 |
| 文件检查 | 全部迁入文件对照旧版，检查构建路径、文本行尾、`git diff --check` 和补丁正反向预检 | 不覆盖外部发布机自有脚本 |

本轮未在 Windows 上构建完整 Helper 和 NSIS、安装或从 0.9.3 实机更新，也未进行 Linux 实机测试。此前版本的升级实测只能作为历史依据。发布前仍需用新构建的隔离安装包复测旧版自动升级、Electron 自更新、安装目录与数据保留、快捷键、截图和授权导入。

## 可复跑的回归

在已有项目依赖的工作树运行。独立签名依赖缺失时，临时签名用例会跳过，应核对最终跳过数。

```bash
npm ci --prefix desktop-electron/legacy-updater --ignore-scripts --no-audit --no-fund
node --experimental-vm-modules --test \
  test/2026-11-13_WindowsElectron/migration_contract.test.mjs \
  test/2026-12-20_Tauri退役/retirement.test.mjs \
  test/2026-10-05_程序坞与窗口截图/{desktop_startup,lifecycle}.test.mjs \
  test/2026-12-20_死代码清理/*.test.mjs
python3.11 -B -m unittest discover -s test/2026-10-07_桌面端更新安装退出闸门 -p 'test_*.py'
```

## 历史复现

- 真实 0.9.3 安装夹具使用单独签出的 `e84936971763b39bd33c7525a3bb15c91a2feca1`，按[跨壳回归说明](../2026-11-13_TauriToElectron/README.md)设置 `ASTRION_LEGACY_CHECKOUT`。`89f08d6f` 的旧壳主入口已是退出占位程序。
- 旧 WebView2 的 `host.py`、`production-probe`、`test_ui.cjs` 依赖当时源码，查阅 `89f08d6f`。独立 `native-probe` 已改引新的 WGC 路径。旧 `test/2026-10-05_Windows快捷窗Esc` 对应当年的测试版本，`test/2026-11-13_WindowsElectron/preflight.py` 记录原环境探测。旧 Python `test_exports.py` 的 worker 在 `0256001c` 已退出，现行导入实现位于 Windows Helper 的 `chrome_import/`。
- 以上历史材料刻意保留其年代信息。当前产品构建和运行入口不需要 `desktop/`。
