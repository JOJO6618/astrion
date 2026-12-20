# Windows 旧客户端更新补签

Windows 正式版从 0.10.0 起运行 Electron。这里保留最后一版 Tauri 客户端 0.9.3（提交 `e8493697`）使用的公开更新配置和独立签名工具。`updater.json` 用于发布核对，不会改写已经安装的客户端。历史更新说明在 `DESKTOP_CHANGELOG.md`。现行版本号和更新说明仍由 `../windows-release.json` 提供。

在 Windows 仓库根执行。将 `SETUP` 改为已验证安装器的绝对路径。仅正式发布授权下使用既有发布密钥，密钥与签名输出不要纳入仓库。

```cmd
npm ci --prefix desktop-electron\legacy-updater --no-audit --no-fund
set "SETUP=D:\release\Astrion-<version>-windows-x64-setup.exe"
npm --prefix desktop-electron\legacy-updater run sign:updater -- -f "%USERPROFILE%\.astrion-desktop-keys\updater.key" -p "" "%SETUP%"
node desktop-electron\legacy-updater\check-key-id.mjs "%SETUP%.sig"
```

签名工具只安装在这个目录，客户端构建不要求安装它。校验脚本比较签名与旧客户端公钥中的密钥编号，只用于发现选错密钥。完整签名验证由原客户端执行。沿用旧安装器文件名、`.sig`、`latest-windows-x86_64.json` 和 Electron 的 `latest.yml`，不要只更新其中一份。实际发布步骤见 [Windows Electron 发布](../../docs/windows_electron.md)。安装器继续保留 `/UPDATE`、`/R` 和旧安装登记迁移。

## 检查

`node --test test/2026-12-20_Tauri退役/retirement.test.mjs` 在仓库根运行。签名用例使用临时密钥和临时文本，未安装独立 CLI 时跳过。Windows 实机升级按 [跨壳测试](../../test/2026-11-13_TauriToElectron/README.md) 复现。源码迁移不清理旧客户端在本机留下的运行数据或构建目录。
