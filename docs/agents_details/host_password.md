# Host 网页可选密码保护（完整）

> 对应 `AGENTS.md` §21，初版从 2026-10-08 的规范拆出，后续随实现更新。
> 用途：`AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单在此查阅。
> 若与代码冲突，一律以代码为准，并回来同步本文与 `AGENTS.md`。

---

## 21) Host 网页可选密码保护（2026-10-08）

- **默认免登录**：未运行密码脚本、缺少配置时沿用现有回环免登录。禁止按监听地址或推测公网状态强制初始化；存在但损坏的密码配置必须报错，不能静默降为免登录。
- **唯一开启/重设入口**：`./backend-rust/target/release/astrion-headless host-password --password 'YOUR_PASSWORD'`，密码通过参数直接指定（8–1024 字符，保留空白）。脚本使用服务同一配置解析的 `DATA_DIR`，可加 `--data-dir` 显式指定。每次执行开启保护并撤销旧网页登录会话；不依赖 Astrion CLI，不打印密码。
- **凭证存储**：`backend-rust/src/web_auth/credentials.rs` 管理 `<DATA_DIR>/host_auth.json`。命令重设与网页关闭共用跨进程锁，原子写入，Unix 权限为 0600。普通读取缺文件时不创建，写入拒绝符号链接。
- **散列格式**：Rust 使用 scrypt，参数为 n=32768、r=8、p=1、64 字节，沿用 Werkzeug 的格式和随机盐。原有密码可继续校验。
- **网页认证**：`backend-rust/src/web_auth/` 实现 `/host-login` 和设置页的关闭操作。nonce 与 generation 共同校验，密码状态变更撤销旧会话。启用后拒绝普通账户登录或注册，关闭后恢复现有回环访问限制。
- **桌面豁免**。壳启动后端时注入 `ASTRION_DESKTOP_VERSION`。桌面本机登录使用此豁免，密码管理维持桌面端原有的不可用状态。Electron/Tauri 设置 `TERMINAL_SANDBOX_MODE=host`、`WEB_SERVER_HOST=127.0.0.1`、`ASTRION_IGNORE_DOTENV=1`。网页 JS、HTTP 头和 query 参数不能授予豁免。
- **会话时限**。桌面本机确认登录后，会话保存在进程内，Cookie 省略 `Max-Age` 和 `Expires`。应用重启后由启动预登录建立新会话。普通 Host 网页和配对网页会话的空闲期限为 30 天，访问时滑动续期。后端重启后要重新登录。认证前挑战保留 15 分钟。
- **配对网页**。完整 Host 的 Relay 适配器为转入进程的请求设置配对来源标记。普通网络请求无法设置该标记。无论 Host 由桌面壳还是 Web 服务启动，配对网页的登录提示、密码校验与会话版本检查都读取实际密码配置。无密码时可通过正常 `/host-login` 登录。每个设备网页会话的 Host Cookie 独立存于内存。参见 `docs/astrion_remote.md`。
- **本机 Bearer 独立**：`gateway_auth` 只注入请求内身份，不发行浏览器 nonce/Cookie。有效凭证只能在支持该装饰器的路由豁免 CSRF；无效 Bearer 不回退 Cookie。`security` after_request 清理临时 session 并阻止持久化，full/headless 共用；API v1 保留自己的认证。
- **运行任务保持**：密码变更不走 logout、不清理终端/任务，不取消正在运行的工作。新网页请求需按当前密码版本认证。
- **隔离回归**：`cargo test --locked --manifest-path backend-rust/Cargo.toml --lib web_auth::tests`。`test/2026-10-08_Host密码保护/` 保留早期 Python 验证记录。桌面启动与 Windows 文件锁等系统行为分别在实际平台验收。
