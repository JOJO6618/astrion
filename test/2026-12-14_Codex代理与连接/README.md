# Codex 代理与连接验证

## 离线回归

从仓库根运行。旧版兼容测试通过 `ASTRION_LEGACY_TEST_PYTHON` 指定装有旧项目依赖的 Python 解释器。

```sh
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib -- providers:: model::retry:: net::tests model::tests::
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml --bin astrion-headless subscription_gateway_tests
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml --test responses_contract
```

本次分别通过 85、2、18 项。新用例覆盖全新安装、升级时有无代理、手动关闭后重启、损坏缓存保护、设置 API、TCP 复用与代理变更、真实本机转发、日志脱敏及重试时间。TCP 复用用本机服务观察客户端源端口。生产日志的 `client_cached` 仅指 HTTP 客户端命中缓存。

## 独立 TLS 对照

`tls` 使用独立 Cargo 工作区，不改变产品 TLS 依赖。探针向 ChatGPT Responses 地址发 HEAD，不使用账号、Cookie、请求体或重定向。`proxy` 显式连接本机 7897，省略时关闭应用代理，仍由操作系统路由。`native` 选择平台 TLS，省略时用 rustls。`pool` 在同一客户端连续访问三次。每次超时 10 秒。输出 HTTP 状态或错误类型以及毫秒耗时。

```sh
cargo run --locked --manifest-path test/2026-12-14_Codex代理与连接/tls/Cargo.toml --target-dir backend-rust/target/tls-compare -- proxy pool
```

### 2026-12-14 macOS 本机三轮记录

系统代理和 TUN 同时开启。每轮并行启动四组，每组使用新客户端，Rust 显式代理组再用该客户端连续发两次。Python 组使用 httpx 0.28.1，`trust_env=False`，手动指定相同 HTTP 代理。httpx 的 10 秒是分阶段限制，Rust 探针的 10 秒是单请求总时限。表格中的数字是收到 HTTP 405 的耗时，单位为毫秒。405 说明 HTTPS 已通，服务端拒绝 HEAD 方法。

| 客户端和路径 | 第一轮 | 第二轮 | 第三轮 |
|---|---:|---:|---:|
| Python httpx 显式代理 | 5854 | 7384 | 建连超时 |
| Rust rustls 显式代理，首次 | 超时 | 6113 | 6314 |
| 同一客户端，第二次 | 8408 | 1323 | 345 |
| 同一客户端，第三次 | 733 | 327 | 327 |
| Rust native-tls 显式代理 | 6861 | 7821 | 6532 |
| Rust rustls 无应用代理 | 6104 | 6081 | 超时 |

第一轮第一次超时，第二次也需要重新建连。只统计前一次已收到 HTTP 响应的五次后续请求，耗时中位数为 345 毫秒。样本量不足以比较 TLS 实现的可靠性。没有关闭 TUN，也没有运行带凭据的真实模型 POST 或长时间 SSE。后续可在同一节点、仅系统代理的状态下复测，结合 `codex_network.log` 的阶段和错误类型判断是否还有异常。
