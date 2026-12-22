# 浏览器单入口回归

在仓库根目录执行。测试使用合成网页、凭据和对话，不访问个人浏览器资料。

```bash
cargo test --locked --manifest-path backend-rust/Cargo.toml --lib browser_use -- --nocapture
cargo build --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --bin astrion-headless
python3.11 -B test/2026-12-22_浏览器工具聚合/browser_http.py
python3.11 -B test/2026-11-30_工具禁用与稳定注入/tool_injection_http.py
python3.11 -B agentskills/skill-creator/scripts/quick_validate.py agentskills/browser-use
```

- `protocol.rs` 为每个动作提供最小示例，比对远程与本机动作、技能表、流式显示、回放名称、原始调用、混合批次和非法参数。字符数按启用意图后的紧凑 JSON 数组统计，不包含技能正文、提供商转换和模型分词。
- `bridge.rs` 保留真实 Rust 任务、数据库、权限和 HTTP 传输，只模拟 Electron 控制桥。检查开关切换、只读拦截、Asta 声明、标签参数和截图保存与读取。
- `browser_http.py` 在 macOS 使用临时工作区和独立的 Rust Host，模拟本机桌面控制桥和模型端点。七轮模型请求覆盖 `read_skill` 实际读取、工具关闭仍声明、空闲开关通知、同批非法和合法调用、历史回放及冻结提示词。仅 `tabs` 的一次合法请求应到达模拟控制桥。
- `tool_injection_http.py` 另验普通工具开关、延迟工具、MCP 刷新和压缩。它检查发送给模型的文本回执。

真实 Electron 驱动另跑 `test/2026-11-09_AI浏览器工具/electron_harness.mjs`。桌面成品回归需指定新构建的 `ASTRION_TEST_APP`，双机和 Windows 验收需要各自环境。独立测试不代表这些实机组合已经验收。
