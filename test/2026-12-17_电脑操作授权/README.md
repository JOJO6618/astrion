# Astrion Computer Use 独立测试版与系统授权验收

> 以下是独立资料版 `d2518f74` 的历史记录。后续[共用桌面数据版](../2026-12-17_电脑操作共用桌面数据/README.md)继续使用独立应用标识，与正式版共用桌面资料，需要轮流运行。

2026-12-17 在 macOS 15.6.1、Apple Silicon 上核验。**本轮从 ZIP 解压出的应用已通过 macOS 独立启动验证，两项权限请求都归属于 `com.astrion.computeruse`。** 测试时两项都未获批准，页面显示与系统预检一致。没有替用户拖入系统列表、确认授权或重置隐私权限。授权后的实际效果仍待用户确认。

## 交付物

| 项目 | 核验结果 |
| --- | --- |
| 产品 | `Astrion Computer Use.app`，1.0.4，macOS arm64 |
| 构建编号 | `d2518f74-dd30-4f4c-9802-9040ceada225` |
| ZIP | `desktop-electron/dist-test-computer-Wh56AZ/Astrion-Computer-Use-mac-arm64.zip` |
| 字节数 | 161,488,868 |
| SHA-256 | `c35e9f6e47276156cf36a7fa951ae04397e2f402017b4f7cb39a4936d2533e7a` |
| 签名 | 本机 Apple Development，已验证 Apple 证书链和预期标识。未公证，未公开发布。 |
| 代码基线 | `experiment/computer-use-macos-drivers` 与本地 `main` 同为 `f216aa01`，本次修改留在工作树。 |

`unzip -tq` 通过。用 `ditto` 解压到全新目录，与签名后原包递归比较文件和符号链接，无差异。主程序、Rust 后端、原生宿主、显示器程序及 Cua 驱动均保留可执行位。解压包中的 22 个桌面文件、160 个 Vite 清单资源、清单本身及内置 Skill 与本次源文件或构建结果逐字节相同。包内 `astrionComputerPreview` 为 `true`，版本和构建编号与表中一致。

## 旧包为何一直显示无权限

| 检查对象 | Bundle ID | 签名与资料 |
| --- | --- | --- |
| 正式版 `Astrion.app` | `com.astrion.desktop` | Apple Development，正式版资料 |
| 原测试版 `Astrion-2.app` | `com.astrion.desktop` | ad-hoc，默认与正式版共用资料和单实例锁 |
| 新测试版 `Astrion Computer Use.app` | `com.astrion.computeruse` | Apple Development，独立资料和单实例锁 |

旧包的 `codesign -dr-` 指定要求和正式版不同。macOS 隐私服务 `tccd` 将旧测试包的责任进程定位到 `/Applications/Astrion-2.app/Contents/MacOS/Astrion`，应用标识仍为正式版标识，并记录了以下屏幕录制错误。

```text
Failed to match existing code requirement for subject com.astrion.desktop and service kTCCServiceScreenCapture
```

Finder 改名无法改变包内标识和代码签名。单独一条 `-67050` 不足以确定这个问题，判断依据包括实际责任路径、签名差异和上述匹配失败。

[独立构建入口](../../desktop-electron/scripts/build_computer_preview.mjs)按固定名称和标识构建，每次使用新输出目录。最终 ZIP 解压版通过 `codesign --verify --deep --strict`，也满足上一份独立签名构建 `093c0e82-735c-4c25-96a9-1ff2c17322af` 的指定代码要求。该检查覆盖本机这两次构建，不能保证更换证书或系统升级后仍继承授权。

[启动入口](../../desktop-electron/src/desktop-product.js)在加载偏好和申请单实例锁前设置[专用资料路径](../../desktop-electron/src/computer-use/preview-profile.js)。默认根为 `~/Library/Application Support/Astrion Computer Use/`，隔离 Electron 资料、快捷对话配置、Rust 数据、工作区注册和部署配置。测试版可与正式版同时运行，需要单独登录或配置模型。没有复制正式版的密钥或用户资料，也没有覆盖任一已安装的应用。

## 设置页与拖拽窗口

| 场景 | 改动和验证 |
| --- | --- |
| 切换分区时先出现空白 | 原先每次进入都重建组件，整页等待配置和原生检测一起返回。现在提前挂载、按可见性切换，分开请求偏好与权限。[设置页测试](settings.mjs)延迟检测并来回切换，验证根节点保持同一对象、卡片和开关仍在。视觉观感留给用户验收。 |
| 权限状态 | 两行复用快捷对话的「已授权」「未授权」「检查中…」「尚未确认」。真实预检检查返回类型，再用受控返回覆盖延迟、成功、拒绝、失败和过期响应。重新聚焦会复查，已授权按钮禁用，普通对话调用设置专属接口被拒绝。 |
| 点击「打开授权」 | 两个按钮分别拉起真实 [AppKit 浮窗](../../desktop-electron/native/computer-use/PermissionPanel.swift)。助手从父进程取得当前应用，[主进程](../../desktop-electron/src/computer-use/permissions.js)核对真实路径。测试拦截 `shell.openExternal`，确认请求分别指向 `Privacy_Accessibility` 和 `Privacy_ScreenCapture`，未让测试程序修改用户的系统设置。 |
| 文件拖拽 | [DragItem.swift](DragItem.swift)与生产面板一起编译。图标、名称都命中拖拽源。通过 AppKit 独立命名粘贴板，从生产 `NSDraggingItem` 读回一个 `public.file-url`，精确指向这次解压的应用。未使用通用剪贴板，未模拟用户在系统列表松手。 |
| 生命周期 | [离线回归](permissions.test.mjs)覆盖错误路径拒绝、两种权限间切换、获准及视图销毁时关窗。旧请求不能关闭新窗口，模型不能调用设置管理操作。 |

## 为什么单独验证启动方式

从已获权的正式 Astrion 直接派生 Playwright Electron 时，原生预检曾返回两项 `true`。该次系统记录的责任主体是 `com.astrion.desktop`。这能检验页面和原生组件，无法证明测试版独立启动后有权限。

[LaunchPreview.swift](LaunchPreview.swift)通过 `NSWorkspace.openApplication` 启动指定解压包，[launch-services.mjs](launch-services.mjs)只连接这个新测试资料目录的随机本机端口，并在受管设置页对比原生预检与两行状态。已有同标识实例时拒绝启动，结束时只正常退出本次实例。

最终解压版在本次测试中用 1,306 毫秒等到隔离会话就绪。以下为实际回读，耗时仅代表一次运行。

```text
LaunchServices accessibility false 未授权
LaunchServices screen_recording false 未授权
```

`2026-12-17 14:33:40–14:34:01` 的本机 `tccd` 记录中，责任进程 PID 75283 使用 `com.astrion.computeruse`，请求进程指向同一解压包的 `Contents/Resources/computer-use/host`。辅助功能和屏幕录制各匹配到 4 条记录，该应用标识的既有代码要求匹配失败记录为 0。记录条数不代表用户授权次数。

早期将自定义测试资料根放在 `/var/folders/…/T/` 下时，Rust 后端曾报 `Not a directory (os error 20)`。相同签名应用使用工作树内新建的隔离目录后启动成功，最终 ZIP 也在带空格的新目录通过。具体报错路径尚未定位。测试没有使用或覆盖用户已有的默认资料目录。

## 回归与复测

- 34 项 Node 测试全部通过，含 26 项电脑操作、4 项授权和 4 项普通桌面启动。普通版产品名仍为 `Astrion`。
- 前端构建、文案审计和电脑操作设置组件及双语词条 ESLint 通过。设置外壳相对 `HEAD` 保持 0 条告警，导航文件保持既有 1 条，无新增。首轮全库中已有的未知工具断言失败和全仓 lint 警告见[首轮报告](../2026-12-17_ComputerUse集成/README.md)，本轮未改 Rust 业务代码。
- [成品联调](../2026-12-17_ComputerUse集成/package.mjs)在最终签名包上通过。普通 Agent 通过本机模拟模型操作自建夹具，计数增加，双路预览解码成功，许可可撤销，停用保留虚拟屏、删除对话回收。Asta 实际返回 `status`。该联调使用派生启动，独立授权归属以本页 LaunchServices 实验为准。

在仓库根目录按[构建说明](../../docs/computer_use.md)准备应用。下面以本次输出目录为例。新构建应使用当次返回的目录。仅在首次封装时执行 `ditto -c`，已存在的 ZIP 保持原样。

```bash
set -e
out=desktop-electron/dist-test-computer-Wh56AZ
app="$out/mac-arm64/Astrion Computer Use.app"
zipfile="$out/Astrion-Computer-Use-mac-arm64.zip"
if [ ! -e "$zipfile" ]; then
  ditto -c -k --sequesterRsrc --keepParent "$app" "$zipfile"
fi
unzip -tq "$zipfile"
shasum -a 256 "$zipfile"
mkdir -p _experiments/cu-mac/swift-cache
check=$(mktemp -d _experiments/cu-mac/checked-preview-XXXXXX)
ditto -x -k "$zipfile" "$check"
copy="$check/Astrion Computer Use.app"
diff -qr --no-dereference "$app" "$copy"
codesign --verify --deep --strict -R='identifier "com.astrion.computeruse" and anchor apple generic' "$copy"

suite=test/2026-12-17_电脑操作授权
node --test test/2026-10-05_程序坞与窗口截图/desktop_startup.test.mjs \
  test/2026-12-17_ComputerUse集成/*.test.mjs "$suite"/*.test.mjs
swiftc -parse-as-library -swift-version 5 -module-cache-path _experiments/cu-mac/swift-cache \
  "$suite/LaunchPreview.swift" -o _experiments/cu-mac/LaunchPreview
swiftc -parse-as-library -swift-version 5 -module-cache-path _experiments/cu-mac/swift-cache \
  desktop-electron/native/computer-use/PermissionPanel.swift "$suite/DragItem.swift" \
  -o _experiments/cu-mac/DragItem
_experiments/cu-mac/DragItem "$copy"
node "$suite/launch-services.mjs" "$copy"
node "$suite/settings.mjs" "$app"
```

人工验收时保留正式版，把 `Astrion Computer Use.app` 放到固定位置并打开。进入「设置 → 电脑操作」，分别点两项「打开授权」。拖动小窗里的图标或名称，打开对应开关。若 macOS 提示退出并重新打开，选择测试版。回到设置确认两行均变为「已授权」，随后可在普通 Agent 的「＋」中开启电脑操作并检查 `status`。
