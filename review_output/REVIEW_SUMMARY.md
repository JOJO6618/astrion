# Windows 适配代码审查汇总（除沙箱外）

> 审查日期：2026-07-30｜范围：全代码库 Windows 宿主机模式适配缺口
> 方法：3 个子智能体分区静态审查 + 主智能体对路径层/子智能体调度链的实证核查
> 实证素材：本次审查过程中子智能体调度器真实发生的 TimeoutError、"已终止"误标、asyncio 传输层告警

---

## 〇、数据存储路径专项结论（用户点名问题）

**结论：数据存储路径本身基本无需适配。**
- `config/paths.py` 数据根 `~/.astrion/astrion` 基于 `Path.home()`/`expanduser()`，Windows 下落点为 `C:\Users\<用户>\.astrion\astrion`，可用 `ASTRION_DATA_ROOT` 环境变量覆盖。跨平台正确。
- 工作区 `.astrion/` 子目录（skills/memory/review/user_upload）全部用 `Path /` 拼接，无硬编码分隔符。
- **唯一隐患**：少数地方用**正斜杠子串**判断路径模式（见 P1-4），Windows 反斜杠路径下会失效。

---

## 一、与本次实际报错直接相关的 bug 链（modules/sub_agent/）⭐最高优先级

本次审查过程中真实复现的问题，构成完整因果链：

### Bug A：`_run_coro` 10 秒调度超时（manager.py:130-134）
```python
future = asyncio.run_coroutine_threadsafe(self._create_task(coro), loop)
return future.result(timeout=10)
```
所有子智能体共用一个后台事件循环线程。循环线程一旦被占满超过 10s（Windows 下文件 I/O 慢、Defender 扫描、并发流式输出叠加），`future.result` 抛 `TimeoutError`。本次第 3 个子智能体创建即因此失败（报错信息为空字符串，正是 `concurrent.futures.TimeoutError` 的特征）。
> 根因确定性：超时机制与影响 **百分百确定**；"循环为何被占满 10s" 属于 **很大概率**（并发创建 + Windows I/O 慢），未做 profiling 实证。

### Bug B：状态先提交、后调度、失败无回滚（manager.py:200-300）
`create_sub_agent` 在 `_run_coro` **之前**就已完成：建任务目录、写 task.txt/system_prompt.txt、登记 `self.tasks`、`_mark_agent_id_used`、`_save_state()`、创建交付目录。
超时后无任何回滚 → 本次实证后果三连：
1. 重试报"该对话已使用过编号 3"（agent_id 被占）；
2. 换编号重试报"交付目录必须为不存在的新目录"（目录已建）；
3. **幽灵任务**：超时的协程并未取消，循环空闲后仍被调度执行——`review_output/agent3/review_server.md` 就是"已失败"的任务后来真实交付的。

### Bug C：状态调和竞态 → 全部误标"已终止"（state.py:499-545）
`_refresh_task_runtime_state` 判定逻辑：任务记录为 running + 本地 `_running_tasks` 无句柄 + 无 output 文件 → `_mark_task_terminated`（吸收态，不可逆）。
从 `_save_state()` 到 `_running_tasks[task_id] = asyncio_task` 之间存在窗口期（Windows 下被 Bug A 放大到秒级甚至 10s），此间任何线程/manager 实例触发 `reconcile_task_states` 都会把新任务误标 terminated。
**本次实证**：所有子智能体显示"已终止"，但实际都在运行并正常交付。 terminated 是吸收态，误标后即使任务健康运行也不会恢复。

### Bug D：Windows asyncio 子进程清理缺陷（terminal_ops/run.py）
日志中的 `ProactorBasePipeTransport.__del__` ValueError、"Task was destroyed but it is pending"（`_read_stream`，run.py:217）、`BaseSubprocessTransport unclosed` 均指向：
- `_read_stream` 读取任务在异常路径下泄漏（创建后到 `_finish_reader_tasks` 之间任何非预期异常都会泄漏）；Windows Proactor 循环下管道传输层未显式关闭，GC 时炸出告警。
- `os.killpg`（run.py:252/259/266）在 Windows 上**不存在**，虽被 `except Exception: pass` 兜住不崩溃，但优雅终止链（SIGINT→2s→SIGKILL）完全失效，每次超时多等 2s 后强杀；CancelledError 路径同理。

### Bug E：`_ensure_event_loop` 无锁（manager.py:102-122）
并发创建子智能体时可能创建多个事件循环，`self._event_loop` 被覆盖，任务散落在不同循环上，恢复/回调逻辑假设单循环。

**修复方向**（按序）：
1. 调度成功后再提交状态，或失败时完整回滚（删目录、释放 agent_id、删记录）；
2. `_running_tasks` 登记与记录保存原子化，消除 reconcile 窗口；`_refresh_task_runtime_state` 对"刚创建 N 秒内"的任务跳过 terminated 判定；
3. `_run_coro` 去掉 10s 硬超时（改用回调通知 + 状态机），或至少 60s 且超时即取消协程；
4. `_ensure_event_loop` 加锁；
5. run.py 的进程终止按平台分流（Windows: `process.kill()` / `taskkill /T /F`，或 CTRL_BREAK_EVENT + CREATE_NEW_PROCESS_GROUP）；`_read_stream` 任务用 try/finally 兜底收口。

---

## 二、P0：Windows 直跑模式功能性缺陷

| # | 位置 | 问题 | 影响 |
|---|------|------|------|
| 1 | `modules/terminal_ops/run.py:252/259/266` | `os.killpg` Windows 不存在 | 超时/取消时无优雅终止，+2s 延迟，可能残留孤儿进程 |
| 2 | `modules/background_command_manager.py:325/332/418/430/433` | `os.killpg` 不存在 + `signal.SIGKILL` 不存在 | 后台命令**无法强制终止**，`_terminate_pid` 返回 False，进程残留 |
| 3 | `modules/terminal_ops/run.py:66/74/82` | `check_environment()` 硬编码 `python3`（检测结果 `self.python_cmd` 被忽略） | Windows 无 `python3` 命令，环境检查全失败 |
| 4 | `modules/sub_agent/manager.py` + `state.py` | 上述 Bug A-E | 子智能体创建超时、幽灵任务、状态误标"已终止" |

## 三、P1：安全校验与兼容性缺口

| # | 位置 | 问题 | 影响 |
|---|------|------|------|
| 1 | `server/chat/permission.py:83-99` | `_path_conflicts_with_deny_list` 只查 macOS deny 列表，`get_windows_deny_read_paths()` 已定义却无人调用（死代码） | Windows 下可授权 `~/.ssh` 等敏感路径且无冲突告警 |
| 2 | `server/chat/permission.py:150` | 根目录检查只认 `/`，不认 `C:\` 等驱动器根 | 可将整个驱动器设为可写 |
| 3 | `modules/file_manager/path_mixin.py:157` | `Path("/tmp").resolve()` 在 Windows 变成 `C:\tmp`、`C:\private\tmp`，静默进入读写白名单 | 语义错误；若 `C:\tmp` 存在则被意外放行。应改 `tempfile.gettempdir()` 并按平台分支 |
| 4 | 正斜杠模式判断：`role_store.py:65`、`tools_execution.py:1918/2148/2165`（`'/web/users/' in`）、`crud_mixin.py:68`（`"/.astrion/" in`） | Windows resolve 后是反斜杠，子串判断失效 | Windows 上跑 web 模式会误判为 host 模式（host 模式下不触发；属部署面隐患） |
| 5 | `modules/terminal_ops/run.py:373` | `install_package` 硬编码 `python3` | Windows 包安装失败 |
| 6 | 部署入口：`_bootstrap.sh`、`start.sh`、`setup.sh` | 纯 bash + `$VENV_DIR/bin/python` POSIX 路径 | Windows 新用户无法按文档启动，缺 `.bat`/`.ps1` 入口 |

## 四、P2：体验与健壮性

| # | 位置 | 问题 | 影响 |
|---|------|------|------|
| 1 | `modules/user_manager.py:175-216` | symlink 失败兜底 copy2（Windows 默认无权限建符号链接） | 不崩溃，但个性化/记忆文件**不再共享**且静默分叉；web 模式相关 |
| 2 | `server/status/file_open.py:279-305` | 应用图标接口非 darwin 直接 404 | Windows"打开方式"面板图标缺失 |
| 3 | `main.py is_unsafe_path` + `config/security.py` | 已含 `C:\Windows` 等禁用项，但 `startswith` 比较未做大小写归一 | `c:\windows` 小写路径可绕过（Windows 路径大小写不敏感） |
| 4 | `permission.py:128-156` | API 字段全为 `macos_*` 命名 | 语义混乱，Windows deny 配置无出口 |
| 5 | `runtime_mixin.py:138-141` | PowerShell 探测缺 `-ExecutionPolicy Bypass`；wmic 已弃用 | 设备型号探测可能返回 unknown（仅展示信息） |

## 五、已确认无需适配的部分 ✅

- **数据存储路径**：`config/paths.py` 全链跨平台（见第〇节）
- `utils/terminal_factory.py`：cmd/powershell/Git Bash/wsl 探测完备
- `modules/terminal_ops/python.py`：Windows python 探测顺序正确（python > py > python3）
- `server/status/file_open.py` Windows 分支：`os.startfile` + winreg/ctypes 应用关联查询已实现，非空壳
- `runtime_mixin.py` Windows 系统信息注入完整
- `mcp_client_manager/stdio_client.py` 已识别 Windows 绝对路径
- `persistent_terminal` 未使用 pty，Windows 兼容
- Docker 部署路径、package.json scripts、`scripts/setup.py`/`migrate_runtime_data.py` 均跨平台
- 沙箱层（WSL2 + bwrap）本次不重复评估（已完成）

---

## 修复建议顺序

1. **先修子智能体调度链**（Bug A-E）——它正在实际咬人，且会随子智能体并发使用越来越频繁地触发
2. P0-2/3 进程终止与 python3 硬编码（小改动大收益）
3. P1-1/2/3 安全校验 Windows 补全（权限面）
4. P1-6 提供 Windows 启动脚本（新用户第一道门槛）
5. P2 按需排期
