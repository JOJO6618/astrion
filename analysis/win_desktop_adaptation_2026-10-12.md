# Windows 桌面端适配排查报告

- 排查区间：`2ecdbd04` → `a85aeb54`（快进拉取，23 提交 / 352 文件 / +27775 −7686）
- 排查时间：2026-10-12
- 排查方式：5 个专题并行只读代码走查（改动用 `git diff`/`git show` 核对，结论均附文件+行号或提交号）
- **总体结论：本批改动未发现「必须先改 Windows 桌面壳才能正常运行」的硬缺口**；有 3 项建议处理、4 项行为变化需确认、若干需实机验证。

---

## 一、建议处理项

### W1. `show_ui` 卡片内嵌链接在 Windows 桌面壳失效（最值得处理）
- **现象**：桌面壳里，对话内 UI 卡片（`show_ui`）中的 `http(s)` 外链点击无反应；卡片内 `localhost/127.0.0.1` 回环链接也无法进入窗口内预览面板。
- **依据**：
  - `static/src/components/chat/InlineUiRenderer.vue:127-137`：`js=off` 静态卡片挂在 open Shadow DOM，点击监听只把锚点改写成 `target="_blank"`
  - `desktop/src-tauri/src/backend.rs:550-561`：主 webview **只有 `on_navigation`，没有 `on_new_window`** → new-window 请求被静默丢弃
  - `desktop-electron/src/window.js:91-102`：mac Electron 有 `setWindowOpenHandler` 转系统浏览器 → 所以「mac 能开、Windows 不能开」
  - `static/src/App.vue:1057-1072`：桌面回环链接捕获依赖 `event.target.closest('a[href]')`，事件在 Shadow DOM 内被重定向为 shadow host，**命中不到卡片内锚点**
- **建议**：在 `InlineUiRenderer.vue` 内统一处理锚点点击——外链走 `utils/openExternal.ts`、回环走预览 store 的 `openServerUrl()`（Shadow DOM 边界只能在组件内处理，App 级捕获兜不住）。壳侧补 `on_new_window` 可作为第二层兜底，但需重打包 Win 版。
- **同源问题**：`js=on` 的 iframe 运行时（`static/src/utils/inlineUi/frameRuntime.ts`）完全不处理锚点点击，卡片内链接会就地导航 iframe 到外站（`sandbox="allow-scripts"` 未开 `allow-popups`/`allow-top-navigation`，安全性收敛但体验异常）。建议同样拦截后 `postMessage` 给父窗口统一分流。

### W2. Windows 壳缺少持久化的「更新事件日志」
- **依据**：mac 本批新增 `desktop-electron/src/updater-log.js`（落盘 `userData/logs/desktop-update.log`，JSON 行、1MB 轮转 3 份备份，提交 `256a7f0b`）；`desktop/src-tauri/src/*.rs` 全文检索**未发现更新事件落盘**，只有 `bridge.rs` 内存态进度与 `main.rs:36-40` 的启动失败日志。
- **影响**：Windows 是 GUI 子系统（无控制台），更新卡住/失败时没有可回溯证据，排障只能靠用户描述。
- **建议**：在 `bridge.rs` 更新状态机切换点（checking/downloading/installing/restarting/error，`bridge.rs:182-191`）追写 JSON 行到日志目录。属增量能力，非本批引入的缺陷。

### W3. Windows 版本与 CHANGELOG 未收录本批共享能力
- **依据**：Windows 三处版本号当前一致，均为 `0.5.4`（`tauri.conf.json:4` / `Cargo.toml:3` / `package.json:4`）；mac 已到 `0.6.0`。`desktop/DESKTOP_CHANGELOG.md` 停在 `0.5.4`，未收录 `0.5.5`/`0.5.6`/`0.6.0` 的内容。
- **影响**：费用统计、消息归属校验、跨工作区导航优化、对话内 `show_ui` 等均为共享前端/后端能力，Windows 重新构建后同样具备，但用户看不到更新说明。
- **建议**：下次发 Windows 版时补齐 CHANGELOG 并同步版本号（走 `desktop/scripts/release_win.ps1 <版本号>`，脚本会同步写回三处）。

### W4. 确认已发布的 Windows 包是否包含本批桌面适配
- **依据**：本批桌面 release 提交全部是 macOS/Electron（`0.5.5`/`0.5.6`/`0.6.0`）；Windows 壳的适配改动（`backend.rs:392-394` 三个 env）随 `6c92dc7e` 入库，但**已发布的 Windows 安装包是否基于该提交之后重建，无法从仓库确认**。
- **影响**：若现有 Win 安装包早于 `6c92dc7e`，则旧包既未豁免 Host 密码、后端还监听 `0.0.0.0`。
- **建议**：确认打包流水线基于当前 HEAD；若需要，重新构建发布一次 Win 版。

---

## 二、行为变化（需知悉 / 可能需产品确认）

| # | 变化 | 依据 | 影响 |
|---|---|---|---|
| B1 | Windows 壳新增 `ASTRION_IGNORE_DOTENV=1` | `backend.rs:392`、读取点 `config/__init__.py:21,42` | 桌面后端**不再加载仓库/用户 `.env`**（与 mac 对齐）。正面：修复了 `.env` 里 `ASTRION_DATA_ROOT` 特例强制覆盖、击穿桌面数据根隔离的隐患；代价：开发形态下依赖 `.env` 的临时配置失效（生产走 `settings.json`，无影响） |
| B2 | Windows 壳新增 `WEB_SERVER_HOST=127.0.0.1` | `backend.rs:394`，默认值 `config/server.py:24`（`0.0.0.0`） | 桌面后端由「全网卡」收紧为「仅回环」，安全加固；副作用：局域网内其他设备（手机）**不能再直接访问**桌面壳内嵌服务。仓库内未见依赖该场景的实现 |
| B3 | 终端 cwd 守门在 Windows 沙箱档下收严 | `modules/terminal_manager.py:238/267`（提交 `ad5cb59a`） | 工作区**绝对路径**作为 cwd 也会被拒（原来会被 pathlib 顶掉、实际打开到区外）。本机实证 8 类输入全部 fail-closed；direct（完全访问）档不校验、行为不变 |
| B4 | 工作区切换改为「仅更新身份、延迟获取执行资源」 | `server/status/host_workspace.py`、`server/status/docker.py`（`d49a9aca`） | 平台无关改动，但 Windows 持久终端/执行环境是惰性获取，切换工作区后旧终端不再被即时更新 → 需实机回归「切换工作区 → 打开终端 → reset」 |

---

## 三、已覆盖（无需为 Windows 另改）

1. **前端桌面分支完好**：平台判定唯一入口 `static/src/utils/desktopPlatform.ts` 本批零改动；`__ASTRION_DESKTOP__`/`__ASTRION_PLATFORM__` 注入齐全；登录自动 host 登录、标签条 `enabled`、socket 会话恢复排除、桌面回环链接捕获、chrome 意图桥均保留。
2. **Host 网页密码保护不挡桌面**：豁免只认 `ASTRION_DESKTOP_VERSION`（`server/host_password.py:28-31`），Tauri 与 Electron 两侧均已注入；Tauri/Electron 的 3 个 env 已对齐；设置页密码分区被前后端双重屏蔽。
3. **CLI Bearer / 预览服务器 token / API v1 不受密码影响**：各自独立通道（`gateway_auth.py`、`preview_server.py`、`api_auth.py`）。
4. **壳依赖的控制类端点零改动**：`server/status/desktop_update.py` 整体无 diff（update/window/chrome-dispatch/quick/rundata 契约不变）。
5. **`/api/conversation-tabs` 结构未变**：仍是 `{success, tabs[], active_key}`，tab 仍含 `running` 布尔值；仅 `running` 语义由「主任务活动」改为「对话级运行态」，标签条本就只读 bool → 无需结构性适配。
6. **mac 的「原生更新准备→退出」修复在 Windows 无同构缺陷**：Windows 走 `tauri-plugin-updater` + NSIS（`installMode: passive`），机制不同，`bridge.rs:562-601` 不存在「准备未完成即计时退出」路径。
7. **mac 更新说明 `chmod 644` 修复是 Unix 专有问题**：Windows 用 .NET 写 `%TEMP%` 再 `scp`，无权限位语义。
8. **沙箱工作区边界锚定已同源覆盖 Windows**：`_build_windows_wsl_plan` 已接入 `workspace_root`（`host_sandbox_runner.py:639`），三调用方统一传 `self.project_path`；子目录 cwd 挂载错误一并修复。
9. **新增 `modules/linux_sandbox/*` 对 Windows 无副作用**：唯一模块级导入是零依赖的 `constants.py`，其余全部走 Linux 分支延迟导入；本机实测导入成功、单例为 Windows 版 `SandboxSetupManager`。
10. **WSL2 沙箱安装向导链路未被破坏**：前端 `isLinux` 分流保留，Windows 弹窗文案/步骤/按钮不变，新增字段对 Windows 全部「缺省不影响」。
11. **`file_manager/path_mixin.py` 改动不影响 Windows**：改动只针对 Linux 分支，Windows 走 `os.name=="nt"` 原路径。
12. **提示词已包含 Windows 语义更新**：明确「沙箱用 bash、完全访问用 Windows cmd.exe，需改写命令与路径」，属正向适配。

---

## 四、需实机验证（代码走查无法定论）

1. **WebView2 子框架导航是否触发 Tauri `on_navigation`**（决定 W1 中 `js=on` 卡片链接的最终表现）。
2. **WSL2 端到端**：子目录 cwd 下工作区根挂载与可写性；沙箱档拒绝「工作区内绝对路径 cwd」是否符合预期（B3）。
3. **Windows 应用内更新**：本批合并后从旧版本走一次更新（下载→安装器→自动重启），确认 `on_before_exit` 杀后端后 NSIS 不报「Error opening file for writing」（0.3.2/0.4.3 历史故障）。
4. **quick 模式 404 边界**：`/api/conversations/<id>/running-status` 新增 404（对话不存在时），新建会话/切换工作区路径下是否影响快捷窗口刷新。
5. **`/api/status` 条件化字段**：`terminals`、`conversation.current_id` 改为「仅在有活动 runtime 时返回」，确认桌面首屏无退化。
6. **工作区切换后的终端时序**（B4）。
7. **`show_ui` 运行时联动**：主题变量注入、iframe `inert`、`ResizeObserver` 高度回传、`srcdoc` 内 CSP meta。

---

## 五、Windows 侧小瑕疵（低优先级，非本批引入）

- `scripts/host_password.py` 与设置页提示写死 `python3`（`HostPasswordSettings.vue:14`），Windows 上通常应为 `python`；桌面端该提示已隐藏，影响仅限「Windows 浏览器访问自建 host 服务」场景。
- `modules/host_auth.py:134` 的 `os.chmod(0o600)` 在 Windows 不产生真实 ACL；`host_auth.py:51-57` 的 `O_NOFOLLOW` 在 Windows 退化为 0。
- `msvcrt` 跨进程文件锁（`host_auth.py:93-124`）未在 Windows 实机验证（测试目录 README 已自述）。

---

## 六、子报告索引（原始明细）

- `.astrion/sub_agent_results/agent_1_4/win_shell_parity.md` — Windows 壳本体与更新/发布链路对等性
- `.astrion/sub_agent_results/agent_2_3/frontend_desktop_gap.md` — 前端桌面分支与 show_ui 兼容性
- `.astrion/sub_agent_results/agent_3/sandbox_windows_gap.md` — 沙箱/权限/路径安全 Windows 覆盖（含实证脚本 `win_guard_probe.py`）
- `.astrion/sub_agent_results/agent_6/host_password_desktop_gap.md` — Host 密码保护 × 桌面免登录
- `.astrion/sub_agent_results/agent_7/backend_contract_desktop_gap.md` — 桌面壳依赖的后端端点契约
