# Astrion Remote Android 更新验证

## 构建与更新源

从 `mobile/` 目录执行。通过本机环境提供签名材料，见 `mobile/README.md`。测试构建前将 `REMOTE_TEST_FEED` 设为 `test-` 后跟 18 个随机小写十六进制字符，前后两包用同一个值。正式构建前取消该环境变量。正式包与测试包使用同一包名、同一证书，覆盖时检查构建号。不要向正式用户提供测试渠道包。

```sh
flutter build apk --release --target-platform android-arm64 --build-name 0.9.9 --build-number 60
# 先单独保存 60，再构建 61
flutter build apk --release --target-platform android-arm64 --build-name 1.0.0 --build-number 61
flutter test --no-pub ../test/2026-12-30_RemoteAndroidUpdate/controller_test.dart
```

核对 `aapt dump badging` 的包名、版本及唯一 `arm64-v8a` 声明，并检查压缩包 `lib/` 不含其他 ABI。使用 `apksigner verify --print-certs` 核对前后 APK 的签名。已安装不同签名的旧开发包不能直接覆盖。不要为测试清除用户手机数据。

## 发布协议

下载目录为 `https://astrion.cyjai.com/downloads/remote/android/`，测试子目录为 `<REMOTE_TEST_FEED>/`。手机只访问该源，独立于 Relay。更新日志按构建号降序，第一项为最新版本，历史项只包含版本、构建号、日期和两种语言的说明。下表为字段定义。

| 字段 | 取值 |
| --- | --- |
| `application_id` | `com.cyjai.astrion.mobile` |
| `abi` | `arm64-v8a` |
| `channel` | 正式版为空字符串，测试版为测试子目录名 |
| `releases` | 最多 200 条，按 code 严格降序 |
| `releases[].version` | 三段数字的公开版本号 |
| `releases[].code` | 全局递增的 Android versionCode |
| `releases[].date` | YYYY-MM-DD |
| `releases[].zh`、`en` | 中英文纯文本更新日志 |
| `releases[0].sha256` | 最新 APK 的小写十六进制 SHA-256 |
| `releases[0].size` | 最新 APK 的字节数 |

最新文件名为 `Astrion-Remote-<version>-<code>-arm64.apk`。执行 `java tool/SignRemoteFeed.java <目录>/releases.json` 生成相邻的 `releases.json.sig`。签名覆盖原始 UTF-8 字节，算法为 SHA256withRSA，公钥来自当前安装应用的签名证书。禁止替换已签名清单的空白、换行或编码。清单与签名须同时更新并避免 CDN 长缓存。仅提供当前 APK，过期文件移出公开目录，不能只在界面去掉链接。检查整个 HTTPS 包和非零起点的 Range 请求响应。

## 实测路径

1. 在独立的 ARM64 测试设备装 60，冷启动并等待顶部提醒。测试不必登录。点击关闭或稍后再说，冷启动不再提醒，在软件更新中仍能手动查看和下载。
2. 关闭面板后进度出现在顶部，暂停并继续，退入后台后恢复，核对完成后只显示打开安装。下载前校验清单，下载后及打开安装前分别验证哈希、包名、证书和版本。
3. 首次进入系统设置授权，返回后应自动出现系统更新确认。取消一次，再点击安装，确认无需重新下载。系统确认更新后回读 61，重开不弹日志。历史页只有说明，没有历史下载入口。
4. 真机登录的用户另行核对已有配对、登录、草稿和偏好。模拟器 `emulator.py` 只处理 `emulator-5586` 上名为 `RemoteQA` 的独立 AVD，不会连接用户手机。
