# Computer Use 自身保护验收

> 本页保留首版安全包 `sUXxHH` 的历史结果。2026-12-19 起只保护发起操作的实例，原生与控制器测试已同步调整。当前规则和测试包见[实例隔离验收](../2026-12-19_实例隔离/README.md)。

2026-12-19 在 macOS arm64 构建。本轮基线为 `ca0bda72`，下列测试包包含基线之后的本地修改。产品规则见[电脑操作](../../docs/computer_use.md)，配套的路径规则见[沙箱数据保护验收](../2026-12-18_沙箱数据保护/README.md)。

## 试用版本

| 项目 | 核验结果 |
| --- | --- |
| 应用 | `desktop-electron/dist-test-computer-sUXxHH/mac-arm64/Astrion Computer Use.app` |
| ZIP | `desktop-electron/dist-test-computer-sUXxHH/Astrion-Computer-Use-Protection-mac-arm64.zip` |
| Bundle ID | `com.astrion.computeruse` |
| 构建编号 | `34ffda32-8efa-4587-8642-edd6e22e2493` |
| 文件大小 | 148,742,175 字节 |
| SHA-256 | `0e700fd4c4c79d97342e7a35e3fbfcfff77dd0605ff826a7eba392f85e9f7e4b` |

手动启动时沿用桌面资料，先用 ⌘Q 退出其他版本。旧包 `2vX4BT` 保留。新包使用本机 Apple Development 签名，仅供本地试用，未安装、公证或发布。

## 已验证

- [隔离控制器测试](self.test.mjs)的 7 项用例通过。覆盖正式版、测试版、辅助进程、宿主 PID、原生身份标志、同名外部应用、列表与标题探测、旧授权、跨窗口拖动、脚本和连续步骤、授权中途身份改变、OCR 缓存失效、悬浮预览和虚拟屏回收。平台驱动与输入事件使用模拟对象。
- [原生身份测试](Identity.swift)使用临时应用包和符号链接验证宿主、嵌套助手、大小写、相邻路径与同名应用。Swift 宿主及 ScreenCaptureKit 采集代码通过类型检查和正式编译。
- Node 综合回归通过 117 项，含上述 7 项和设置页 4 项。另有 8 项快捷窗口测试在隔离 Chromium 中通过。旧 Chat 夹具各有 12 次 `overflow-tip` 和 `status-layout` 指令警告。
- 正式构建和 i18n 审计通过。ZIP 完整性、解压递归比对通过。原应用、解压应用和两份内嵌驱动均通过严格深度验签，两份应用满足上一版签名要求。
- `app.asar` 中的预览标志和构建号正确。123 个 `src` 文件、170 个前端文件及内置技能逐一比对一致，8 个原生组件的 Mach-O UUID 与输入一致。离线 Cua 补丁指纹为 `cc8c289083d20950ebdfc456c95f8769448c4f0c2c053d10494527b58666bf0e`。装配件、签名包和解压件的隔离驱动都只调用了 `initialize`，返回 `0.76.3`，菜单焦点和按下同步均为协议 1。

## 可复跑的专项检查

在工作树根目录执行以下命令。Swift 测试使用独立临时目录。

```sh
node --test test/2026-12-18_电脑操作自身保护/self.test.mjs
swiftc -parse-as-library -target arm64-apple-macos13.0 -swift-version 5 \
  -module-cache-path desktop-electron/.cache/cu-modules \
  desktop-electron/native/computer-use/SelfProtection.swift \
  test/2026-12-18_电脑操作自身保护/Identity.swift \
  -o _experiments/cu-product-check/protect-identity
_experiments/cu-product-check/protect-identity
```

## 待手动验收

这次没有启动用户的 Astrion、读取真实桌面或尝试向真实应用投递输入。建议用无私人内容的窗口手动检查整屏截图中 Astrion 是否消失，同名外部窗口是否正常可用。用户手动启动与自动化联调的资料边界见[共用桌面数据](../2026-12-17_电脑操作共用桌面数据/README.md)。
