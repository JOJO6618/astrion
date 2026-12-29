# 项目结构（完整）

> 本文由 `AGENTS.md` §1 小节**原样下沉**而来（2026-10-08 压缩 AGENTS.md 时导出，内容未改写）。
> 用途：`AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单在此查阅。
> 若与代码冲突，一律以代码为准，并回来同步本文与 `AGENTS.md`。

---

## 1) 当前项目结构（按代码现状）

- **后端入口**
  - `backend-rust/src/main.rs` 按启动参数装配 Host Web 或 headless。Electron 默认运行包内 `astrion-headless --web`，CLI 默认探测并复用本机 Rust Gateway。
  - `start.sh` / `start.bat` 从源码启动 Rust Host Web。CLI 与 Electron 也使用 `astrion-headless`。
- **后端核心目录**：`backend-rust/src/` 实现运行时、Web 与 Gateway、任务、会话和工具。`config/`、`prompts/`、`workflows/` 与 `agentskills/` 提供可分发的产品资源。
- **模型工具结果**由 `backend-rust/src/model/tool_results.rs` 和同名目录处理。`runtime.rs` 中 `ModelConfig::complete_with_updates` 在媒体还原后、协议分流前转换模型请求副本。工具执行、存储和展示仍用原始结果。新增工具须核对回放和高密度输出，回归见 `test/2026-12-20_工具结果精简/`。
- **旧 Python 后端目录历史**（以下路径对应迁移前的源码，可查 `fb0a27032`）
  - `server/`: Flask 业务主线（chat/task/status/context 已拆分为子包：`server/chat/`、`server/status/`、`server/tasks/`、`server/context/`（用户资源/身份/个性化，原 `server/context.py` 已拆包并保留兼容 re-export）；**REST 任务轮询为唯一实时通道**——Socket.IO 已于 2026-09-11 整体移除，详见 §12.5）
  - `server/context/`（2026-10-12）：`workspace.py` 解析可信身份／工作区路径；`data.py` 与 `data_decorators.py` 提供不装配执行资源的存储访问；`resources.py` 仅创建／复用运行实例；`background.py` 聚合后台状态并合并异步激活；`modes.py`、`status_view.py`、`sub_agent_views.py` 提供对应读视图。原兼容 re-export 保留。
  - `server/runtime/`: 公共任务入口（2026-09 Gateway 化阶段二新增）：`context.py` 定义 RuntimeContext 三层模型（TrustedPrincipal/TaskParams/InternalDirectives），`service.py` 提供 RuntimeService（create_task/cancel/guidance/get_task_events）；契约见 `docs/runtime_contract.md`
  - `core/`: 终端与工具编排（`main_terminal.py`、`web_terminal.py`、`main_terminal_parts/*`；其中 `main_terminal_parts/context/` 和 `main_terminal_parts/tools_definition` 已拆分为 base + mixin 子包）
  - `modules/`: 可复用能力模块（terminal/file/memory/sub_agent/upload_security/user 等；`file_manager`、`persistent_terminal`、`terminal_ops`、`mcp_client_manager` 已拆分为子包）；`composer_drafts.py` 负责原子草稿、CAS revision 与保存水位；`server/composer_drafts.py` 负责对话身份、字段校验和恢复确认，`server/attachment_paths.py` 共用附件路径通知，`server/runtime_guidance.py` 在安全边界注入引导，`conversation_modes.py` 共用生效模式规则，`skills_revision.py`／`skills_sync.py` 负责工作区技能版本与准备。`utils/conversation_manager/preparation.py` 合并执行侧存储准备。
  - `modules/execution_plane/`（2026-11-07）：`base/files/protocols` 定义显式执行接口，`access` 选择后端，`local/resources` 复用 Host 能力并支持脱离模型／Flask装配；`files_metadata/processes/terminals/environment/integrations` 提供元数据、后台、终端、环境和插件入口，`fake*` 为内存替身。默认 MainTerminal 同样绑定 Local，已绑定后端失败不得回落控制端。当前不是生产 Remote 协议，剩余本机假设与验证范围见 `docs/execution_contract.md`。
  - `modules/git_worktree/`（2026-11-14）：对话级执行根与工作树服务；`carry` 保留暂存分层，`binding/notices/children` 管理持久绑定与安全点通知，`query/commands/paths` 处理只读查询、平台命令和路径语义。后端入口 `server/status/worktree.py`，前端 `stores/gitWorktree.ts` 与 `WorktreeMenu.vue`，契约 `docs/git_worktree.md`。
  - `config/`: 配置拆分（`api.py`, `limits.py`, `terminal.py`, `paths.py` ...），由 `config/__init__.py` 聚合并加载 `.env`
  - `utils/`: API client、日志、上下文与对话工具等公共函数（`api_client`、`tool_result_formatter`、`context_manager`、`conversation_manager` 已拆分为子包；原入口文件保留为兼容入口）
- **桌面标签导航（2026-10-23）**
  - `modules/desktop_navigation/model.py` 定义稳定标签身份、迁移和关闭选后继；`service.py` 串行处理幂等命令及版本化持久化，`server/conversation_tabs.py` 做可信工作区解析、HTTP 装配与运行态富化，不创建执行实例。
  - `static/src/stores/conversationTabs.ts` 是服务端快照投影，`desktopNavigationTransport.ts` 负责串行命令及不重叠轮询；`app/methods/ui/desktopNavigation.ts` 是主页面唯一目标协调器，复用原 bootstrap/session 与工作区导航。完整契约见 `docs/desktop_navigation.md`。
- **桌面内置浏览器验证版（macOS 2026-11-08 / Windows Electron 迁移 2026-11-13）**
  - `desktop-electron/src/browser/` 由 macOS 与 Windows 共用，按管理器、策略、用户资料、原生标签和下载/权限分工，网页为独立安全 `WebContentsView`；`preload-view.cjs` 仅向主应用内容视图暴露可信桥；`desktop-electron/src/views/` 的 ViewManager 管理主窗口内每标签一个内容视图与独立对话窗口（见 `docs/desktop_multi_view.md`）。网站资料必须位于 sessionData 内，DOM 浮层走透明叠层与输入转发；Windows 元数据根另加 `electron/`，旧 WebView2 数据不迁移。
  - `desktop-electron/src/windows/` 管理 Job guardian、WGC 调用和注册表 PATH；`desktop-electron/native/windows-helper/src/` 直接编译键盘、WGC、窗口枚举与图像模块，不依赖 Tauri。Windows 构建及数据边界见 `docs/windows_electron.md`。
  - 旧 WebView2 实现已退役。Windows Electron 通过 `native/windows-helper/` 的 Rust 命令列出 Chrome 用户资料、读取浏览记录和解析用户选择的 CSV/JSON，预览、冲突处理和提交在共享 Electron 模块内。
  - `static/src/components/browser/` 与 `stores/nativeBrowser.ts` 由 Agent / Chat、macOS / Windows 共用，通过 AppShell 挂载和 ConversationSidebar 进入。资料按用户共享，标签按稳定桌面对话标签 key 归属。边界和验证见 `docs/native_browser.md`。
  - `desktop-electron/browser-migration-extension/` 是用户主动加载的 Chrome Cookie 授权导出扩展，HTML/CSS/JS 分离，不连接网络；Windows 通过共享导入界面选择 CSV/JSON 并复用预览/提交。两平台手动 file 网址入口独立于 AI 的网页网址与密码 origin 校验。
- **前端目录**
  - [mobile/](../../mobile/README.md) 为 iOS 与 Android 的 Flutter 客户端。`lib/ui` 与 `lib/attachments` 实现手机交互，`lib/network` 和 `lib/connect` 负责连接与身份，`lib/data` 负责对话及本机快照，`lib/alerts` 与平台工程实现任务提醒。原来的 `android-remote/` 继续独立维护。
  - `mobile/artwork/app_icons/` 仅放 Asta 备用款的高清母图。`mobile/tool/sync_app_icons.py` 生成各平台资源和 Flutter 预览，保留经典款原件。`mobile/tool/export_ios.py` 从同一归档导出通用和机型裁剪开发包。
  - `static/src/`: Vue 3 + TS 前端；`app/methods/ui/workspaceNavigation.ts` 统一导航，`workspaceSelection.ts` 排序选择写入，`workspaceStartup.ts` 解析初始真实身份，`composerDrafts.ts` 绑定可见对话草稿，`draftStorage.ts` 管理本地持久化和远端重试，`message/guidance.ts` 提交运行中引导，`navigationRefresh.ts` 负责一次辅助刷新。`workspaceRequestScope.ts` 为同源API捕获派发身份，`stores/workspaceConversationCache.ts` 按工作区维护单份列表缓存及请求身份，不分对话类型。
  - `cli/src/` 使用 opentui（Zig 内核 + Yoga）与 React 19。旧 Ink 版仅保留在 Git 历史。
  - 移动布局示例与 Web Speech 诊断页位于 `test/2026-12-20_主动审核与清理/demos/`，不随产品部署。终端保留会话内 `TerminalPanel.vue` 和 REST 轮询。
  - 监控动画相关核心文件：
    - `static/src/components/chat/monitor/MonitorDirector.ts`
    - `static/src/stores/monitor.ts`
    - `static/src/components/chat/monitor/*`
- **CLI 相关文档**（本地文档，未随仓库发布）
  - `docs/cli_ui_display_spec.md`: CLI 显示层设计说明
  - `docs/cli_slash_commands_spec.md`: CLI `/` 指令设计说明
- **其他子项目/资源**
  - `modules/sub_agent/`: definitions/named定义公开接口；manager/persistence负责共享记录与恢复；task/engine/runtime管理轮次和MCP；cancellation负责即时停止、来源和取消结果补齐；communication/model/history分别负责问答、API流、压缩及用量；execution负责固定内置权限。新状态sub_agent_runtime.json，子上下文sub_agent_tasks/<task_id>/conversation.json。
  - `modules/multi_agent/`: 只保留通信状态、消息协议和日志，无角色或主对话类型。旧角色不再打包；离线迁移脚本在scripts/migrate_multi_agent_conversations.py。
  - `easyagent/`: 旧版 Node.js 子智能体实现，暂时保留但已不再使用
  - `_experiments/`: 本地实验残留与历史文档归档目录（**不纳入 git**，见 §7）
