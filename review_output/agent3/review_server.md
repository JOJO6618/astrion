# Server 层 / 脚本 / 杂项 Windows 兼容性审查报告

> 审查日期：2026-07-30
> 审查范围：server 层、运行时环境探测、脚本与杂项
> 目标：甄别在 Windows 宿主机模式下可能出现的兼容性问题

---

## 目录

1. [file_open.py — Windows 文件打开/应用选择逻辑](#1-file_openpy)
2. [runtime_mixin.py — Windows 系统信息注入](#2-runtime_mixinpy)
3. [stdio_client.py — POSIX 路径前缀误判](#3-stdio_clientpy)
4. [permission.py — 路径校验的 macOS 偏好](#4-permissionpy)
5. [host_sandbox_policy.py — Windows 敏感路径支持](#5-host_sandbox_policypy)
6. [scripts/setup.py — Windows 兼容性](#6-scriptssetuppy)
7. [scripts/migrate_runtime_data.py — Windows 兼容性](#7-scriptsmigrate_runtime_datapy)
8. [_bootstrap.sh / setup.sh / start.sh — Shell 脚本依赖](#8-_bootstrapsh--setupsh--startsh)
9. [docker/ 目录 — Dockerfile 与工具需求](#9-docker-目录)
10. [package.json scripts — Node 构建流程](#10-packagejson-scripts)
11. [server/auth.py / context.py / state.py — 平台相关代码](#11-serverauthpy--contextpy--statepy)
12. [modules/ocr_client.py / search_engine.py — 平台相关代码](#12-modulesocr_clientpy--search_enginepy)
13. [utils/perf_log.py / api_client/base_mixin.py — 平台相关代码](#13-utilsperf_logpy--api_clientbase_mixinpy)
14. [config/ 路径与设置 — 全局路径兼容性](#14-config-路径与设置)
15. [总结与建议](#15-总结与建议)

---

## 1. file_open.py

**文件**: `server/status/file_open.py`

### 1.1 `_open_path_in_file_manager`（约第 43-60 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — Windows 分支已实现 |
| **状态** | ✅ 正常可用 |
| **说明** | macOS 使用 `subprocess.Popen(["open", ...])`，Windows 使用 `os.startfile()`，Linux 使用 `xdg-open`。Windows 分支完整可用。 |

### 1.2 `_windows_open_app_candidates`（约第 173-276 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — 已实现完整的 Windows 文件关联查询逻辑 |
| **状态** | ✅ 功能完整 |
| **说明** | 使用 `ctypes.windll.Shlwapi.AssocQueryStringW` 查询默认程序，使用 `winreg` 枚举 OpenWithProgids / OpenWithList / UserChoice / Applications 注册表路径，兜底逻辑完整。返回应用列表上限 40 个。 |
| **风险点** | `expand_env()` 使用 `os.path.expandvars`，Windows 上能正确展开 `%ProgramFiles%` 等变量。 |
| **潜在问题** | 函数第一行 `if os.name != "nt" or file_path is None: return []` — 在 `os.name == "nt"` 时才执行，但 `os.name` 在 Windows 上是 `"nt"`，在 msys2/cygwin Python 下可能返回 `"posix"`。**严重程度：低**（仅影响罕见环境，标准 Windows Python 无问题）。 |

### 1.3 `_open_file_with_app`（约第 278-299 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — Windows 分支已实现 |
| **状态** | ✅ 正常可用 |
| **说明** | macOS 用 `open -a <app> <file>`，Windows 用 `subprocess.Popen([exe_path, file_path])`。路径校验 `.exe` 后缀正确。 |

### 1.4 `get_project_open_app_icon`（约第 341-371 行）— 应用图标接口

| 项目 | 内容 |
|------|------|
| **问题** | Windows 下始终返回 404 |
| **状态** | ⚠️ 已知限制，非阻断 |
| **严重程度** | **低** |
| **说明** | `if sys.platform != "darwin" or not app_id: return 404` — Windows 上没有图标获取逻辑。这是设计上的 macOS-only 功能（使用 `sips` 命令转换 `.icns` 图标）。Windows 下前端不会显示应用图标。 |
| **修复建议** | 可选：从 `.exe` 中提取图标（使用 `win32api` / `extract_icon` 或调用 `powershell` 获取），但优先级低。 |

### 1.5 `list_project_file_open_apps`（约第 319-330 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — 正确路由到 Windows 分支 |
| **状态** | ✅ 正常可用 |

### 1.6 `/api/project/open-file-with-app`（约第 373-389 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — Windows 正确调用 `_windows_open_app_candidates` 验证并委托 |
| **状态** | ✅ 正常可用 |

---

## 2. runtime_mixin.py

**文件**: `utils/context_manager/runtime_mixin.py`

### 2.1 `_get_os_description`（约第 119-136 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — Windows 分支已实现 |
| **状态** | ✅ 正常 |
| **说明** | `platform.system() == "Windows"` 分支使用 `platform.win32_ver()` 获取 release/version，回退到 `platform.release()`。返回格式如 `"Windows 10 (10.0.19041)"` 或 `"Windows 11"`。 |
| **注意** | `platform.win32_ver()` 在部分 Windows 系统上可能返回空字符串，代码有回退链 `release or version or platform.release()`，但 `platform.release()` 返回的是 NT 版本号（如 `"10"`），用户可见性稍差。**严重程度：低**。 |

### 2.2 `_get_device_model`（约第 148-164 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — Windows 分支已实现 |
| **状态** | ✅ 正常 |
| **说明** | 优先使用 PowerShell `Get-CimInstance Win32_ComputerSystem.Model`（跨 Windows 版本好），回退到 `wmic computersystem get model`。`WMIC` 在 Windows 11 24H2+ 中已弃用但仍有兼容层，PowerShell 路径更稳妥。 |

### 2.3 `_get_python_info` / `_get_node_info` / `_get_git_info`（约第 166-200 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — 使用 `shutil.which()`，Windows 上正确查找 `.exe` 后缀 |
| **状态** | ✅ 正常 |
| **说明** | `shutil.which("python")` 在 Windows 上会找到 `python.exe`（若在 PATH 中）。 |

### 2.4 `_get_host_runtime_cache` / `_build_host_runtime_environment`（约第 218-240 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — 调用上面所有函数，组合成系统信息字符串注入给模型 |
| **状态** | ✅ 正常 |
| **说明** | 注入内容如 `"OS: Windows 10 (10.0.19041) | Arch: AMD64 | Model: ..."`，模型可以正确理解环境。 |

### 2.5 整体评价

| 结论 | 说明 |
|------|------|
| ✅ Windows 信息不会缺失 | `_get_os_description()`, `_get_device_model()`, `_get_python_info()` 等都有 Windows 分支 |
| ✅ 不会影响提示词 | 返回清晰可读的 Windows 描述字符串 |
| ⚠️ 潜在问题 | `platform.win32_ver()` 在 Win11 上可能返回 `release="11"`, `version="10.0.22631"`，格式正确，但极少数精简版系统可能返回空。 |

---

## 3. stdio_client.py

**文件**: `modules/mcp_client_manager/stdio_client.py`

### 3.1 `CONTAINER_PREFIXES`（第 29-41 行）— 死代码

| 项目 | 内容 |
|------|------|
| **问题** | 死代码，未被引用 |
| **状态** | ✅ 不影响功能 |
| **严重程度** | **无** |
| **说明** | `CONTAINER_PREFIXES = ( "/workspace", "/usr/", "/bin/", ... )` 定义了 12 个 POSIX 路径前缀，但**整个项目中没有代码引用这个常量**。它不会对 Windows 路径造成任何误判，因为从未被使用。 |

### 3.2 `_is_windows_abs_path`（第 60-61 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — Windows 绝对路径识别已实现 |
| **状态** | ✅ 正常 |
| **说明** | `def _is_windows_abs_path(value: str) -> bool: return len(value) > 2 and value[1] == ":" and value[0].isalpha()` — 正确识别 `C:\...`、`D:\...` 等 Windows 绝对路径。 |

### 3.3 `_map_workspace_path`（约第 74-87 行）

| 项目 | 内容 |
|------|------|
| **问题** | POSIX 路径前缀判断的误判风险 |
| **严重程度** | **中** |
| **触发条件** | 当 MCP server 配置中的 `command` 或 `args` 包含 Windows 绝对路径（如 `C:\Users\xxx\AppData\Roaming\npm\npx`）且 `mount_path` 非 Windows 路径时 |
| **说明** | 函数逻辑：先检查 `raw.startswith(mount_path)`，再检查 `_is_windows_abs_path(raw)`，再检查 `not raw.startswith("/")`。Windows 绝对路径会通过 `_is_windows_abs_path` 检查后原样返回（不进行容器路径映射）。这行为是正确的。 |
| **风险** | 如果 `mount_path` 恰好与 Windows 路径某部分匹配（如 mount_path=`/workspace`，路径 `C:\workspace\xxx`），`raw.startswith("/workspace")` 不会匹配（因为以 `C:` 开头），所以安全。但如果 `mount_path` 被设为空或 `""`，则所有路径都不会触发容器映射。**实际上 mount_path 默认为 `/workspace`，不会误匹配 Windows 路径。** |
| **修复建议** | 无立即修复必要。建议在 `_map_workspace_path` 开头增加对 Windows 绝对路径的提前返回：`if self._is_windows_abs_path(raw): return raw`，使意图更清晰。 |

### 3.4 `_rewrite_command_for_container`（约第 105-117 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — 已处理 Windows 路径 |
| **状态** | ✅ 正常 |
| **说明** | 第 112 行 `if raw.startswith("/") or self._is_windows_abs_path(raw) or "\\" in raw:` — 将 Windows 绝对路径的命令退化为 basename（如 `C:\Program Files\nodejs\npx.exe` → `npx.exe`），与 POSIX 路径行为一致。 |

### 3.5 `_rewrite_arg_for_container`（约第 119-134 行）

| 项目 | 内容 |
|------|------|
| **问题** | 无 — 正确处理 `--path=value` 和路径值 |
| **状态** | ✅ 正常 |
| **说明** | 对 `=` 分隔的选项参数做左侧键匹配（`PATH_OPTION_KEYS`），右侧值调用 `_rewrite_path_like_value_for_container`。Windows 路径不会被错误重写（`_is_windows_abs_path` 返回 True 时原样返回）。 |

### 3.6 `start` 方法（第 159-170 行）

| 项目 | 内容 |
|------|------|
| **问题** | Windows 上 `subprocess.Popen` 的行为差异 |
| **严重程度** | **低** |
| **说明** | `subprocess.Popen(launch_cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, ...)` — 在 Windows 上，如果不设置 `creationflags` 或 `close_fds`，子进程可能继承父进程的句柄。但常见场景下不影响基本功能。 |
| **修复建议** | 可选：追加 `close_fds=True`（Windows 上 `close_fds` 需 `stdin/stdout/stderr` 均为 PIPE 时才支持，当前代码满足条件）。 |

### 3.7 `_read_message` — `select.select` 使用（第 187-213 行）

| 项目 | 内容 |
|------|------|
| **问题** | `select.select` 在 Windows 上仅支持 socket，不支持普通文件描述符/PIPE |
| **严重程度** | **高** |
| **触发条件** | Windows 宿主机模式下 MCP server 使用 stdio 传输，且进程 stdout 为非 socket 的 PIPE |
| **说明** | `select.select([stdout], [], [], min(0.3, remain))` — `stdout` 来自 `subprocess.Popen(stdout=subprocess.PIPE)`，是一个 PIPE（管道）。在 Windows 上，`select.select` **只能用于 socket 对象**，对普通文件句柄（包括 PIPE）会抛出 `OSError: [WinError 10093]` 或直接不可用。这意味着 MCP stdio 客户端在 Windows 上可能无法正常工作。 |
| **修复建议** | 替换为跨平台方案：使用 `threading.Thread` + 队列做异步读取，或使用 `asyncio` 的 `wait_for`/`run_in_executor`。最小修复：Windows 上 fallback 到非阻塞 `readline` + 超时轮询。 |

---

## 4. permission.py

**文件**: `server/chat/permission.py`

### 4.1 `_path_conflicts_with_deny_list`（约第 91-107 行）

| 项目 | 内容 |
|------|------|
| **问题** | 仅检查 macOS deny 列表，未检查 Windows deny 列表 |
| **严重程度** | **低** |
| **触发条件** | Windows 宿主机模式下，用户授权路径时 |
| **说明** | `_path_conflicts_with_deny_list` 仅调用 `get_macos_deny_read_paths()` 和 `get_macos_deny_read_regexes()`，不会检查 `get_windows_deny_read_paths()`。但 Windows 下 deny 路径也是 POSIX 风格（`~/.ssh` 等），而 `os.path.expanduser` 在 Windows 上会正确展开为 `C:\Users\<name>\.ssh`。所以如果 `DEFAULT_WINDOWS_DENY_READ_PATHS` 中的路径在 Windows 上展开后能匹配用户输入的 Windows 路径，实际上也能拦截。 |
| **修复建议** | 在 `_path_conflicts_with_deny_list` 中根据 `os.name` 选择对应的 deny 列表：`deny_paths = get_windows_deny_read_paths() if os.name == "nt" else get_macos_deny_read_paths()`。 |

### 4.2 `/api/path-authorization` 端点命名（第 284-316 行）

| 项目 | 内容 |
|------|------|
| **问题** | API 返回字段使用 `macos_` 前缀 |
| **严重程度** | **低** |
| **触发条件** | Windows 宿主机模式下调用路径授权 API |
| **说明** | GET 和 POST 端点返回/接收 `macos_writable_paths`, `macos_readable_extra_paths`, `macos_deny_read_paths`, `macos_deny_read_regexes` 字段。这些是 macOS 沙箱的命名约定，但在 Windows 上也能工作（字段名不影响功能）。前端如果写死了 macOS 命名，兼容性没问题。 |
| **修复建议** | 长期可以考虑改为通用命名（如 `writable_paths`, `readable_extra_paths`, `deny_read_paths`, `deny_read_regexes`），对前后端兼容命名空间做一层映射。 |

### 4.3 其他

| 项目 | 内容 |
|------|------|
| ✅ `os.path.abspath(os.path.expanduser(path))` | 在 Windows 上正常工作 |
| ✅ `re` 模块 | 跨平台一致 |
| ✅ Flask / Werkzeug | 跨平台兼容 |

---

## 5. host_sandbox_policy.py

**文件**: `modules/host_sandbox_policy.py`

### 5.1 Windows 敏感路径支持

| 项目 | 内容 |
|------|------|
| **状态** | ✅ 已实现 Windows 支持 |
| **说明** | 定义 `DEFAULT_WINDOWS_DENY_READ_PATHS`（`~/.ssh`, `~/.aws`, ...），提供 `get_windows_deny_read_paths()` 接口。但权限 API 层（`permission.py`）未调用该接口。功能已就绪但未连接到上层路由。 |

### 5.2 默认 deny 路径格式

| 项目 | 内容 |
|------|------|
| **问题** | `DEFAULT_WINDOWS_DENY_READ_PATHS` 使用 POSIX 风格路径 |
| **严重程度** | **低** |
| **说明** | 路径如 `~/.ssh` 是 POSIX 风格，但 `os.path.expanduser("~/.ssh")` 在 Windows 上返回 `C:\Users\<name>/.ssh`，`os.path.abspath` 进一步归一化为 `C:\Users\<name>\.ssh`。Windows 上 SSH 密钥实际存放在 `C:\Users\<name>\.ssh`，所以匹配正确。 |
| **修复建议** | 可选增加 Windows 原生路径变体（如 `~/AppData` 等），但当前列表已覆盖核心敏感目录。 |

---

## 6. scripts/setup.py

**文件**: `scripts/setup.py`

### 6.1 整体兼容性

| 项目 | 内容 |
|------|------|
| **状态** | ✅ **Windows 上可运行** |
| **说明** | 使用标准 Python 库（`argparse`, `json`, `secrets`, `shutil`, `sys`, `time`, `getpass`, `pathlib.Path`），全部跨平台兼容。 |

### 6.2 特定行分析

| 行号 | 内容 | 兼容性 |
|------|------|--------|
| ~238 | `ENV_PATH.chmod(0o600)` | ⚠️ Windows 上 `os.chmod` 对权限模型支持有限，但代码有 `except (OSError, NotImplementedError): pass` 保护，不会崩溃。 |
| ~67-69 | `Path("~/.astrion").expanduser()` | ✅ Windows 上展开为 `C:\Users\<name>\.astrion` |
| ~94 | `werkzeug.security.generate_password_hash` | ✅ 跨平台 |
| ~161-172 | `_render_env` 读取 `.env.example` | ✅ 标准文件操作 |

### 6.3 需要关注的点

| 问题 | 说明 |
|------|------|
| ⚠️ 依赖 `werkzeug` | 需要 `pip install -r requirements.txt` 先行安装。Windows 上安装 werkzeug 无问题。 |

---

## 7. scripts/migrate_runtime_data.py

**文件**: `scripts/migrate_runtime_data.py`

### 7.1 整体兼容性

| 项目 | 内容 |
|------|------|
| **状态** | ✅ **Windows 上可运行** |
| **说明** | 使用 `shutil`, `tarfile`, `datetime`, `pathlib.Path`, `argparse`，全部跨平台。`tarfile` 在 Windows 上工作正常（创建 `.tar.gz` 备份）。 |

### 7.2 特定行分析

| 行号 | 内容 | 兼容性 |
|------|------|--------|
| 全局 | `config` 路径解析 | 依赖于 `config/paths.py`，后者使用 `pathlib` 路径操作，Windows 上正确。 |
| ~129 | `tarfile.open(archive, "w:gz")` | ✅ Windows 上支持。 |
| ~138 | `shutil.copytree(src, dst)` | ✅ 跨平台。 |
| ~151 | `shutil.copy2(src, dst)` | ✅ 跨平台。 |

---

## 8. _bootstrap.sh / setup.sh / start.sh

### 8.1 Shell 脚本依赖总览

| 脚本 | 用途 | Windows 直接兼容性 |
|------|------|--------------------|
| `_bootstrap.sh` | 共享引导逻辑（venv 创建、依赖安装） | ❌ 纯 Bash，Windows 下无 Bash 不能直接运行 |
| `setup.sh` | 首次初始化入口 | ❌ 同上 |
| `start.sh` | 启动入口 | ❌ 同上 |
| `_bootstrap.sh` → `ensure_python_env()` | 使用 `python3 -m venv`, `pip install` | ❌ 命令名（`python3`）和 venv 路径（`.venv/bin/python`）均为 POSIX 风格 |

### 8.2 Windows 用户的替代执行方式

| 方法 | 说明 |
|------|------|
| **Python 直接执行** | `python -m scripts.setup`（代替 `setup.sh`）和 `python -m server.app`（代替 `start.sh`）可在 Windows cmd/PowerShell 中直接运行 |
| **Git Bash / MSYS2** | 可在 Git Bash 中执行 `.sh` 脚本，但 `_bootstrap.sh` 中 venv 路径 `.venv/bin/python` 在 Git Bash 下仍有效（Git Bash 模拟 POSIX 路径） |
| **WSL2** | 可在 WSL2 中运行完整脚本链 |
| **PowerShell 封装** | 需手动创建虚拟环境、安装依赖、启动服务 |

**问题**：`_bootstrap.sh:ensure_python_env()` 使用 `$VENV_DIR/bin/python` 作为 venv Python 路径，这在 Windows 上不成立（Windows venv 使用 `Scripts\python.exe`）。如果用户在 Git Bash 中运行，venv 在 Windows 上创建后路径是 `.venv\Scripts\python.exe`，但脚本寻找 `.venv/bin/python`，会失败。

**严重程度**：**中**（对于试图直接用 Bash 脚本来执行的 Windows 用户而言是阻塞问题；但核心 Python 代码本身没问题）

**修复建议**：
- 文档中明确 Windows 用户应直接使用 `python -m scripts.setup` 和 `python -m server.app`
- 可选：提供 `setup.ps1` / `start.ps1` PowerShell 脚本封装

---

## 9. docker/ 目录

### 9.1 Dockerfile

| 文件 | 用途 | Windows 兼容性 |
|------|------|----------------|
| `docker/terminal.Dockerfile` | 执行子容器（sandbox）的 Docker 镜像构建 | ✅ 与平台无关（Docker 构建跨平台） |
| `docker/toolbox-requirements.txt` | 容器内 Python 工具依赖 | ✅ 纯 pip 依赖列表 |

### 9.2 说明

`docker/terminal.Dockerfile` 用于构建 Agent 沙箱容器。在 Windows 上，用户可以使用 Docker Desktop 构建和运行此镜像，没有架构限制。Dockerfile 使用 `python:3.11-slim` 基础镜像，安装 `libreoffice`, `pandoc`, `chromium` 等工具，这些在 Linux 容器内都可用。

**Windows 用户运行沙箱模式**需要：
1. 安装 Docker Desktop for Windows
2. 运行 `docker build -f docker/terminal.Dockerfile -t agent-terminal .`
3. 设置 `TERMINAL_SANDBOX_MODE=web` 或保持默认

---

## 10. package.json scripts

### 10.1 npm scripts 分析

| 命令 | 内容 | Windows 兼容性 |
|------|------|----------------|
| `npm run dev` | `vite build --watch` | ✅ Vite 跨平台 |
| `npm run build` | `tsc --noEmit && stylelint && vite build` | ✅ TypeScript / Stylelint / Vite 均跨平台 |
| `npm run lint` | `eslint` | ✅ 跨平台 |
| `npm run format` | `prettier` | ✅ 跨平台 |
| `npm run cli` | `npm --prefix cli run dev` | ✅ 跨平台 |

### 10.2 注意事项

- `package.json` 中的 scripts 全部由 Node.js/npm 执行，在 Windows 上正常工作。
- `node_modules` 中的原生模块（如 `sherpa-onnx`）可能需要编译，但 `package.json` 的 `dependencies` 中大部分是纯 JS/TS 模块。
- `sherpa-onnx` 有预构建的 Windows 二进制文件，通常可直接使用。

**严重程度**：**无** — npm 脚本跨平台兼容。

---

## 11. server/auth.py / context.py / state.py

### 11.1 `server/auth.py`

| 行号/区域 | 分析 | 兼容性 |
|-----------|------|--------|
| 全局 | 使用 Flask、`pathlib.Path`、标准 Python | ✅ |
| ~88-108 | `_expire_session_cookie` 中的 `host.split(":")[0]` | ✅ 跨平台 |
| ~168-170 | `Path(UPLOAD_QUARANTINE_SUBDIR).expanduser()` 等 | ✅ |
| 整体 | 无平台特定代码 | ✅ |

### 11.2 `server/context.py`

| 行号/区域 | 分析 | 兼容性 |
|-----------|------|--------|
| 全局 | 逻辑密集型，使用标准 Python/Flask/SocketIO | ✅ |
| 路径操作 | 全部使用 `Path().expanduser().resolve()` | ✅ |
| 整体 | 无平台特定代码 | ✅ |

### 11.3 `server/state.py`

| 行号/区域 | 分析 | 兼容性 |
|-----------|------|--------|
| 全局 | 数据结构和线程常量 | ✅ |
| ~16 | `from config import LOGS_DIR, ...` | 取决于 config 路径解析 |
| 整体 | 无平台特定代码 | ✅ |

---

## 12. modules/ocr_client.py / search_engine.py

### 12.1 `modules/ocr_client.py`

| 分析 | 兼容性 |
|------|--------|
| 使用 `httpx`, `openai`, `base64`, `mimetypes`, `pathlib` | ✅ 全部跨平台 |
| `FileManager._validate_path` 在 Windows 上路径校验 | ⚠️ 取决于 FileManager 实现 |
| 整体 | 无平台特定代码 |

### 12.2 `modules/search_engine.py`

| 分析 | 兼容性 |
|------|--------|
| 使用 `httpx`, `json`, `pathlib`, `re`, `datetime` | ✅ 全部跨平台 |
| `Path(DATA_DIR).expanduser().resolve()` | ✅ |
| 整体 | 无平台特定代码 |

---

## 13. utils/perf_log.py / api_client/base_mixin.py

### 13.1 `utils/perf_log.py`

| 分析 | 兼容性 |
|------|--------|
| 使用 `time`, `datetime`, `pathlib` | ✅ 全部跨平台 |
| `PERF_LOG_PATH = Path(_LOGS_DIR) / "perf_debug.log"` | ✅ |
| 整体 | 无平台特定代码 |

### 13.2 `utils/api_client/base_mixin.py`

| 分析 | 兼容性 |
|------|--------|
| 使用 `httpx`, `json`, `asyncio`, `base64`, `os`, `pathlib` | ✅ 全部跨平台 |
| `Path(LOGS_DIR) / "api_requests"` | ✅ |
| 整体 | 无平台特定代码 |

---

## 14. config/ 路径与设置

**文件**: `config/paths.py`, `config/__init__.py`, `config/terminal.py`

### 14.1 路径系统兼容性

| 组件 | 分析 | 兼容性 |
|------|------|--------|
| `Path(__file__).resolve().parents[1]` | 项目根路径查找 | ✅ Windows 返回 `E:\astrion\agent-Specialization` |
| `Path("~/.astrion/astrion").expanduser()` | 数据根目录 | ✅ Windows 展开为 `C:\Users\<name>\.astrion\astrion` |
| `_norm()` 函数 | `expanduser()` + `resolve()` | ✅ 跨平台 |
| `settings.json` 路径 | `Path(data_root).expanduser() / "settings.json"` | ✅ |

### 14.2 TERMINAL_SANDBOX_SHELL 默认值

| 项目 | 内容 |
|------|------|
| **问题** | 默认 `/bin/bash` |
| **严重程度** | **低** |
| **说明** | `config/terminal.py` 第 18 行：`TERMINAL_SANDBOX_SHELL = os.environ.get(...) or "/bin/bash"`。这个变量用于 Docker 容器内 shell，不影响宿主机。Windows 用户使用 Docker 时容器内 shell 仍是 `/bin/bash`（Linux 容器），不是问题。但如果未来支持 Windows 容器，需要重新审视。 |

### 14.3 LINUX_SAFETY 与宿主机模式检测

| 项目 | 内容 |
|------|------|
| **问题** | 无 — `LINUX_SAFETY` 是独立于 Windows 适配的已有开关 |
| **说明** | `LINUX_SAFETY` 环境变量默认为 `"0"`（禁用），Windows 上无需设置。宿主机模式检测走 `TERMINAL_SANDBOX_MODE == "host"`，与平台无关。 |

---

## 15. 总结与建议

### 15.1 严重问题（必须修复）

| # | 文件 | 行号 | 问题 | 修复建议 |
|---|------|------|------|----------|
| 1 | `modules/mcp_client_manager/stdio_client.py` | ~200 | `select.select` 在 Windows 上不支持 PIPE，导致 MCP stdio 客户端读取消息时崩溃 | 替换为线程 + 队列异步读取方案，或 Windows 上 fallback 到非阻塞 `readline` 超时轮询 |

### 15.2 中等问题（建议修复）

| # | 文件 | 行号 | 问题 | 修复建议 |
|---|------|------|------|----------|
| 1 | `_bootstrap.sh` 及入口 `.sh` 脚本 | 全局 | venv 路径为 `bin/python`，Windows 上为 `Scripts\python.exe`，脚本无法直接使用 | 文档指明 Windows 用户直接 `python -m scripts.setup` 和 `python -m server.app`；可选提供 `setup.ps1`/`start.ps1` |
| 2 | `modules/mcp_client_manager/stdio_client.py` | ~74-87 | `_map_workspace_path` 未显式提前返回 Windows 绝对路径，依赖后续条件判断 | 函数开头增加 `if self._is_windows_abs_path(raw): return raw`，提高可读性和安全性 |

### 15.3 低等问题（可选修复）

| # | 文件 | 行号 | 问题 | 修复建议 |
|---|------|------|------|----------|
| 1 | `server/chat/permission.py` | ~91-107 | `_path_conflicts_with_deny_list` 未调用 `get_windows_deny_read_paths()` | 根据 `os.name` 选择对应 deny 列表 |
| 2 | `server/status/file_open.py` | ~341-371 | 应用图标接口在 Windows 下返回 404 | 可选实现 `.exe` 图标提取 |
| 3 | `server/chat/permission.py` | ~284-316 | API 字段使用 `macos_` 前缀 | 长期可考虑通用化命名 |
| 4 | `utils/context_manager/runtime_mixin.py` | ~125-128 | `platform.win32_ver()` 在极少数精简系统可能返回空 | 增加更 robust 的回退逻辑 |
| 5 | `modules/host_sandbox_policy.py` | ~48-60 | `DEFAULT_WINDOWS_DENY_READ_PATHS` 可补充 Windows 原生路径 | 可选增加 `~/AppData/Roaming` 等路径 |

### 15.4 确认无问题的关键点

| 区域 | 确认结论 |
|------|----------|
| `file_open.py` Windows 文件打开/应用选择 | **功能完整** — `_open_path_in_file_manager` 使用 `os.startfile`；`_windows_open_app_candidates` 使用 Win32 API 查询注册表；`_open_file_with_app` 使用 `subprocess.Popen` |
| `runtime_mixin.py` Windows 系统信息 | **完整正确** — `_get_os_description` 使用 `platform.win32_ver()`；`_get_device_model` 使用 PowerShell/WMIC；注入给模型的信息清晰可读 |
| `stdio_client.py` POSIX 路径前缀 | **`CONTAINER_PREFIXES` 为死代码** — 从未被引用；`_is_windows_abs_path` 正确识别 Windows 路径；路径映射逻辑对 Windows 路径安全 |
| `scripts/setup.py` | **可运行** — 纯 Python 跨平台脚本，`chmod` 异常已兜底 |
| `scripts/migrate_runtime_data.py` | **可运行** — 纯 Python 跨平台脚本 |
| `package.json` npm scripts | **完全兼容** — Node.js 生态跨平台 |
| `docker/terminal.Dockerfile` | **可构建** — Docker 跨平台，Linux 容器 |
| `server/auth.py`, `context.py`, `state.py` | **无平台相关代码** |
| `modules/ocr_client.py`, `search_engine.py` | **无平台相关代码** |
| `utils/perf_log.py`, `api_client/base_mixin.py` | **无平台相关代码** |
| `config/paths.py` | **路径兼容** — `pathlib.Path` 处理 Windows 路径正确 |
| `host_sandbox_policy.py` | **Windows 支持已就绪** — 有独立 `windows_deny_read_paths` 和获取接口 |

---

*审查完毕。除 `stdio_client.py` 的 `select.select` 问题（高严重度）和 Shell 脚本不可直接使用（中等严重度）外，server 层和工具代码在 Windows 宿主机模式下兼容性良好。*
