# Windows 原生对话框与运行数据目录迁移回归

## 修复范围

- 修正 Rust Windows `IFileDialog` IID 的末两个字节（`5f c8`），恢复文件夹选择和另存为接口创建。
- Electron 目录准备先确认目录是否已经存在，避免对 Windows 盘符根目录调用 `mkdir`。设置文件父目录、无迁移切换和迁移目标父目录共用此逻辑。
- 缺失目录仍递归创建；文件占位和真实权限错误仍向上传递。迁移仍在启动后端前执行，复制校验和失败回退保持原逻辑。

## 执行命令

从仓库或本次工作树根目录执行。Node 测试只使用临时设置和合成文件，不读写实际用户数据。

```bash
node --check desktop-electron/src/rundata.js
node --test test/2026-12-08_WindowsNativeDialogs/rundata.test.mjs
```

Windows 原生 cmd 中启用真实盘符第一层用例（只创建一个带 UUID 的测试目标及其临时 staging，结束后清理）：

```bat
set "ASTRION_TEST_DRIVE_ROOT=E:\"
node --test test/2026-12-08_WindowsNativeDialogs/rundata.test.mjs
```

使用 Electron 内嵌 Node 验证（工作树内需把 Electron 路径替换为主目录已安装依赖的路径）：

```bat
set "ELECTRON_RUN_AS_NODE=1"
set "ASTRION_TEST_DRIVE_ROOT=E:\"
desktop-electron\node_modules\electron\dist\electron.exe --test test/2026-12-08_WindowsNativeDialogs/rundata.test.mjs
```

Windows 原生 Rust 测试（工作树可通过 `CARGO_TARGET_DIR` 复用主目录编译缓存）：

```bat
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml --lib native_actions:: -- --nocapture
```

## 已验证结果（2026-12-08）

- Windows Node 22.14.0：9 passed，0 failed，0 skipped。
- Windows Electron 35.7.5 / 内嵌 Node 22.16.0：9 passed，0 failed，0 skipped。
- Windows Rust 原生测试：3 passed（两个新增 COM 回归及既有原生保存测试）；库测试构建成功，存在其它模块的存量 warning。
- JavaScript 语法和 `git diff --check` 通过。

Node 用例覆盖已存在父目录拒绝 `mkdir`、缺失多层父目录、空目标及元数据、无迁移切换、文件占位、权限失败回退、复制失败 staging 清理、非空目录拒绝，以及真实 `E:\` 第一层目标迁移。成功用例核对复制后的二进制内容、源文件保留、设置提交和 staging 清理。

Rust 用例直接调用 Windows `CoCreateInstance`，核对生产 IID、vtable 的选项读写、标题和建议文件名设置，不调用 `Show`，不会弹出模态窗口。

## 验证边界与额外发现

- 未构建或发布安装包，未对已安装客户端执行界面选择、取消和完整重启迁移验收。
- WSL Node 22.23.0 中，8 个适用用例有 5 passed、3 failed；成功复制链在既有 `fs.cp(source, existingStage, {recursive: true, errorOnExist: true, force: false})` 处收到 `ERR_FS_CP_EEXIST`。不加载项目代码的独立 `fs.cp` 最小脚本也复现。此运行时的行为与以上通过的 Windows Node 和 Electron 版本不同，本次没有改动复制选项，不能宣称 WSL 此版本的迁移已通过。
- 本机未提供 codegraph，影响面用源代码调用检索核对：两个系统对话框均由 `native_actions/platform.rs` 调用 Windows 共用实现；目录辅助函数仅用于本模块三处目录准备。
