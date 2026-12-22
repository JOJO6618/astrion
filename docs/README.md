# docs/ 目录约定

> 建立于 2026-10-08（AGENTS.md 压缩整理时）。

## 这个目录是干什么的

`docs/` **是 git 追踪目录**（`.gitignore` 中已移除 `docs/`），里面只放两类东西：

1. **从 `AGENTS.md` 拆出来的细节文档** —— `AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单、完整命令放这里。
2. **开发文档** —— 后续新增的设计稿、契约、方案、排查记录等。

不放的东西：历史物料堆（结课论文、旧 prompt 备份、第三方 clone 等）。

## 从哪里开始

- 安装、桌面功能与日常操作见[官网用户指南](https://astrion.cyjai.com/docs.html)。
- 本仓现行 Host、CLI 和桌面版共用 Rust 后端，入口见 [Rust 后端说明](../backend-rust/README.md)与 [Electron 开发说明](../desktop-electron/README.md)。早期 Python 后端和旧壳记录可通过迁移快照 `fb0a27032` 查阅，对应文档保留当时的验证条件与日期。

## 与 AGENTS.md 的关系

- `AGENTS.md` 的「文档地图」表列出每个主题对应的细节文档与「改什么前必读」的触发条件。
- **主节号（§0–§31）与 `AGENTS.md` 保持一致**（细节文档头部注明了来源小节）。项目记忆与既有文档按号引用 `AGENTS.md`，所以编号不要重排、不要复用已废弃的号。
- 早期下沉的 17 个编号子标题只存在于细节文档（§1.5.1–1.5.5、§13.1–13.3、§14.1–14.3、§15.1–15.2、§17.1–17.4 等）；按 `§13.2` 这类子号查找时请到对应细节文档。
- **体积硬约束（2026-11-19 起）**：`AGENTS.md` 每次修改后必须统计字符数，`> 50,000` 必须把整节下沉到本目录、正文只留「不变式 + 指针」。2026-11-19 第二次压缩：64,012 → 约 46.8k 字符（以文末命令输出为准），§28 存储空间下沉为 `agents_details/storage_stats.md`。

## 目录索引

### `agents_details/` —— AGENTS.md 拆出的细节文档

| 文件 | 对应 AGENTS.md 小节 | 内容 |
|------|-------------------|------|
| `project_structure.md` | §1 | 完整目录职责、监控动画核心文件 |
| `runtime_data_paths.md` | §1.5 | 路径解析、Host 数据路径、日志轮转、数据迁移、个人指令拦截 |
| `commands.md` | §2 | Host Web、headless、CLI 与桌面端的启动和打包 |
| `testing.md` | §3 | Rust、Node、前端和 CLI 的验证入口及历史测试说明 |
| `android_release.md` | —（Docker 版本） | Android 发布联动完整步骤；随 Docker fork 维护，主仓 §8 已改为 Host 范围 |
| `permission_and_sandbox.md` | §10 / §10.7 / §10.8 | 权限模式四档、执行环境、路径授权语义、审核智能体配置、各平台沙箱实现细节与实测记录 |
| `work_mode.md` | §10.6 | 运行模式三档语义与完整实现清单 |
| `multi_agent.md` | §11 | 多智能体前端类型模型、派发链路、消息池硬约束、formatter/renderer 清单、调试约定 |
| `main_task_gate.md` | §12 | 门闸本体、token 移交链路、Socket.IO 移除后的替代机制对照 |
| `tool_loading.md` | §13 | 工具动态加载完整约束与 checklist |
| `web_extract_and_search.md` | §14 | 提取链与降级链、提取商契约、新增搜索服务商 checklist |
| `settings_and_providers.md` | §15 | 设置页分区清单、提供商 catalog 字段与协议裁决 |
| `preview_panel.md` | §16 | 预览服务器安全模型、Host 文件与代理回退、隔离细节 |
| `codegraph.md` | §17 | 代码索引安装、命令与实测踩坑 |
| `sub_agent_access.md` | §18 | 子智能体固定权限、单次完全访问、审批面板 UI 细则 |
| `display_snapshot.md` | §19 | 运行中对话显示快照契约与禁止旁路清单 |
| `linux_host_sandbox.md` | §20 | Linux 沙箱助手、身份核验、文件根、网络回收与验证证据 |
| `host_password.md` | §21 | Host 网页密码存储、认证、桌面豁免与回归 |
| `api_costs.md` | §22 | 主/子费用账本、价格捕获、币种与等待态 |
| [目标模式](agents_details/goal_mode.md) | §25 | 目标身份、编辑、暂停与续接 |
| [MCP 运行态](agents_details/mcp_runtime_scope.md) | §15、文档地图 | 会话与子智能体的 MCP 可用范围 |
| `usage_stats.md` | §26 | 用量统计页口径、派生缓存与来源归集 |
| `storage_stats.md` | §28 | 存储空间统计范围、8 类归桶、缓存刷新与两类清理 |
| `skills_search.md` | §29 | 技能只注入名称、search_skills 检索范围与评分、注册清单 |
| `cli_workflow.md` | §2 / §3 / §4 / §5（CLI 部分） | CLI 分层职责映射、运行命令、最小验证、交互约束（含压缩时丢失条目的补回记录） |

> **注意**：`cli_workflow.md` 是 2026-10-08 人工汇总新建的（不是原样下沉），用于补回 CLI 相关在压缩中丢失的条目。
>
> 没有对应细节文档的小节（§0 项目名、§4 代码修改约定、§5 风格与质量、§5.6–§5.8 三类强制规范、§6 Git 工作流、§7 安全与仓库卫生、§9 给 Agent 的硬性要求）本身是「规则」性质，全文在 `AGENTS.md`。§5.5 前端设计规范的全文在根目录 `DESIGN.md`（原 `frontend_design_style.md` 已于 2026-11-16 并入并删除）。⚠️ 但这**不等于内容与压缩前原文完全一致**——这些小节在压缩中是「要点化重写」而非逐字搬运，存在若干条目级丢失（2026-10-08 审核后已按原文补回主要项）；需要逐字原文时以压缩前的 git 历史版本为准。

### 开发契约文档（由 `AGENTS.md` 直接引用）

这几份不是从 `AGENTS.md` 拆出来的，而是**本来独立存在的开发契约文档**。因为 `AGENTS.md` 里有直接引用，为保证引用可达，从归档区保留回本目录：

| 文件 | 内容 | 被谁引用 |
|------|------|---------|
| `runtime_contract.md` | RuntimeContext 三层模型 + RuntimeService 契约 | `AGENTS.md` §1 |
| `execution_contract.md` | 公共文件／进程／终端后端、所有权与 Remote 剩余边界 | `AGENTS.md` §1、文档地图 |
| [Astrion Remote](astrion_remote.md) | Relay 部署、设备配对与远程访问 | 文档地图 |
| [桌面导航](desktop_navigation.md) / [多视图](desktop_multi_view.md) | 标签命令、布局与窗口所有权 | 文档地图 |
| [定时任务](scheduled_tasks.md) | 计划配置、触发、运行与恢复 | 文档地图 |
| [桌面更新策略](desktop_update_policy.md) / [Windows Electron](windows_electron.md) | 启动门槛、打包与更新 | 文档地图、§2 |
| [桌面内置浏览器](native_browser.md) | 浏览器作用域、资料与桌面桥 | 文档地图 |
| [电脑操作（Beta）](computer_use.md) | 应用授权、接管与预览、macOS 虚拟显示器、Windows 桌面共享与管理员窗口 | `AGENTS.md` §32 |
| [思考摘要](thinking_summaries.md) | 摘要生成、存储与显示契约 | 文档地图 |
| [项目 Git](project_git.md) | 提交和 diff 查询、自动评审 | `AGENTS.md` §23 |
| [Chat 模式](chat_mode.md) | Chat 会话与消息树 | 文档地图 |
| [对话迁移](conversation_transfer.md) | 跨工作区迁移与离线导入导出 | 文档地图 |
| [私有项目记忆](workspace_memory.md) | 快照、路径授权与项目记忆迁移 | `AGENTS.md` §1.5、文档地图 |
| [系统提示词快照](system_prompt_snapshot.md) | 冻结、旧对话迁移与压缩失效 | `AGENTS.md` §4、文档地图 |
| `git_worktree.md` | 对话工作树、执行根、主子同步、新对话预选及验证范围 | `AGENTS.md` §27、文档地图 |
| `actor_versioning.md` | 主子版本点、执行根归属、回溯预检及 HTTP 契约 | `AGENTS.md` §31、文档地图 |
| `providers_api.md` | 提供商后端 API 契约 | `AGENTS.md` §15 |
| `dynamic_tool_loading_plan.md` | 工具动态加载设计文档 | `AGENTS.md` §13 |
| `运行对话显示快照契约.md` | 运行中对话显示快照契约 | `AGENTS.md` §19 |
| `conversation_api_costs.md` | 主子智能体费用账本契约 | `AGENTS.md` §22 |
| `crosspet_integration.md` | 可选本机桌宠状态协议及生命周期 | `AGENTS.md` §24 |

### 其他开发文档

| 文件 | 内容 | 说明 |
|------|------|------|
| [macOS 桌面语音输入](macos_voice_input.md) | Apple Speech、录音归属、草稿保护和本地验收 | Agent、Chat、Asta、Quick Chat |
| [studio_design.md](studio_design.md) | Studio / Design 产品设计草案：作品类型、框选批注、版本管理与首版范围建议 | 2026-10-27 讨论归档；明确用户方向、建议与待定项，尚未实施 |
| [knowledge_open_source_research.md](knowledge_open_source_research.md) | Knowledge 开源复用调研：六个候选、源码与许可、工程难点和验证路线 | 2026-10-27；区分代码核验、官方说明与未实测项，未开始集成 |
| `coauthor_trailer.md` | Commit 共同作者尾注完整规范（格式、邮箱、多作者、自检） | 2026-10-08 新建，`AGENTS.md` §6 引用；原先该规范只存在于本地私有项目记忆，clone 后读不到 |
| `sub_agent_unification_plan.md` | 统一子智能体实施记录、轮次恢复、工具与MCP边界 | 2026-10-22 更新；含离线验证与实机验收边界 |
| `sub_agent_migration.md` | 旧多智能体主对话离线迁入普通目录 | 默认预览、备份与冲突回滚；本机217条数据已用隔离副本验证 |

## 已归档的旧文档去哪了

原 `docs/` 中未被引用的 26 个文件、以及原 `doc/` 全部 410 个文件（含 `anthropic-skills/` 第三方仓库）已于 2026-10-08 移到**未追踪**目录：

```
_experiments/docs_archive/docs/   # 原 docs/ 内容（运行时契约、设计稿、排查记录等）
_experiments/docs_archive/doc/    # 原 doc/ 内容（历史物料、旧设计稿、prompt 备份等）
```

`_experiments/` 已在 `.gitignore` 中，所以这些文档不进版本控制、也不会公开。

> 注意：`AGENTS.md` 与部分代码注释里仍有指向 `doc/xxx.md` 的引用（如 i18n 规范）。这些引用**保留原路径写法**，实际文件需加 `_experiments/docs_archive/` 前缀才能找到；指向 `docs/` 下已归档文件的旧引用同理。
