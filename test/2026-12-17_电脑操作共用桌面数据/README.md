# Computer Use 测试版共用桌面数据

2026-12-17 按用户要求，测试版沿用正式桌面端的运行数据和 Electron 资料，保留独立的 macOS 应用名、标识及签名。**两版轮流运行，退出一版后再启动另一版。** 只关主窗口可能留下后台进程，请用 `⌘Q`。上一个独立资料版的文件保留在原处，不会自动合并或覆盖桌面资料。

## 本次成品

| 项目 | 值 |
| --- | --- |
| 版本 | Astrion Computer Use 1.0.4，macOS arm64，Apple Development 本地签名，未公证或发布 |
| 构建号 | `ed44077b-b8c3-4626-aeca-58446721ed7a` |
| 应用 | `desktop-electron/dist-test-computer-kypxjO/mac-arm64/Astrion Computer Use.app` |
| ZIP | `desktop-electron/dist-test-computer-kypxjO/Astrion-Computer-Use-Desktop-Data-mac-arm64.zip` |
| 文件大小 | 161,488,839 字节 |
| SHA-256 | `ee0e6980c95437ea99e3ecec68e57fdf98d035020ce586a50d18e2f835c1899d` |

在此工作树根目录执行以下命令即可启动本次成品。macOS 通过 LaunchServices 打开指定包，授权时确认应用名为 `Astrion Computer Use`。

```bash
/usr/bin/open "$PWD/desktop-electron/dist-test-computer-kypxjO/mac-arm64/Astrion Computer Use.app"
```

## 复用范围

- [启动入口](../../desktop-electron/src/desktop-product.js)在未指定 `ASTRION_COMPUTER_PREVIEW_ROOT` 时不注入预览专用路径。[桌面目录解析](../../desktop-electron/src/rundata.js)沿用 `ASTRION_DESKTOP_DATA_ROOT`、`~/.astrion/rundata_settings.json` 中的 `data_root`、`~/.astrion/astrion-desktop` 的优先级。工作区、模型配置和对话都使用同一份数据，任一版的改动对另一版可见。
- [打包脚本](../../desktop-electron/scripts/build_computer_preview.mjs)保留 `com.astrion.computeruse` 和 macOS 显示名，沿用正式包的 Electron 包名 `astrion-desktop-electron`。本机正式版使用 `~/Library/Application Support/astrion-desktop-electron/`。两版使用同一目录下的单实例锁，Rust 后端另有数据目录独占锁。辅助功能和屏幕录制仍由 macOS 按应用身份管理。
- [自动化隔离](../../desktop-electron/src/computer-use/preview-profile.js)仅在显式传入独立绝对测试路径时生效。常规启动无需指定环境变量，也无需复制任何密钥或数据库。

## 验证记录

1. [目录测试](profile.test.mjs)用模拟主目录验证默认位置、已保存的路径、环境覆盖优先级及显式隔离。与启动、重启、权限、窗口控制等测试合跑，38 项全部通过。
2. [双向读写测试](round-trip.mjs)仅使用工作树内的普通目录包和本次 ZIP 解压包。两者共用一套新建的临时 HOME、桌面目录配置、测试模型、工作区和 Electron 资料。先由普通包创建对话，测试版读取其元数据并创建第二条，切回普通包后读到两条。两个方向尝试启动第二个实例均正常退出，原实例继续提供服务。未在用户真实数据库上执行写入测试。
3. 新包严格验签通过，满足已安装旧测试版 `d2518f74` 的指定签名要求。ZIP 完整性、解压包递归比对、前端构建目录和内置 Skill 比对通过。权限设置页、两种原生弹窗和拖拽文件 URL 测试通过。
4. 独立启动测试检测到用户已运行同一标识的旧测试版，按保护条件退出，未关闭或替换它。本轮没有重新确认独立进程的系统授权结果。前一版的授权归属实验见[历史报告](../2026-12-17_电脑操作授权/README.md)。没有操作用户的系统权限或用户安装目录。

复测需先准备工作树内的两份应用，不能传入「应用程序」目录的安装包。第二个参数可以换成工作树内的全新解压副本。

```bash
node --test test/2026-12-17_电脑操作共用桌面数据/profile.test.mjs
node test/2026-12-17_电脑操作共用桌面数据/round-trip.mjs \
  desktop-electron/dist-rust/mac-arm64/Astrion.app \
  'desktop-electron/dist-test-computer-kypxjO/mac-arm64/Astrion Computer Use.app'
```
