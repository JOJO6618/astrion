# Astrion

**自托管的全能型 AI 智能体系统**——把文件、终端、搜索、多模态、子智能体与 MCP 工具统一到一个可审计、可管控的 Agent 循环里。

> 命名：`Astr-`（星）+ `-ion`（粒子）。Agent 像星际间传递信号的粒子，把人类意图传递到工具、文件、终端与子智能体之间。

[下载 Astrion](https://astrion.io/download.html) · [中文文档与 English docs](https://astrion.io/docs.html) · [国内文档入口](https://astrion.cyjai.com/docs.html)

![Astrion 主界面示例](screenshots/main-ui.png)

---

## 平台与使用范围

- **本项目处于开发中，不要用于正式生产环境。**
- 宿主机沙箱已在 **macOS（sandbox-exec）** 与 **Windows（WSL2）** 完成测试。**Linux 首批适配 Ubuntu 24.04**（bwrap + seccomp + AppArmor + systemd/cgroup IP 过滤），由管理员安装 Rust 沙箱助手，Astrion 本体以普通用户运行。Rust 助手的生产安装及其它 Linux 发行版尚需实机验收。详见 [Linux Host 沙箱](docs/agents_details/linux_host_sandbox.md)。
- [桌面端](https://astrion.io/docs.html#11-desktop)提供 macOS（Apple Silicon、Intel）和 Windows 10/11 x64 安装包。Host Web 和 CLI 可以从源码运行。
- [Astrion Remote（Beta）](https://astrion.io/docs.html#19-device-pairing) 支持从手机访问桌面端、[连接另一台电脑的工作区](https://astrion.io/docs.html#21-remote-workspace)和[自托管 Linux x86_64 Relay](https://astrion.io/docs.html#17-relay-deploy)。
- 多用户 Docker 版独立维护，现有部署沿用对应版本。仓库里的 `android-remote/` 是 Remote 客户端源码。旧 Docker Android 客户端沿用原部署与发布渠道。详见 [Docker 拆分记录](docs/docker_fork_split_plan.md)。
- 本项目的大量设计借鉴了 **Codex、Claude Code、OpenCode、OpenClaw** 等智能体产品的优秀实践，特此致谢。

## 核心特性

- **[电脑操作（Beta）](https://astrion.io/docs.html#24-computer-use)** 从本机桌面端 Agent 或 Asta 输入栏的「＋」开启。可查看窗口、操作获准的应用，使用前台键鼠时可按 Esc 接管。macOS 可将窗口移到虚拟显示器，Windows 可共享指定显示器。默认关闭，应用授权独立于命令审批。
- **[内置浏览器（Beta）](https://astrion.io/docs.html#13-browser)** 支持在对话自己的标签中阅读网页、操作表单和验证本地页面。站点许可与电脑操作的应用授权分开管理。
- **[视频与语音](https://astrion.io/docs.html#04-input-context)** 使用具备「GPT 视频（Responses）」能力的模型时，Agent 可按时间段读取本地视频画面与原声。macOS 桌面端可在 Agent、Chat、Asta 和快捷对话中用 Apple 语音识别输入文字。
- **Agent** 可以在流式回复中调用文件、持久终端、网络检索、待办和记忆等工具。
- **Host 优先**。Host Web、CLI 与桌面端共用本机后端，终端默认走操作系统沙箱。权限模式决定审批方式，执行环境决定命令的隔离范围。见[执行与安全](https://astrion.io/docs.html#05-execution-security)。
- **[Swarm 与子智能体](https://astrion.io/docs.html#07-agent-capabilities)** 支持并行处理任务、保留独立上下文并按名字续接。可为不同任务分配独立的 Git 工作树。
- **[Asta（Beta）](https://astrion.io/docs.html#22-asta)** 是常驻个人助手，可以向工作区派工、安排[定时跟进](https://astrion.io/docs.html#16-scheduled-tasks)。**[Dream（Beta）](https://astrion.io/docs.html#23-dream)** 可按所选来源回顾对话并把结果交给 Asta。
- **技能系统（Skills）**从仓库的 `agentskills/` 提供内置技能，模型按需检索和读取。个人技能可通过设置与技能工具管理。
- **MCP 扩展**支持接入 stdio 或 Streamable HTTP 服务，并按主智能体、子智能体与工作区配置生效范围。
- **提供商与模型**支持 Chat Completions 和 OpenAI Responses，可连接 API、ChatGPT 订阅和本地推理服务。可按模型设置推理强度与多模态能力。
- **工程化细节**：对话持久化与跨工作区搜索、文件版本快照回滚、Token 统计、日志轮转、运行态数据外置（源码树零污染）

## 运行模式

主仓只交付 `host` 模式：本地个人智能体，终端命令在宿主机 OS 沙箱内执行。

| | Host 模式 |
|---|---|
| **定位** | 本地个人智能体 |
| **终端执行** | 宿主机 OS 级沙箱（macOS `sandbox-exec` / Windows WSL2 / Linux 受限助手；Linux 首批 Ubuntu 24.04 隔离实测） |
| **可登录账号** | 默认本机免登录；开启 Host 网页密码后只使用密码登录 |
| **数据目录** | `<数据根>/host/` |
| **默认监听** | Host Web 默认监听 `127.0.0.1`。`WEB_SERVER_HOST`、`server.host` 或 `--bind` 可显式指定监听地址 |
| **用户注册** | 单人使用，无需注册 |
| **前置要求** | Windows 安装 WSL2 沙箱；Linux 管理员安装受限助手（见安装说明） |

启动模式由 `TERMINAL_SANDBOX_MODE` 决定（在 settings.json 的 `terminal.sandbox_mode` 或环境变量中设置），**在进程启动时锁定，运行中不可切换**。

> 旧配置中的 `web` / `docker` 模式与 `LINUX_SAFETY` 不属于本仓 Host 交付。旧 Docker/Web 部署继续使用对应旧版本，详见 [拆分方案](docs/docker_fork_split_plan.md)；本机使用请完成显式 Host 配置迁移。

## 快速开始

桌面端可直接使用[官网安装包](https://astrion.io/download.html)。打开应用后，在「设置 → 提供商」连接模型。

从源码运行 Host Web 需要 Rust、Cargo，以及 Node.js 22.13 或更新的受支持版本，推荐 Node.js 24 LTS。

```bash
# 1. 克隆
git clone https://github.com/JOJO6618/astrion.git
cd astrion

# 2. 初始化：安装前端依赖、运行交互式配置向导
#    向导会依次询问：监听地址/端口 → 数据目录 → 模型 API（并自动生成会话密钥）
./setup.sh

# 3. 构建前端和 Rust 后端
npm install && npm run build
cargo build --locked --release --manifest-path backend-rust/Cargo.toml

# 4. Ubuntu 24.04 x86_64 首次部署或升级时安装系统组件，其他平台跳过
sudo bash scripts/setup-linux.sh

# 5. 以原普通用户启动 Host Web
./start.sh
# 指定端口：./start.sh --port 8091
```

访问 `http://localhost:8091`。Host 模式默认本机免登录。启用 Host 网页密码后使用密码登录，详见下文。桌面端免密码。

Host Web 和桌面版使用同一套 Rust 后端，每个数据目录只运行一个实例。

> Linux 统一脚本默认安装沙箱、无头 Chrome 和自动解锁的密码库。只补装浏览器加 `--browser`，只装沙箱加 `--skip-browser`。启动后在 Agent 输入栏「＋ → 浏览器」开启，账号在「设置 → 浏览器」管理。详见 [Linux 浏览器部署与安全边界](docs/linux_browser.md)。Windows 首次使用按设置页向导安装 WSL2 沙箱。
>
> 说明：`setup.sh` 向导当前将配置写入仓库根目录 `.env`（开发备用方式）。
> 生产部署建议按「配置」一节迁移为 `<数据根目录>/settings.json` 或系统环境变量。

### CLI（beta）

终端 TUI 客户端（opentui + React 19，需 bun ≥ 1.3）：

```bash
bun cli/src/main.tsx   # 或 npm --prefix cli run dev；当前目录即工作区
```

CLI 通过本机 Gateway Bearer 连接服务，探测到无服务时默认启动 Rust headless 后端。源码安装先执行 `cargo build --locked --release --manifest-path backend-rust/Cargo.toml` 和 `node desktop-electron/scripts/prepare_rust_backend.mjs`。命令入口为 `cli/bin/astrion`，加入 PATH 后可直接使用 `astrion` 命令。显式配对已有实例时设置 `ASTRION_API_BASE` 与 `ASTRION_HOST_TOKEN_FILE`。

### Host 网页密码（可选）

默认沿用本机免登录。需要密码保护时，在源码目录运行：

```bash
./backend-rust/target/release/astrion-headless host-password --password 'YOUR_PASSWORD'
```

将 `YOUR_PASSWORD` 替换为 8 至 1024 个字符的密码。每次执行都会设置密码并开启保护，旧网页登录会话随即失效，无需重启服务。脚本默认使用服务同一套 `DATA_DIR` 配置；也可通过 `--data-dir /absolute/path/to/data` 显式指定目标实例的数据目录。

启用后，Host 登录页只显示密码登录。设置 → 通用可验证当前密码后关闭保护；再次开启或重设密码仍运行上述脚本。配置保存为 `<DATA_DIR>/host_auth.json`（scrypt 哈希、0600、原子写），不保存明文。桌面端免密码，本机 CLI/headless Bearer 通道独立保留。

## 数据存储

Host 运行态数据默认位于 **`~/.astrion/astrion/`**。桌面端默认使用 `~/.astrion/astrion-desktop/`（Windows 下位于 `%USERPROFILE%`），目录结构相同。

```
~/.astrion/astrion/           ← 数据根目录（ASTRION_DATA_ROOT 可整体搬迁）
├── settings.json             ← 本机配置（手动维护）
├── config/                   ← 部署级配置（custom_models.json 等）
└── host/                     ← Host 运行态
    ├── data/                 ← 对话、记忆、子智能体任务等
    └── logs/
```

路径解析优先级（高→低）：

1. **具体目录变量**：`DATA_DIR` / `LOGS_DIR`（单独覆盖某个目录）
2. **`ASTRION_DATA_ROOT`**：整体搬迁数据根目录
3. Host Web 默认实际数据目录是 `~/.astrion/astrion/host/data/`，日志目录是 `~/.astrion/astrion/host/logs/`。

以上均写在仓库根目录 `.env` 或系统环境变量中。

## 配置

**推荐方式**：`<数据根目录>/settings.json`（统一配置）或系统环境变量。
**开发备用**：仓库根目录 `.env`（`setup.sh` 向导生成，`cp .env.example .env` 手动编辑亦可）。

一般按系统环境变量、`settings.json`、`.env` 的优先顺序读取。数据根是例外，读取仓库 `.env` 时其中的 `ASTRION_DATA_ROOT` 会优先确定数据根及 `settings.json` 的位置。macOS 的额外可写路径通过界面的「路径授权」管理，部署配置见 [权限与沙箱](docs/agents_details/permission_and_sandbox.md)。

### settings.json

位置：`<数据根目录>/settings.json`（如 `~/.astrion/astrion/settings.json`），**手动创建维护**。
其中 `env_vars` 的原样注入环境变量（放各类 API Key）；点分字段按下表映射为旧版环境变量。

```json
{
  "terminal": {
    "sandbox_mode": "host",
    "execution_mode_default": "sandbox",
    "project_max_storage_mb": 2048
  },
  "server": { "port": 8091, "host": "127.0.0.1" },
  "admin": {
    "secondary_password_hash": ""
  },
  "secrets": {
    "web_secret_key": "<随机 hex>"
  },
  "models": { "default_response_max_tokens": 32768 },
  "search": { "tavily_api_key": "", "tavily_api_key_2": "" },
  "env_vars": {
    "API_BASE_KIMI": "https://api.moonshot.cn/v1",
    "API_KEY_KIMI": "sk-..."
  }
}
```

| 字段 | 映射环境变量 | 说明 |
|---|---|---|
| `terminal.sandbox_mode` | `TERMINAL_SANDBOX_MODE` | **启动模式**：`host`（主仓仅交付 Host；旧 `web` / `docker` 部署继续使用对应旧版本，见拆分方案） |
| `terminal.execution_mode_default` | `HOST_EXECUTION_MODE_DEFAULT` | 宿主机执行环境默认：`sandbox` / `direct` |
| `terminal.project_max_storage_mb` | `PROJECT_MAX_STORAGE_MB` | 单项目存储上限 |
| `server.port` / `server.host` | `WEB_SERVER_PORT` / `WEB_SERVER_HOST` | Web 监听 |
| `admin.secondary_password_hash` | `ADMIN_SECONDARY_PASSWORD_HASH` | 敏感操作二级密码（未配置时相关管理接口校验失败） |
| `secrets.web_secret_key` | `WEB_SECRET_KEY` | Session 签名密钥（随机 hex；未配置时使用临时密钥，重启后所有登录会话失效） |
| `models.default_response_max_tokens` | `AGENT_DEFAULT_RESPONSE_MAX_TOKENS` | 单轮响应 token 全局上限 |
| `search.tavily_api_key(_2)` | `AGENT_TAVILY_API_KEY(_2)` | Tavily 搜索 Key（可选） |
| `env_vars.*` | 原样注入 | 任意环境变量（API Key、沙箱参数等） |

> ⚠️ **以下字段已弃用/无效**，存在于旧配置中可删除：
> - `terminal.direct_ttl_seconds`（direct 模式自动回退 TTL，已从代码移除）
> - `models.default_model_key`（无效；默认模型用环境变量 `AGENT_DEFAULT_MODEL` 或设置页「模型偏好」的用户级默认值，否则取模型库第一个可见模型）
> - `flags.api_dump_enabled`（无效；API 请求落盘请用环境变量 `AGENT_API_DUMP_ENABLED=1`）
> - `env_vars` 中的 `AGENT_API_*` / `AGENT_THINKING_*` / `AGENT_TITLE_*` 三件套（已从代码移除，模型统一走 custom_models.json）

### 模型注册（提供商 / 手写 / Codex）

系统不内置任何供应商模型。**推荐通过设置页连接提供商**；旧版的手写 `custom_models.json` 方式完整保留兼容。模型库由三条路径合并而成：

1. **在设置中连接提供商**。打开「设置 → 提供商」，选择 API 服务、编程订阅或本地推理服务。连接后优先在线发现模型。有静态清单的服务可以在在线列表不可用时使用清单。也可添加自定义兼容服务。服务凭证存储在 `<DATA_DIR>/providers.json`。
2. **手写 custom_models.json（旧版兼容）**：旧版的手动注册方式，完整保留且已 UI 化——手写条目自动出现在设置页「模型」分区的「自定义」分组，可在界面直接增删改（字段见下表）。
3. **Codex 订阅 OAuth**。在「设置 → 提供商」选择带有「ChatGPT 订阅 · OAuth」标记的 OpenAI 条目。授权后会列出该订阅可用的模型。

**协议支持**：Chat Completions 与 OpenAI **Responses** 双协议（Responses 按加密 reasoning 处理，多轮回传保持推理连续性）。Anthropic Messages / Google 原生协议的模型会正常注册显示，但当前版本调用时会明确报错（不做协议适配）。

**模型可见性与偏好**：设置页「模型」分区的可见性开关为**每用户独立**；「模型偏好」分区设置每用户的默认模型 / 默认思考模式 / 默认推理强度。

#### custom_models.json 字段参考

读取回退链：
`<数据根目录>/config/custom_models.json` → 源码树 `config/custom_models.json` → `config/custom_models.json.example`。

完整示例见 [config/custom_models.json.example](config/custom_models.json.example)。字段说明：

| 字段 | 必填 | 说明 |
|---|---|---|
| `model_name` | ✅ | 模型唯一键（系统内引用名） |
| `url` | ✅ | API 地址（OpenAI 兼容）。支持环境变量引用：`${VAR}`、`env:VAR`、`$VAR`、直接写全大写 `VAR` 名 |
| `apikey` | ✅ | API Key，引用语法同上——**密钥不写进 JSON，由 settings.json 的 `env_vars` 或环境变量提供** |
| `thinkmode_status.model_id` | ✅ | 上游真实模型 ID（或改用顶级 `model_id` 字段） |
| `thinkmode_status.type` | | `param_toggle`=同一模型通过参数切换思考（配 `fast_extra_parameter` / `thinking_extra_parameter`）；`switch_model`=快慢两个模型（配 `fast_model_id` / `thinking_model_id`） |
| `visible` | | 前端是否可见（默认 `true`） |
| `description` / `display_name` / `model_description` | | 展示描述；`model_description` 会注入系统提示词告知模型自身身份 |
| `multimodal` | | `none` / `image` / `video` / `image,video`，按服务实际支持填写 |
| `supports_gpt_video` | | `true` 对应「GPT 视频（Responses）」，启用 Responses、图片与音频能力，供 Agent 按需读取本地视频。仅在模型和接口都支持时启用 |
| `reasoning_capability` | | `fast` / `thinking` / `fast,thinking` |
| `reasoning_effort` | | `true` 时思考模式下前端可选推理强度档位 |
| `context_window` / `max_output_tokens` | | 上下文窗口 / 单轮输出上限 |
| `extra_parameter` | | 注入每次请求的额外参数（与 fast/thinking 参数合并） |

### 子智能体 / 审核智能体模型

子智能体、审核智能体、标题生成等辅助调用的模型**统一来自主模型注册表**（提供商同步 + 手写 custom + Codex 合并），不再有独立的子智能体模型库——旧版 `sub_agent_models.json` 已于 2026-09 彻底废弃（无向后兼容，`SUB_AGENT_MODELS_CONFIG_FILE` 同步失效）。

- **配置点各自独立**：设置页「子智能体」默认模型、「审核智能体」各自的模型、「通用」标题生成模型、多智能体角色定义的 `model` 字段；
- **子智能体模型**优先使用选定档位，随后尝试低档和模型库默认模型。`same` 从主智能体模型开始。运行中模型不可用时也可能回退。
- **审核和标题生成**各自使用独立配置和相应的默认选模规则。

### Host 登录与管理员二级验证

Host 模式默认本机免登录。需要网页密码时按上文「Host 网页密码」运行：

```bash
./backend-rust/target/release/astrion-headless host-password --password 'YOUR_PASSWORD'
```

`setup` 向导不再创建旧管理员账号。

二级密码需要先生成哈希，再写入 `settings.json` 的 `admin.secondary_password_hash` 或环境变量 `ADMIN_SECONDARY_PASSWORD_HASH`。在装有 Node.js 的终端运行命令，输入密码并回车，然后按 Ctrl+D（Windows 按 Ctrl+Z 后回车）。

```bash
node -e "const c=require('node:crypto'); const p=require('node:fs').readFileSync(0,'utf8').trim(); if (!p) process.exit(1); const s=c.randomBytes(16).toString('hex'); console.log(['pbkdf2:sha256:1000000',s,c.pbkdf2Sync(p,s,1000000,32,'sha256').toString('hex')].join(String.fromCharCode(36)))"
```

## 项目结构

```
├── backend-rust/            # Rust Host Web、Gateway、Agent 与宿主机工具
├── config/                  # 产品配置资源与默认值
├── prompts/                 # 系统提示词
├── static/src/              # Vue 3 + TypeScript Web 前端
├── cli/                     # opentui + React 19 终端 CLI（bun，命令名 astrion）
├── desktop-electron/        # macOS / Windows Electron 桌面端
├── scripts/                 # 安装、构建与维护脚本
└── docs/                    # 设计文档
```

## 文档与测试

- 用户指南在[官网文档](https://astrion.io/docs.html)。开发文档和历史记录见[仓库索引](docs/README.md)。
- 宿主机沙箱与权限模型：[docs/agents_details/permission_and_sandbox.md](docs/agents_details/permission_and_sandbox.md)
- Linux Host 沙箱安装与限制：[docs/agents_details/linux_host_sandbox.md](docs/agents_details/linux_host_sandbox.md)
- 运行态数据路径：[docs/agents_details/runtime_data_paths.md](docs/agents_details/runtime_data_paths.md)
- 提供商与设置页 API 契约：[docs/providers_api.md](docs/providers_api.md)

```bash
cargo test --locked --manifest-path backend-rust/Cargo.toml --lib  # Rust 后端回归
cd cli && ./node_modules/.bin/tsc --noEmit                   # CLI 类型检查
```

## 致谢

- 设计借鉴：Codex、Claude Code、OpenCode、OpenClaw
- 图标基于 Lucide 等开源图标库修改

## 许可证

Astrion 采用 [MIT + NO CLAUDE License（MITNC-1.0）](LICENSE)。除 Anthropic 及许可证第 2 条定义的其他排除方外，使用者可按许可条款使用、修改、分发和商用 Astrion。再分发和衍生作品须保留该排除条款。

这是源码可用（Source Available）许可证，不符合 OSI 的开源定义。第三方代码和资源仍适用各自的许可证。

---

> 本项目仅供学习与研究使用，请遵守所接入模型/API 服务商的使用条款。
