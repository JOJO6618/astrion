# Linux 浏览器接入验收记录

2026-12-26，`feat/linux-headless-browser` 工作树，基线 `1ee88f43`。验收使用工作树的浏览器入口、Rust Host 和密码库二进制。部署说明见 [Linux 浏览器](../../docs/linux_browser.md)。

## 实测环境

在 Windows 上用 Rust 1.98.1 交叉编译 `x86_64-unknown-linux-gnu` 调试版。在阿里云 Ubuntu 24.04 x86_64、systemd 255 上以动态普通用户运行私有网络、只读程序文件和独立的临时数据目录。测试不访问外部网站。服务器现有 Node 20.19.5 能运行此测试入口，正式源码部署仍按 README 使用受支持的 Node 版本。

Chrome for Testing 149.0.7827.55 的 ZIP 经正式安装脚本使用的 `unpack.py` 校验 SHA-256 并解压。测试进程在自己的挂载命名空间使用 Ubuntu 已有的 Chrome AppArmor 规则，开启 Chromium 沙箱。Playwright Core 为 1.61.1。没有改系统全局安全策略。早期兼容性测试也使用了服务器缓存的 Chrome 155，以下结论以锁定的 149 为准。

## 最终回归

| 检查 | 结果 |
| --- | --- |
| `actions.mjs` | 13/13 组通过，覆盖除密码填充外的 23 个动作。包含页面历史、标签隔离、并发、取消、下载归属、截图、弹窗、主机端口和站点检查 |
| `host_http.py` | 真实 Rust HTTP 会话创建对话，合成模型请求 `browser_use`，实际 Chrome 提交到本地测试站点。登录成功，模型请求没有出现随机假密码 |
| `host_http.py` 权限 | 只读填充返回 `readonly_denied`，跨来源表单返回 `unsafe_login`，公开管理接口不能通过 `fill` 取密 |
| `host_http.py` 密码库 | 使用临时 32 字节密钥、真实 Unix 监听套接字及 fd 3 激活约定。关闭并重启密码进程后可解锁，数据库中无密码明文，保存提示只出现在所属对话，确认后可在共享记录查看账号 |
| `host_http.py` 文件 | 授权 HTML 成功执行同目录脚本，上一级目录的测试脚本没有被加载 |
| `cargo test --lib browser` | Windows 24 项通过 |
| `cargo test --bin astrion-browser-vault` | Windows 4 项通过。仅 Linux 编译的独占锁单测不计入该数字 |
| `shared-driver.test.mjs` | 6 项通过，含提交正文、回显、弹窗及填写回调 |
| `test_install.py` | Ubuntu 4 项通过，含跨目录预检、正确归档、错误摘要、路径穿越和符号链接拒绝 |
| 系统安装预检 | 默认 `--dry-run`、Bash 语法、`apt-get -s install` 和 `systemd-analyze verify` 通过。系统中其他服务的既有警告未作修改 |
| 前端 | `npm run build` 通过，仍有构建分块体积提示。变更文件 ESLint 严格检查及全项目多语言审计通过。全仓 `npm run lint` 在开发中一次运行出现 1,888 条格式警告和 0 个错误，未清理无关文件 |

## 复测限制

- `host_http.py` 的测试脚本通过隔离的 fd 3 和临时凭据目录模拟 systemd 激活，不是正式系统安装测试。只允许在独立测试机或隔离的命名空间中运行，需使用独立的可写 `/run`，禁止连接现有密码库。它要求与安装器相同的 Chrome 路径、项目资源与依赖，并从命令行接收 `astrion-headless` 和 `astrion-browser-vault` 两个绝对路径。
- 正式 `sudo` 安装、开机启动和整机重启未执行。未测试真实账号、公网站点、真实模型、异机 Relay、桌面端实机视觉效果或长期压力。
- 临时上传的测试构建、源码副本、Chrome 和假凭据已清理。服务器未安装正式服务或创建永久主机密钥。
