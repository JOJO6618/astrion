# Linux Host Web 内置浏览器

## 从源码安装

首批支持 Ubuntu 24.04 x86_64、systemd 255 和 AppArmor。使用与 Host 相同的普通账号完成仓库 [README](../README.md) 中的初始化、依赖安装和构建。Node.js 至少 22.13。更新时先退出正在使用这套组件的 Host，确认没有活动下载。

```bash
npm ci
npm run build
cargo build --locked --release --manifest-path backend-rust/Cargo.toml
bash scripts/setup-linux.sh --dry-run
sudo bash scripts/setup-linux.sh
sudo bash scripts/setup-linux.sh --status
./start.sh
```

`setup-linux.sh` 是源码构建后的统一系统安装入口，默认安装既有沙箱助手、Chrome for Testing、系统依赖和浏览器密码库。它不启动 Host。直接用 root 执行安装器时用 `--user <普通用户名>` 指定运行账号，随后由该普通用户启动 Host。只装浏览器使用 `--browser`，只装沙箱使用 `--skip-browser`。原有 `setup-linux-sandbox.sh` 仍可单独使用。可在工作区外调用脚本的绝对路径。使用非默认 Cargo 输出目录时，需将安装用二进制放在 `backend-rust/target/release/`。

- 浏览器下载脚本以普通用户身份运行。使用用户级 Node 版本管理器时，可执行 `sudo env ASTRION_BROWSER_NODE="$(command -v node)" bash scripts/setup-linux.sh`。
- 普通用户可先运行 `node scripts/prepare-linux-browser.mjs` 缓存归档。网络受限时，使用 `sudo env ASTRION_CHROME_SOURCE=/absolute/path/chrome-linux64.zip bash scripts/setup-linux.sh --browser`，也可用 `ASTRION_CHROME_URL` 指定相同版本的 HTTPS 镜像。两处都复核 `scripts/chrome-linux.json` 的 SHA-256。下载完成前不会把临时文件当作缓存。
- 安装器先将 ZIP 复制到 root 私有目录，复核摘要并拒绝链接、特殊文件与越界路径。浏览器放在 `/usr/local/libexec/astrion-browser/chrome-linux64/chrome`。独立 AppArmor 配置只对该路径启用创建用户命名空间的能力。禁止给普通用户可写的缓存目录授予这项权限，禁止关闭 Chromium 沙箱。
- 升级 Playwright Core 时一起更新 `package.json`、锁文件、Chrome 版本和官方 ZIP 摘要，并用相同版本组合实测。管理员必须信任安装脚本、源码和编译产物。安装失败时按终端提示检查 root 私有暂存目录。若替换浏览器时移动失败，会恢复原浏览器目录。脚本没有针对所有发行包、配置和服务变更的全局回滚。

## 开启与使用

打开「设置 → 浏览器」检查状态并管理账号。在 Agent 输入栏「＋ → 浏览器」按对话启用。也可配置新对话默认启用。开启后沿用 `browser_use` 的 24 个动作和站点审批。无桌面环境也可运行。没有实时画面或接管入口，网页链接沿用 Web 预览规则。Chat、普通子智能体和独立 CLI headless 不新增此工具。

同一个 Host 数据目录中的对话共享 Chromium 资料，标签和下载记录按工作区、对话隔离。密码库按 Linux UID 管理，同一系统用户启动的多个 Host 数据目录共用密码库。需要隔离信任边界时使用不同系统账号。已绑定的远程工作区使用目标机的能力和资料，执行失败不会切到控制端。

- 可直接在设置中录入账号，或选取 CSV 并预览后确认。CSV 最多 4 MiB、1000 条，表头支持 `url,username,password`。同源同名记录标记为更新，冲突用记录版本拦截。导入逐条确认写入，途中失败会保留已成功的记录，余下项可重试。请通过 HTTPS 或本机回环访问 Host，避免在聊天中传递密码，导入完妥善保管或销毁明文 CSV。
- 本地提交登录表单后，密码提示复用输入栏审批面板，仅展示网站、账号、暂不保存与保存或更新。提示不阻塞主任务，120 秒失效。用户取消或未确认时不写入密码库。没有「此网站永不保存」选项。远程浏览器不向发起端传递保存凭据。
- 网页识别与使用凭据分别处理。发现可用账号后，模型须在获得登录授权后使用 `fill_saved_login`。单账号自动匹配，开启自动识别时可以匹配表单内唯一的用户名栏，多账号须指定账号。只读和计划模式禁止填写。审批及自动审核模式每次单独批准，普通站点许可不能代替填充审批。填写后不会自动提交，扫码和验证码可能需要用户另行处理。

## 进程、权限与数据

Rust 在 Host Web 启动时检查普通用户身份、浏览器程序、资源入口和 Playwright 依赖。缺少浏览器时 Host 仍可启动，安装后重启 Host。Rust 使用私有管道按 ID 关联调用、取消和关闭请求，Node 进程按需启动，查询密码管理列表无需启动 Chromium。进程异常时当前请求报错，后续请求可重建，禁止重放可能已经发生的操作。

`browser-runtime/linux/` 适配标签、下载、CDP 和登录表单，共用 `desktop-electron/src/browser/ai/` 的动作控制器和快照。使用固定 1280 × 800 视口。浏览器资料位于 `<DATA_DIR>/linux-browser/`。存活页面按最近使用顺序保留三组，主任务运行、下载和保存提示受保护。空闲超过 30 分钟的组会关闭，关闭工具或删除对话会释放对应页面。页面表单和历史栈不保证在回收后恢复。

本地 HTML 保持原生 `file:` 来源。主文件经 Rust 权限校验，附属资源通过 Chromium Fetch 拦截并逐一交给现有 workspace 资源服务。只接受有效授权期内匹配的主文档与工作区文件，禁止未批准的文档以及工作区外的子资源。文件资源服务租期为 60 秒，重新操作页面可续期。网站网络请求拦截用于限制本机 Host 和常见云元数据地址，不能替代部署方的出站防火墙。共享浏览器资料可能包含可直接用于登录的站点会话，应按敏感数据保护。

## 密码库与恢复

密码服务 `astrion-browser-<UID>.socket` 由 systemd 按需启动。独立服务使用 `DynamicUser` 和 `LoadCredentialEncrypted`。安装时生成 32 字节随机密钥，密钥文件为 `/etc/astrion-browser/<UID>/vault-key.cred`。数据库和初始化标记分别位于 `/var/lib/astrion-browser-<UID>/vault.sqlite3` 和同目录的 `vault.initialized`。账号、站点、密码及偏好整体使用 ring AES-256-GCM 加密。主密钥不会交给网页、模型和 Chromium。密码服务仅在已选记录和规范来源同时匹配时向可信调用者提供一条凭据。Host 网页管理接口不提供取密操作。

系统账号可访问 `/run/astrion-browser-<UID>/vault.sock`。系统账号下的非沙箱程序和管理员均是信任边界的一部分。无 TPM 时，持有整块系统盘或在线 root 权限的人可能取得主机解密材料。机器自动解锁不提供抵抗此类访问的保证。网站本身能够处理填入其表单的凭据，须仔细核实域名和授权。浏览器隐藏敏感请求头与提交正文，遮盖已知密码的文本回显，无法保证第三方站点经过任意编码处理后的内容全部被识别。

升级前由管理员停止该用户的 Host、密码库 socket 和服务，冷备数据库、初始化标记及加密凭据。妥善保留原主机解密能力，单独复制 `.cred` 到新机器无法保证解锁。跨主机迁移需在原机器仍可用时，用受保护的离线密钥托管方案转封主密钥，在目标机器用 `systemd-creds encrypt --name=vault-key` 重新封装，恢复完整文件及权限后启动服务。不要把主密钥写到聊天、命令参数、日志或普通文件。丢失原主密钥时禁止以新密钥覆盖原库。安装和运行都检查缺失标记、缺失数据库和错误密钥。请先用副本验证备份可恢复性。

## 验证入口

- `cargo test --locked --manifest-path backend-rust/Cargo.toml --lib browser`
- `cargo test --locked --manifest-path backend-rust/Cargo.toml --bin astrion-browser-vault`
- `node --test test/2026-12-26_浏览器共享驱动/shared-driver.test.mjs`
- `python3 -B test/2026-12-26_LinuxInstall/test_install.py`
- `node test/2026-12-26_LinuxBrowserRuntime/actions.mjs /usr/local/libexec/astrion-browser/chrome-linux64/chrome`
- `host_http.py` 只允许在独立的测试系统或一套隔离挂载中运行，需要私有可写的 `/run` 和普通用户身份。它使用测试密钥、测试站点、合成模型、真实 Host 和密码库二进制，不连接正式密码服务。
