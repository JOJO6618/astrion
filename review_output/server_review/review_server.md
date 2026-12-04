# Server 层 / 脚本 / 杂项 — Windows 兼容性审查报告

> **审查时间**: 2026-07-30  
> **审查范围**: server/status/file_open.py, server/chat/permission.py, utils/context_manager/runtime_mixin.py, modules/mcp_client_manager/stdio_client.py, modules/ocr_client.py, modules/search_engine.py, scripts/setup.py, scripts/migrate_runtime_data.py, _bootstrap.sh, setup.sh, start.sh, docker/, package.json, server/auth.py, server/context.py, server/state.py, utils/perf_log.py, utils/api_client/base_mixin.py, modules/host_sandbox_policy.py  
> **方法**: 只读静态审查，未修改任何文件

---

## 目录

1. [**高严重度问题**](#高严重度问题)
2. [**中严重度问题**](#中严重度问题)
3. [**低严重度问题 / 建议**](#低严重度问题--建议)
4. [**已确认无问题的关键点**](#已确认无问题的关键点)

---

## 高严重度问题

### H1. 部署/初始化 shell 脚本无法在 Windows 上原生执行

| 项目 | 内容 |
|------|------|
| **涉及文件** | `_bootstrap.sh`, `start.sh`, `setup.sh`（全部） |
| **问题描述** | 三份脚本均为 `#!/usr/bin/env bash` 的 bash 脚本，使用 `set -euo pipefail`、`source`、`command -v`、`cd`、`exec` 等 bash 专有语法。硬编码的 venv Python 路径为 `$VENV_DIR/bin/python`（POSIX 风格），Windows 上 venv 路径为 `.venv\Scripts\python.exe`。 |
| **Windows 触发条件** | 用户直接在 Windows 命令提示符或 PowerShell 下运行 `.\start.sh` 或 `.\setup.sh`。 |
| **严重程度** | **高** |
| **修复建议** | (a) 提供等价的 `start.bat`/`setup.bat`/`powershell` 入口脚本，检测 venv 路径并调用 `python -m server.app`；(b) 或者在 README/文档中明确要求使用 WSL 或 Git Bash，并标注路径差异。 |

### H2. permission.py 路径授权校验未覆盖 Windows 敏感路径

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/chat/permission.py:83-99` 函数 `_path_conflicts_with_deny_list` |
| **问题描述** | 函数仅调用 `get_macos_deny_read_paths()` 和 `get_macos_deny_read_regexes()` 做路径冲突检查。虽然 `host_sandbox_policy.py` 定义了 `DEFAULT_WINDOWS_DENY_READ_PATHS`（含 `~/.ssh`, `~/.aws` 等）和 `get_windows_deny_read_paths()`，但 `_path_conflicts_with_deny_list` **完全没有调用后者**。此外，Windows 特有的高危路径（如 `C:\Windows`, `C:\ProgramData`, `C:\Program Files`）均未纳入任何 deny 列表。 |
| **Windows 触发条件** | 在 Windows 宿主机模式下，管理员通过 `/api/path-authorization` 设置可读写路径时触发。 |
| **严重程度** | **高** — Windows 用户可能无意中授权危险路径（如 `C:\Windows\System32`），且不经过冲突检查。 |
| **修复建议** | 在 `_path_conflicts_with_deny_list` 中增加 `sys.platform == "win32"` 或 `os.name == "nt"` 分支，调用 `get_windows_deny_read_paths()`；同时在 `DEFAULT_WINDOWS_DENY_READ_PATHS` 中补充 Windows 系统敏感路径。 |

### H3. permission.py 的 "/" 根目录检查未覆盖 Windows 驱动器根

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/chat/permission.py:150` |
| **问题描述** | `if "/" in writable or "/" in readable_extra:` 只检查 POSIX 根目录 `"/"` 是否在列表中。Windows 上用户可输入 `C:\`、`D:\` 等驱动器根目录并绕过检查，从而把整个驱动器设为可写路径。 |
| **Windows 触发条件** | 在 Windows 宿主机模式下，路径列表中出现 `C:\` 等驱动器根目录。 |
| **严重程度** | **高** |
| **修复建议** | 增加 `sys.platform == "win32"` 分支，检查列表中是否包含 Windows 驱动器根（正则 `^[A-Za-z]:\\$`）。 |

---

## 中严重度问题

### M1. permission.py API 返回 macOS 专属字段名，Windows 下产生歧义

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/chat/permission.py:148-156`（GET/POST `/api/path-authorization`） |
| **问题描述** | API 端点返回和接收的字段均以 `macos_` 前缀命名（`macos_writable_paths`, `macos_readable_extra_paths`, `macos_deny_read_paths`, `macos_deny_read_regexes`）。在 Windows 上，前端和后端开发人员可能误以为这些配置不适用于 Windows，或者混淆应使用哪个字段。保存时始终写入 `macos_*` 键（`save_policy({"macos_writable_paths": writable, ...})`），覆盖策略不区分平台。 |
| **Windows 触发条件** | 任何 Windows 宿主机会话都会触发。 |
| **严重程度** | **中** — 功能上仍可工作（路径值本身跨平台有效），但语义混乱，且未来支持 Windows 特有路径时扩展困难。 |
| **修复建议** | 引入通用键名（如 `writable_paths`），在 `save_policy`/`load_policy` 内部按当前 OS 映射到平台特定键；保留 `macos_*` 作为向后兼容别名。 |

### M2. file_open.py 的应用图标接口在 Windows 上返回 404

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/status/file_open.py:279-305` `get_project_open_app_icon` |
| **问题描述** | 该路由在 `sys.platform != "darwin"` 时立即返回 404 `"应用图标不可用"`。Windows 下 `/api/project/app-icon` 无法获取应用图标，前端若未处理 404 可能显示异常（如破碎图标）。 |
| **Windows 触发条件** | 用户在 Windows 宿主机模式下打开「打开方式」面板，前端请求应用图标时触发。 |
| **严重程度** | **中** — 不影响核心功能，但用户体验受损。 |
| **修复建议** | (a) 增加 Windows 分支，从 `.exe` 文件中提取图标（可用 `win32api.ExtractIconEx` 或 `PyQt5`/`PIL`）；(b) 或在前端静默跳过 Windows 平台的图标请求。 |

### M3. stdio_client.py 的 CONTAINER_PREFIXES 列表不含 Windows 路径风格

| 项目 | 内容 |
|------|------|
| **涉及文件** | `modules/mcp_client_manager/stdio_client.py:30-43` `CONTAINER_PREFIXES` |
| **问题描述** | `CONTAINER_PREFIXES` 定义了 POSIX 路径前缀（`/workspace`, `/usr/`, `/bin/` 等），但未包含任何 Windows 路径特征（如 `C:\`）。该常量虽未被 `_StdioMCPClient` 的当前方法直接引用（经 grep 确认仅在类级定义），但如果未来有代码用其判断路径类型，Windows 绝对路径会被误判为非容器路径。 |
| **Windows 触发条件** | 当前无触发路径（常量未被使用），但属于遗留风险。 |
| **严重程度** | **中**（潜在风险） |
| **修复建议** | 为 `CONTAINER_PREFIXES` 增加 `_is_windows_abs_path` 方法的参考文档，或在下次使用该常量的代码中注意添加 Windows 分支。 |

### M4. runtime_mixin.py `_read_os_release_pretty` 硬编码 Linux 路径

| 项目 | 内容 |
|------|------|
| **涉及文件** | `utils/context_manager/runtime_mixin.py:96-107` `_read_os_release_pretty` |
| **问题描述** | 路径 `/etc/os-release` 是 Linux 专属。虽然该方法只在 `system == "Linux"` 分支中被调用（`_get_os_description` 行 120-124），因此 Windows 上不会触发错误。但代码结构上没有显式保护，如果未来有人直接在 Windows 逻辑中调用此方法，会因为路径不存在而静默返回空字符串。 |
| **Windows 触发条件** | 当前不会（调用链路已保护），但可维护性风险。 |
| **严重程度** | **中**（代码可维护性） |
| **修复建议** | 在 `_read_os_release_pretty` 方法顶部增加 `if sys.platform != "linux"` 的快速返回守卫；或将其彻底私有化并在 docstring 中标明仅用于 Linux。 |

---

## 低严重度问题 / 建议

### L1. host_sandbox_policy.py 的 `get_windows_deny_read_paths()` 已定义但未在任何业务逻辑中被调用

| 项目 | 内容 |
|------|------|
| **涉及文件** | `modules/host_sandbox_policy.py:116-125` `get_windows_deny_read_paths()` |
| **问题描述** | 此函数已完整实现，返回 `DEFAULT_WINDOWS_DENY_READ_PATHS` 和用户自定义的 `windows_deny_read_paths`。但 grep 确认没有任何 Python 文件 `import` 或调用它（包括 `permission.py` 中的 `_path_conflicts_with_deny_list`）。属于死代码。 |
| **Windows 触发条件** | 永远不会被触发。 |
| **严重程度** | **低** — 功能未丢失（因为从未实现过 Windows 侧校验），但资源浪费且给维护者误导。 |
| **修复建议** | (a) 连接到 `permission.py` 的 `_path_conflicts_with_deny_list`；(b) 或在宿主沙箱路径掩蔽逻辑中使用。 |

### L2. permission.py GET 端点返回的 deny paths 不区分平台

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/chat/permission.py:128-136` `get_path_authorization` |
| **问题描述** | GET `/api/path-authorization` 固定返回 `macos_deny_read_paths` / `macos_deny_read_regexes`；在 Windows 上不会返回 `windows_deny_read_paths`。前端因此无法知道 Windows 特有 deny 路径的存在。 |
| **Windows 触发条件** | Windows 宿主机模式下前端加载路径授权页面。 |
| **严重程度** | **低** |
| **修复建议** | GET 端点增加 `windows_deny_read_paths` 字段（仅在 Windows 平台返回），或统一为 `deny_read_paths` 平台自适应。 |

### L3. file_open.py `_open_file_with_app` Windows 分支未处理带空格路径

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/status/file_open.py:232-249` `_open_file_with_app` |
| **问题描述** | Windows 分支使用 `subprocess.Popen([str(exe_path), str(file_path)])`（以列表传递参数），这种方式本身可正确处理带空格的路径。但 `app_id` 可能来自用户输入/注册表，若包含引号或特殊字符可能导致路径解析异常。 |
| **Windows 触发条件** | 用户选择安装在含特殊字符路径下的应用打开文件。 |
| **严重程度** | **低** |
| **修复建议** | 对 `app_id` 和 `file_path` 做 `shlex.quote()` 或 `os.path.normpath()` 预处理。 |

### L4. runtime_mixin.py PowerShell 命令可能受 Windows 执行策略限制

| 项目 | 内容 |
|------|------|
| **涉及文件** | `utils/context_manager/runtime_mixin.py:138-141` `_get_device_model`（Windows 分支） |
| **问题描述** | Windows 分支先尝试 `powershell -NoProfile -Command "(Get-CimInstance -ClassName Win32_ComputerSystem).Model"`，回退到 `wmic computersystem get model`。PowerShell 执行策略（ExecutionPolicy）若被设为 `Restricted`，`-Command` 参数可能被阻止（尽管 `-NoProfile` 已绕过部分限制）。WMIC 在 Windows 11 24H2 起已被弃用且默认不安装。 |
| **Windows 触发条件** | Windows 宿主机模式下首次收集运行环境信息。 |
| **严重程度** | **低** — 失败仅导致 `model` 字段为 `unknown`，不影响核心功能。 |
| **修复建议** | 增加 `-ExecutionPolicy Bypass` 参数；或改用 `Get-WmiObject Win32_ComputerSystem | Select-Object -ExpandProperty Model`（WMIC 替代方案）。 |

### L5. ocr_client.py 和 search_engine.py 无平台特定代码

| 项目 | 内容 |
|------|------|
| **涉及文件** | `modules/ocr_client.py`, `modules/search_engine.py` |
| **问题描述** | 经确认，两文件均无任何平台特定代码（无 `sys.platform`、`os.name`、`platform.system` 等）。依赖的 `httpx`, `OpenAI` SDK 均为跨平台。 |
| **严重程度** | ✅ 无问题 |
| **建议** | 无需处理。 |

### L6. utils/perf_log.py 和 utils/api_client/base_mixin.py 无平台特定代码

| 项目 | 内容 |
|------|------|
| **涉及文件** | `utils/perf_log.py`, `utils/api_client/base_mixin.py` |
| **问题描述** | 无 `sys.platform` 等判断；所有路径操作使用 `Path`；文件写入使用 `open()`。均为跨平台。 |
| **严重程度** | ✅ 无问题 |
| **建议** | 无需处理。 |

### L7. server/auth.py、context.py、state.py 无平台特定代码

| 项目 | 内容 |
|------|------|
| **涉及文件** | `server/auth.py`, `server/context.py`, `server/state.py` |
| **问题描述** | 三文件均未使用 `sys.platform`、`os.name` 或 `platform.system`。所有路径操作使用 `Path` 或 `os.path`（跨平台兼容）。`LOGS_DIR` 等目录由 config 模块初始化，在 Windows 上应已正确处理路径。 |
| **严重程度** | ✅ 无问题 |
| **建议** | 无需处理。 |

### L8. docker/ 目录无 Windows 兼容性问题

| 项目 | 内容 |
|------|------|
| **涉及文件** | `docker/terminal.Dockerfile`, `docker/toolbox-requirements.txt` |
| **问题描述** | Dockerfile 为标准 Docker 语法，Docker Desktop 在 Windows 上可正常构建。不包含 Windows 专有指令。 |
| **严重程度** | ✅ 无问题 |
| **建议** | 无需处理。 |

### L9. package.json scripts 段跨平台

| 项目 | 内容 |
|------|------|
| **涉及文件** | `package.json` |
| **问题描述** | `scripts` 段中的命令（`vite build`, `tsc --noEmit`, `eslint`, `stylelint`, `prettier`, `npm --prefix`）均为跨平台 npm 命令，Windows 上可正常执行。 |
| **严重程度** | ✅ 无问题 |
| **建议** | 无需处理。 |

### L10. scripts/setup.py 和 scripts/migrate_runtime_data.py 跨平台

| 项目 | 内容 |
|------|------|
| **涉及文件** | `scripts/setup.py`, `scripts/migrate_runtime_data.py` |
| **问题描述** | 两脚本均使用 Python 标准库：`input()`/`getpass()`（跨平台控制台交互）、`Path`（跨平台路径）、`tarfile`、`shutil`。`setup.py` 中的 `ENV_PATH.chmod(0o600)` 在 Windows 上静默失败（`except (OSError, NotImplementedError): pass`），这是预期的安全降级行为。 |
| **严重程度** | ✅ 无问题 |
| **建议** | 可考虑在 Windows 上输出提示告知权限设置未生效（仅提示）。 |

---

## 已确认无问题的关键点

### file_open.py — Windows 文件打开/应用选择完整可用

| 检查项 | 结论 |
|--------|------|
| `_open_path_in_file_manager` 的 `os.name == "nt"` 分支 | ✅ 使用 `os.startfile()` 正确实现，返回 True |
| `_windows_open_app_candidates` 实现完整性 | ✅ 不是空壳。完整使用 `ctypes` + `winreg` API 查询 Windows 文件关联、ProgID、UserChoice、OpenWithList，返回最多 40 个候选应用 |
| `_open_file_with_app` 的 Windows 分支 | ✅ 使用 `subprocess.Popen([exe, file_path])`，校验 `.exe` 后缀 |
| `list_project_file_open_apps` 路由的 Windows 分支 | ✅ `elif os.name == "nt": apps = _windows_open_app_candidates(target)` |

### runtime_mixin.py — Windows 系统信息注入完整

| 检查项 | 结论 |
|--------|------|
| `_get_os_description` | ✅ 有显式 `system == "Windows"` 分支，使用 `platform.win32_ver()` |
| `_get_device_model` | ✅ 有显式 `system == "Windows"` 分支，先用 PowerShell Get-CimInstance，回退 wmic |
| `_get_python_info` | ✅ 使用 `shutil.which("python")` 等跨平台 API |
| `_get_node_info` | ✅ 同上 |
| `_get_git_info` | ✅ 同上 |
| `_get_host_runtime_cache` 构建提示词字符串 | ✅ 所有字段在 Windows 上正常填充，不会遗漏或注入错误信息 |

### stdio_client.py — POSIX 路径前缀判断不会误伤 Windows 绝对路径

| 检查项 | 结论 |
|--------|------|
| `_is_windows_abs_path` 静态方法 | ✅ 正确识别 `C:\...`、`D:\...` 等 Windows 绝对路径 |
| `_map_workspace_path` 中调用 `_is_windows_abs_path` | ✅ Windows 绝对路径走提前返回路径，不经过 POSIX 路径映射 |
| `_rewrite_command_for_container` 中调用 `_is_windows_abs_path` | ✅ Windows 绝对路径被识别后提取 basename |
| `_rewrite_arg_for_container` | ✅ 间接通过 `_rewrite_path_like_value_for_container` 调用 `_map_workspace_path`，正确跳过 Windows 路径 |
| `_prepare_launch` 非容器模式 | ✅ 直接使用命令+参数，不涉及路径类型判断 |

---

## 总结

| 严重程度 | 数量 | 核心问题 |
|---------|------|---------|
| **高** | 3 | Shell 脚本不可执行；路径授权校验绕过 Windows 敏感路径；根目录检查不完整 |
| **中** | 4 | API 字段名 macOS 专属；应用图标 404；容器路径前缀仅 POSIX；`os-release` 缺少守卫 |
| **低** | 4 | `get_windows_deny_read_paths` 死代码；GET 端点不返回 Windows deny 路径；`_open_file_with_app` 特殊字符；PowerShell 执行策略 |
| **无问题** | 6 区域 | file_open.py Windows 分支完整；runtime_mixin.py Windows 信息正确；stdio_client.py 路径判断无误；ocr/search_engine/perf_log/base_mixin/auth/context/state 无平台代码；setup/migrate 跨平台；docker/package.json 跨平台 |

**整体评估**: Python 代码层的 Windows 适配质量较好 —— `runtime_mixin.py` 和 `file_open.py` 的 Windows 分支基本完整，`stdio_client.py` 已考虑 Windows 绝对路径。主要缺口在 (1) **部署入口脚本**（bash only，Windows 用户需自行拼装命令），(2) **路径安全校验系统**（macOS 中心，Windows 路径校验缺失），(3) **应用图标** 等 UI 细节。

---

*本报告由子智能体 #5 自动生成，基于只读静态审查，未修改任何文件。*
