# 终端/进程执行层 Windows 宿主机直跑模式兼容性审查报告

**审查日期**: 2026-07-30  
**审查范围**: terminal_ops / persistent_terminal / terminal_manager / background_command_manager / terminal_factory / config/terminal / host_sandbox_runner / core mode 分支  
**审查目标**: 非沙箱 Windows 宿主机直跑（`host_execution_mode=direct`）兼容性  
**系统验证**: 当前运行于 `win32`，`os.killpg` 不存在，`signal.SIGKILL` 不存在，`signal.SIGHUP` 不存在，`signal.SIGINT` 存在（value=2）

---

## 目录

1. [os.killpg / signal.SIGKILL 在 Windows 上缺失](#1-oskillpg--signalsigkill-在-windows-上缺失)
2. [check_environment 硬编码 python3](#2-check_environment-硬编码-python3)
3. [install_package 硬编码 python3](#3-install_package-硬编码-python3)
4. [background_command_manager._terminate_pid SIGKILL 回退失效](#4-background_command_manager_terminate_pid-sigkill-回退失效)
5. [start_new_session 在 Windows 上的语义差异](#5-start_new_session-在-windows-上的语义差异)
6. [已确认无问题的关键点](#6-已确认无问题的关键点)
7. [总结与优先级建议](#7-总结与优先级建议)

---

## 1. os.killpg / signal.SIGKILL 在 Windows 上缺失

### 1.1 `modules/terminal_ops/run.py` — RunMixin._run_command_subprocess

| 位置 | 代码 | Windows 行为 |
|------|------|-------------|
| `run.py:252` | `os.killpg(process.pid, signal.SIGINT)` | **AttributeError**（os.killpg 不存在），被 `except Exception: pass` 静默吞噬 |
| `run.py:259` | `os.killpg(process.pid, signal.SIGKILL)` | 同上，且 `signal.SIGKILL` 也不存在 |
| `run.py:266` | `os.killpg(process.pid, signal.SIGKILL)` | 同上（CancelledError 分支） |

**触发条件**: Windows 宿主机直跑模式（`host_execution_mode=direct`），且命令**超时**（`asyncio.TimeoutError`）或被**取消**（`asyncio.CancelledError`）。

**严重程度**: **高**  
- 不会导致崩溃（有 `except Exception: pass` 兜底）。  
- 但 `os.killpg` 调用静默失败，导致预期的**SIGINT → 2秒等待 → SIGKILL** 优雅终止链条完全断裂。  
- 最终到达 `process.kill()`（`run.py:260`），该调用在 Windows 上等效于 `TerminateProcess`，可以强制终止进程。  
- 后果：**没有优雅终止**，超时/取消场景下的子进程管理退化为立即强杀；若 `process.kill()` 也失败（如权限不足），进程会变成孤儿进程泄漏。

**修复建议**:
```python
# 在文件头部添加 win32 兼容函数
import sys
if sys.platform == "win32":
    def _killpg(pid, sig):
        """Windows 上没有 killpg，使用 os.kill 替代（仅 SIGINT/CTRL_C_EVENT 有效）。"""
        if sig == signal.SIGINT:
            os.kill(pid, signal.CTRL_BREAK_EVENT)  # 或 signal.SIGINT
        else:
            # SIGKILL 在 Windows 上不存在，用 process.kill()
            pass  # 由调用方 process.kill() 兜底
else:
    def _killpg(pid, sig):
        os.killpg(pid, sig)
```
并用 `_killpg(process.pid, signal.SIGINT)` 替换所有 `os.killpg` 调用。

---

### 1.2 `modules/background_command_manager.py` — _terminate_pid / 超时处理

| 位置 | 代码 | Windows 行为 |
|------|------|-------------|
| `:325` | `os.killpg(process.pid, signal.SIGINT)` | AttributeError（os.killpg 不存在） |
| `:332` | `os.killpg(process.pid, signal.SIGKILL)` | AttributeError（os.killpg + SIGKILL 都不存在） |
| `:418` | `os.killpg(normalized, signal.SIGINT)` | AttributeError |
| `:430` | `os.killpg(normalized, signal.SIGKILL)` | AttributeError |
| `:433` | `os.kill(normalized, signal.SIGKILL)` | **AttributeError**（signal.SIGKILL 不存在） |

**触发条件**: Windows 宿主机直跑模式 + 后台命令超时或手动取消。

**严重程度**: **高**  
- 与 1.1 同理，所有 `os.killpg` 在 Windows 上静默失效。  
- 第 433 行的 `os.kill(normalized, signal.SIGKILL)` 因 `signal.SIGKILL` 不存在而失败。  
- 第 418→421 的降级链 `os.killpg → os.kill(normalized, signal.SIGINT)` 是有效的（因为 SIGINT 在 Windows 上存在，`os.kill(pid, 2)` 可发送 Ctrl+C）。  
- 但第 430→433 的 SIGKILL 降级则完全失败。  
- 结果：后台命令**不可被强制终止**，`_terminate_pid` 返回 False，进程残留。

**修复建议**:  
将第 433 行 `os.kill(normalized, signal.SIGKILL)` 替换为：
```python
try:
    os.kill(normalized, signal.SIGTERM)  # SIGTERM 在 Windows 上存在并有效
except Exception:
    # 最终手段：用 taskkill
    subprocess.run(["taskkill", "/F", "/PID", str(normalized)], 
                   capture_output=True, timeout=3)
```

---

## 2. check_environment 硬编码 python3

### `modules/terminal_ops/run.py` — RunMixin.check_environment

| 行号 | 代码 | 问题 |
|------|------|------|
| `:66` | `'python3 --version'` | Windows 上 `python3` 通常不存在（应为 `python` 或 `py`） |
| `:74` | `'python3 -m pip --version'` | 同上 |
| `:82` | `'python3 -m pip list --format=json'` | 同上 |

**触发条件**: Windows 宿主机直跑模式 + `check_environment()` 被调用。

**严重程度**: **高**  
- `self.python_cmd` 通过 `_detect_system_python()` 已正确检测（在 Windows 上优先尝试 `["python", "py", "python3"]`），但 `check_environment()` 完全忽略了该检测结果，直接硬编码 `python3`。  
- 若系统没有 `python3`（Windows 默认没有），这三个命令全部失败，返回空版本信息。  
- 这会影响环境检查功能的可用性。

**修复建议**:  
将 `check_environment()` 中所有 `python3` 替换为 `self.python_cmd`：
```python
version_result = await self.run_command(
    f'{self.python_cmd} --version',
    timeout=5
)
```
（同理适用于 pip 和 pip list）

---

## 3. install_package 硬编码 python3

### `modules/terminal_ops/run.py` — RunMixin.install_package

| 行号 | 代码 | 问题 |
|------|------|------|
| `:373` | `command = f'python3 -m pip install {package}'` | Windows 上 `python3` 不存在 |

**触发条件**: Windows 宿主机直跑模式 + `install_package()` 被调用。

**严重程度**: **中**  
- 注释写着"使用通用 python3 占位，由 run_command 根据执行环境重写"，但 `run_command` 没有重写逻辑。  
- 在 Windows 直跑模式下直接传递给 `create_subprocess_shell`，cmd.exe 找不到 `python3` 命令，返回错误。

**修复建议**:  
```python
command = f'{self.python_cmd} -m pip install {package}'
```

---

## 4. background_command_manager._terminate_pid SIGKILL 回退失效

### `modules/background_command_manager.py`

| 行号 | 代码 | 问题 |
|------|------|------|
| `:430-433` | `os.killpg(normalized, signal.SIGKILL)` → `os.kill(normalized, signal.SIGKILL)` | 两条降级路径均失败 |

**触发条件**: Windows 直跑模式 + 后台命令需要强制终止（SIGINT 发送后进程仍在运行）。

**严重程度**: **中**  
- `signal.SIGKILL` 在 Windows 上完全不存在。  
- `os.killpg` 也不存在。  
- 导致强制终止完全失效，进程残留。

**修复建议**: 见 1.2 修复建议。

---

## 5. start_new_session 在 Windows 上的语义差异

### `modules/terminal_ops/run.py` 和 `modules/background_command_manager.py`

**受影响的 `start_new_session=True` 调用点**:

| 文件 | 行号 | 调用方式 |
|------|------|---------|
| `run.py` | `:174` | `create_subprocess_exec(..., start_new_session=True)` — 沙箱路径 |
| `run.py` | `:201` | `create_subprocess_shell(command, ..., start_new_session=True)` — 直跑路径 |
| `run.py` | `:209` | `create_subprocess_exec(*exec_cmd, ..., start_new_session=True)` — Docker 路径 |
| `background_command_manager.py` | `:249,269,280` | `subprocess.Popen(..., start_new_session=True)` — 三个分支 |

**Windows 行为**:  
- 在 Windows 上，`start_new_session=True` 对应 `subprocess.CREATE_NEW_PROCESS_GROUP`。  
- 子进程会获得一个新的**进程组 ID**，但不会创建新的**会话**（Windows 没有会话概念）。  
- `os.killpg()` 在 Windows 上不存在，所以即使进程组创建了也无法通过 killpg 发送信号。  
- 但 `os.kill(pid, signal.CTRL_C_EVENT)` 或 `os.kill(pid, signal.CTRL_BREAK_EVENT)` 可以发送到进程组。

**严重程度**: **低**  
- `start_new_session=True` 本身不会出错，只是语义不同。  
- 创建进程组有助于用 `GenerateConsoleCtrlEvent` 终止进程树，但当前代码没有实现该路径。  
- 主要问题仍是 `os.killpg` 不可用（见 #1）。

**修复建议**:  
可考虑在 Windows 上用 `taskkill /T /PID {pid}`（终止进程树）作为 `os.killpg` 的替代。

---

## 6. 已确认无问题的关键点

### 6.1 `persistent_terminal` 未使用 pty
所有 `persistent_terminal/` 下的文件（`start.py`, `command.py`, `io.py`, `lifecycle.py`, `base.py`）均使用 `subprocess.Popen(... stdin=subprocess.PIPE, stdout=subprocess.PIPE, ...)`，**没有导入或使用 `pty` 模块**。Windows 上完全兼容。

### 6.2 `/bin/bash` 硬编码仅出现在容器/WSL 路径
- `modules/terminal_ops/run.py` 和 `modules/background_command_manager.py` 中的 `/bin/bash -lc` 仅出现在 `session.mode == "docker"` 的 Docker exec 路径。**Windows 直跑不走这个分支**。
- `modules/host_sandbox_runner.py` 中 Windows 沙箱路径用的是 `"bash"`（WSL2 内的 bash），而非 `/bin/bash`——这也是正确的。

### 6.3 硬编码 POSIX PATH 仅出现在 Docker exec 路径
- `"PATH=/opt/agent-venv/bin:..."` 仅在 Docker 容器 exec 命令中使用。Windows 直跑不走这个分支。

### 6.4 `TERMINAL_SANDBOX_SHELL=/bin/bash` 不直接影响 Windows 直跑
- 该配置值仅影响 Docker/WSL 容器模式下的 shell 选择。Windows 直跑模式使用 `TerminalFactory.get_shell_command()` 选择 shell（默认 cmd.exe）。

### 6.5 `utils/terminal_factory.py` 的 Windows 支持完备
- `_detect_available_shells`: 正确检测 cmd.exe / powershell.exe / Git Bash / wsl.exe  
- `get_shell_command()`: Windows 优先级 **cmd > powershell > git-bash**  
- `get_python_command()`: Windows 正确优先 `python` > `py` > `python3`  
- `get_env_activation_command()`: 正确查找 `Scripts/activate.bat`  
- `create_terminal_config()`: 设置 `PYTHONIOENCODING=utf-8` 和 `chcp 65001`  
- `format_command_with_timeout()`: 正确返回原命令（不包装 timeout）  
- `test_shell()`: 正确使用 `/c` 标志

### 6.6 `modules/terminal_ops/python.py` 的 Python 检测逻辑正确
- `_detect_preinstalled_python()`: 在 Windows 上检查 `Scripts/` 目录  
- `_detect_system_python()`: Windows 优先顺序 `["python", "py", "python3"]`  
- `_is_blocked_python_candidate()`: 仅在 `sys.platform == "darwin"` 下生效，Windows 不影响  
- `_build_python_env()`: 使用 `os.pathsep`，跨平台兼容

### 6.7 `shell=True` 在 Windows 上行为正确
- `asyncio.create_subprocess_shell(command, shell=True)` 在 Windows 上使用 `%COMSPEC%`（默认 cmd.exe）。  
- 命令字符串直接传给 cmd.exe 的 `/c` 参数。  
- 问题不在于 `shell=True` 本身，而在于**传给 shell 的命令内容**（如 `python3`）可能不兼容。

### 6.8 Windows 沙箱（WSL2 + bubblewrap）路径完善
- `modules/host_sandbox_runner.py` 中的 `_build_windows_plan()`, `_build_windows_readonly_plan()`, `_build_windows_shell_plan()` 均已实现。  
- 使用 `wsl.exe -d astrion-sandbox -- bwrap --unshare-all ...` 架构。  
- 网络权限档位（full/restricted/none）均有对应策略。  
- 敏感路径掩蔽通过 `_windows_deny_read_targets()` 实现。  
- `stderr_ignore_regexes` 过滤 wsl.exe 的 localhost 代理警告。  
- `_ensure_wsl_sandbox_distro()` 有完整的探测与错误提示。

### 6.9 `core/main_terminal_parts/context/mode.py` 的 Windows 分支
- `_build_execution_mode_message()`: 检测 `platform.system() == "Windows"` 时使用不同的模板 `execution_mode/windows`。  
- `_build_execution_mode_switch_notice()`: Windows 切换通知完整包含 WSL2 ↔ cmd 的路径/命令转换说明。  
- `_build_windows_environment_rules()`: 正确区分 sandbox（WSL2 Linux）与 direct（Windows 原生）的环境说明。  
- `_build_windows_mode_rules()`: 正确的行为规则说明。  
- 这些代码是 prompt 模板层，不直接影响执行兼容性。

---

## 7. 总结与优先级建议

| 优先级 | 问题 | 影响 |
|--------|------|------|
| **P0-立即修复** | #1 `os.killpg` 在 `run.py` 和 `background_command_manager.py` 中多处使用 → Windows 超时/取消场景进程管理失效 | 直跑模式下子进程泄漏、超时命令无法终止 |
| **P0-立即修复** | #2 `check_environment()` 硬编码 `python3` → Windows 上环境检查功能不可用 | 影响工具链检测功能 |
| **P1-尽快修复** | #3 `install_package()` 硬编码 `python3` → Windows 上包安装失败 | 影响包安装功能 |
| **P1-尽快修复** | #4 `background_command_manager._terminate_pid` SIGKILL 降级完全失效 | 后台命令无法强制终止 |
| **P3-跟踪改进** | #5 `start_new_session` 语义差异，配合 `os.killpg` 修复可一并解决 | 配合#1修复 |

### Windows 直跑模式下的代码路径总览

```
TerminalOperator.run_command()
  ├─ container_session/Docker → _run_command_subprocess()
  │   └─ Docker exec path (非 Windows 直跑)
  ├─ _get_toolbox() → ToolboxContainer (Docker 容器路径)
  └─ _run_command_subprocess() [关键路径]
      ├─ use_host_sandbox=True (sandbox模式) → build_host_sandbox_plan()
      │   └─ Windows: wsl.exe → WSL2 → bwrap → bash -lc command
      │   └─ 用时序: os.killpg() 失败, process.kill() 成功
      ├─ use_host_sandbox=True + sandbox_disabled → 拒绝执行
      └─ use_host_sandbox=False (direct模式) → create_subprocess_shell(cmd, shell=True)
          └─ cmd.exe /c {command}
          └─ 用时序: os.killpg() 失败, process.kill() 成功
```

所有 `os.killpg` 调用点都在直接或间接的子进程管理路径上，且都被 `except Exception: pass` 包裹。因此**不会崩溃**，但进程管理的可靠性严重下降。

---

## 附件：关键调用点速查表

| 文件 | 行号 | 符号 | Windows 兼容? | 严重程度 |
|------|------|------|--------------|---------|
| `terminal_ops/run.py` | 66,74,82 | `'python3 --version'` | ❌ `python3` 不存在 | 高 |
| `terminal_ops/run.py` | 252 | `os.killpg(pid, SIGINT)` | ❌ killpg 不存在 | 高 |
| `terminal_ops/run.py` | 259 | `os.killpg(pid, SIGKILL)` | ❌ killpg+SIGKILL 都不存在 | 高 |
| `terminal_ops/run.py` | 266 | `os.killpg(pid, SIGKILL)` | ❌ 同上 | 高 |
| `terminal_ops/run.py` | 373 | `f'python3 -m pip...'` | ❌ `python3` 不存在 | 中 |
| `background_command_manager.py` | 325 | `os.killpg(pid, SIGINT)` | ❌ killpg 不存在 | 高 |
| `background_command_manager.py` | 332 | `os.killpg(pid, SIGKILL)` | ❌ killpg+SIGKILL 不存在 | 高 |
| `background_command_manager.py` | 418 | `os.killpg(pid, SIGINT)` | ❌ killpg 不存在 | 高 |
| `background_command_manager.py` | 430 | `os.killpg(pid, SIGKILL)` | ❌ killpg+SIGKILL 不存在 | 高 |
| `background_command_manager.py` | 433 | `os.kill(pid, SIGKILL)` | ❌ SIGKILL 不存在 | 中 |
| `terminal_manager.py` | 587+ | `_build_wrapped_command` | ⚠️ `sh -c` 语法 | 低（未使用） |
| `persistent_terminal/*.py` | 全部 | pty 模块 | ✅ 未使用 pty | - |
| `utils/terminal_factory.py` | 全部 | Windows 支持 | ✅ 完备 | - |
| `terminal_ops/python.py` | 全部 | Python 检测 | ✅ 正确 | - |
| `host_sandbox_runner.py` | Windows 函数 | WSL2 沙箱 | ✅ 完善 | - |
