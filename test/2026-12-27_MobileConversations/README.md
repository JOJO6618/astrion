# 移动对话回归

下列命令从仓库根目录运行。先在 `mobile/` 安装依赖。

```sh
(cd mobile && flutter pub get)
(cd mobile && flutter test --no-pub -r expanded ../test/2026-12-27_MobileConversations/controller_test.dart)
```

控制器测试覆盖会话快速切换、离线回显、权限内容变更、首发重试、运行中引导、前后台切换、任务游标和跨页上传。安全存储用插件提供的内存替身，验证读写内容及注销时序。设备上的加密与解锁行为仍需平台验收。

## 本机 HTTPS 联调

先在同一版本构建 `astrion-headless`、`astrion-relay` 与 Web 静态资源。也可用 `ASTRION_HEADLESS_BIN`、`ASTRION_RELAY_BIN` 和 `ASTRION_TEST_STATIC` 指向已有二进制和 `static` 目录。

```sh
python3 -B test/2026-12-27_MobileRemote/run_relay.py --flutter test/2026-12-27_MobileConversations/relay_test.dart
python3 -B test/2026-12-27_MobileRemote/run_relay.py --flutter test/2026-12-27_MobileConversations/phone_relay_test.dart
```

启动脚本为每次测试创建独立临时目录、本地证书、账号、设备配对和模拟流式模型，连接本机回环地址。直接用 `flutter test` 运行这两份文件时，没有夹具环境会跳过。

- `relay_test.dart` 通过实际客户端访问 Rust 端点，验证 Chat 和 Agent 的流式对话、图文、普通文件、重连、停止与历史管理，另验证 Asta 模型配置及图文收发。模型响应为合成文本，Asta 只校验用户消息持久化和附件回读。
- `phone_relay_test.dart` 从 `PhoneHome` 输入文字并发送，检查回复和消息标识，卸载后让新建的 `ConnectGate` 在套接字不可用时读取同一账号的缓存。测试不记录密码、会话存档、邀请码或设备凭证。
