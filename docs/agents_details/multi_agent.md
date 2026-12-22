# 统一子智能体与协作通知（完整）

更新：2026-10-22。对应 `AGENTS.md` §11；旧文件名保留用于现有文档引用。

## 11) 单一对话与命名子实例

所有主对话共用普通 ConversationManager。创建、列表、搜索、删除、bootstrap、CLI/Gateway 和快速对话不再按对话类型分流；不写 `metadata.multi_agent_mode`，不创建或读取第二套主对话存储，不保留双类型前端缓存。

旧多智能体主对话通过 `scripts/migrate_multi_agent_conversations.py` 离线迁入主目录，操作说明见 `docs/sub_agent_migration.md`。业务代码不做双目录回退或旧子任务恢复。迁移保留主对话 ID、消息、待办和用量，不恢复旧传统子任务。

### 11.1 公开工具和身份

Rust Host 的工具定义在 `backend-rust/src/sub_agents/protocol.rs`，主分派走 `backend-rust/src/runtime/sub_agent_execution.rs`。

- 主侧：`create_sub_agent`、`send_message_to_sub_agent`、`get_sub_agent_status`、`stop_sub_agent`、`terminate_sub_agent`、`answer_sub_agent_question`。
- 子侧：`ask_master`、`ask_other_agent`、`answer_other_agent`、`get_sub_agent_status`，加内置工具白名单及允许的 MCP 映射。
- `get_sub_agent_status`是唯一查询工具：省略names返回当前主对话全部已创建实例（含idle、terminated），传入非空names按名称查询；统一返回success/results，每项found标记是否存在。主子共用签名和查询实现，删除原list_active_sub_agents。
- 模型可见的创建／查询结果不含task_id或conversation_id；两者仅保留在内部记录与前端运行视图，用于活动关联，不影响name寻址。
- 删除角色创建、角色列表、角色模型、`finish_task`、两种子智能体 sleep 等待和公开 `run_in_background` 参数。预设角色资源不再随版本打包。
- 主智能体指定 `name`，1–80 字符，去两端空白，拒绝控制字符和标签／路径分隔符；同一主对话中 casefold 唯一，终结后不复用名称。寻址参数只用 name/names；agent_id 是内部索引，task_id 只用于运行和活动记录。
- 模型由 `intelligence=same/high/medium/low` 选择；恢复时保持模型、推理配置、固定权限、工作目录及原上下文，不静默换模型。

### 11.2 轮次、暂停和恢复

- 以下实例容量约束适用于普通 Agent。Asta 直属实例总数不限，普通直属子智能体共享每对话 50 个并发名额。带 `asta_schedule` 的定时实例按归属免占并发名额，包含后续追问，完成后保留。详见 `../scheduled_tasks.md`。

- 设置→子智能体的“允许同时存在的子智能体数量”存入用户级 `personalization.json` 的 `sub_agent_max_instances`，默认 20，只接受 1 至 JSON 最大安全整数。`backend-rust/src/sub_agent_settings.rs` 负责 `GET/PUT /api/sub_agents/settings`，每次创建读取最新偏好。旧 `SUB_AGENT_MAX_ACTIVE` 环境变量入口已删除。按 `status != terminated` 计数，idle、running 及异常 failed 均占名额，terminate 释放名额且保留历史。其他对话不占当前对话名额。普通 Agent 不另设 running 数量限制，已有实例可全部唤醒。创建检查与登记在同一父对话锁内完成。存量超限只阻止新建。
- 全部子实例后台运行，创建立即返回，不阻塞主输入区，不发送子任务 `sub_agent_waiting`。
- 自然无工具回复结束本轮，保存上下文和最终回复，进入 `idle`。不需要结束工具、输出文件或交付文件；idle 不算后台运行。
- **默认保留与复用（2026-10-23）**：提示词、工具描述和源技能`agentskills/sub-agent-guide/SKILL.md`统一要求完成后保留idle，后续优先复用已有实例及其上下文。本轮完成、暂时无任务或准备最终回复都不是终结理由，不例行清理或预防性释放名额。仅在用户明确要求、经核实实例发生无法恢复且无法继续使用的错误，或严重违反明确指令且纠正后仍继续偏离时，才可终结；实际达到实例上限、已有实例无法复用且确需新建时，也可终结不再需要的空闲实例。发现正在或即将执行未经授权的破坏性操作时，立即stop_sub_agent，不必等待纠正；无法可靠继续协作时再terminate_sub_agent。普通报错、可恢复故障、理解偏差或意见分歧不构成终结理由。停止和终结不能撤销已发生的操作。这是模型使用策略，不增加执行层审批或改变生命周期。工作区运行时skill副本由系统同步，不手动维护。
- 给 idle 实例发消息沿用原上下文开启下一轮。运行中消息安全入队，在完整工具批次结束后的模型请求前追加，不能插到 assistant/tool 配对中间。
- 单轮 `timeout_seconds` 可省略，省略即不限时；后续发送消息时省略预算，新轮不限时。运行中的引导不重置当前轮预算。
- **预算到期必须接完当前模型响应、执行该响应的整批工具并完整回填真实结果，再阻止下一次模型请求。** 不截断流、不跳工具、不伪造取消结果。此规则仅针对预算，显式stop即时请求取消当前执行。
- `stop_sub_agent`取消当前执行worker，实例监督循环保持存活；流式半截响应不提交，已提交批次的缺失工具结果补写“被主智能体取消”，已完成结果保留。界面批量停止写“被用户取消”。停止后idle、end_reason=stopped并通知主，后续可继续。重复stop不打断首次取消的资源清理。
- stop持久化work_paused，保留未消费pending_work但不自动重启；新消息解除暂停后消费原排队内容。恢复时同样遵守work_paused。取消协程不撤销已发生操作，MCP外置请求不保证远端已停止。
- **界面单实例停止（2026-11-12）**：快捷面板子智能体菜单的“停止”调用`POST /api/sub_agents/<task_id>/stop`，等价于`stop_sub_agent`但来源为user（“被用户取消”）；仅running可停，idle/终态按钮置灰。停止后同样idle、保留名额，并向主智能体汇报“[子智能体 X 本轮已停止]”；无存活实例（如重启后记录仍为running）时manager直接补推同样通知，主智能体自己发起的停止不回显。与`/stop`不同，“强制关闭”仍走`/terminate`。
- `terminate_sub_agent` 是不可恢复的吸收态，优先于并发stop。真实进程中断后的未回填工具由恢复器标明结果未知，不能冒充正常预算超时或成功执行。
- 子智能体复用模型请求重试规则，暂时性连接故障（含 TLS 握手 EOF）或断流时，首次加最多 9 次重试，按供应商的 `Retry-After` 等待，缺省为 10 秒。工具调用协议损坏时整批丢弃，最多额外请求两次。空回复或只有思考时最多额外请求一次。每次沿用该轮原始输入。等待期间响应停止，重试前检查单轮预算。重试耗尽转 idle 并报告错误，只执行完整响应中的工具调用。
- idle 使用 asyncio.Event 等待；跨线程只入待处理队列和唤醒事件，消息历史由子事件循环维护。子子提问需要恢复对方时，恢复操作放线程执行，避免阻塞同一事件循环。

### 11.3 唯一持久化与共享注册表

Rust Host 用规范化的数据目录和父对话 ID 定位业务锁（`backend-rust/src/sub_agents/parent_locks.rs`）。同库的不同 `Registry` 实例、旧数据迁移和历史恢复共用这一身份。工作区与执行根仍用于归属及权限检查。Asta 派工到不同工作区时仍共用同一父对话的协作队列。

- `Execution` 按父对话保存运行句柄、模型、问答和 MCP 客户端。只在查找、登记或回收条目时持有索引锁。普通操作依次取得父对话写锁和该父的运行态锁，直到读改写结束。等待模型、问答或关闭客户端时须先释放锁。
- 名称与容量检查、登记、续发、停止及完成通知在同父保护下处理。`ParentDocument` 限定父身份，按需查询单个任务，写事务只更新目标任务及所属父状态，并校验上下文、检查点与任务的归属。全库快照只能用于跨父查询。历史恢复的非阻塞规则见 `docs/actor_versioning.md`。
- 初次建表和结构升级按库协调。首次分配编号时从已有记录初始化 `child_number`，后续在短写事务中预留，导入更大编号时由插入触发器推进。创建失败可能留下编号间隔。编号只供内部使用。
- 远程创建与断连先按连接 ID 互斥，断连枚举候选父 ID 后逐父加锁并重读。工作树变更在父锁内取得独立的工作树锁，跨父检查以持久记录和执行者租约为准。进程清理期间保持租约。禁止同时等待多个父锁。
- 关机先关闭启动入口，再快照各父运行态并逐个取消工作、回收 MCP。注册表查询不能覆盖活动实例，单个工作任务的上下文和活动追加由执行者租约和 SQLite 事务保护。旧 Python 实现保留在迁移历史中。

- 子智能体详情打开时取最近 200 条活动并定位到最新进展。用户向上滚到已加载记录顶部时，再取前 200 条并保持阅读位置；停在底部时跟随新的活动。
- Python Host 的状态在 `<工作区 data_dir>/sub_agent_runtime.json`（version=1），子上下文与活动在 `<工作区 data_dir>/sub_agent_tasks/<task_id>/`。
- Rust Host 在 `<DATA_DIR>/sub_agents.sqlite3` 保存按任务 ID 隔离的记录、上下文、统计、结果、活动，以及按主对话 ID 归属的协作队列。建档、接受引导、结束任务时同步提交上下文与注册表。活动分页保留旧日志的字节边界，完整事件追加后才对查询可见。
- Rust 的旧目录和 v1 注册表仅由迁移作业读取。迁移按主对话提交，保留原文件，通过已导入标记避免重复导入或覆盖当前记录。每条子消息单独存入 `child_message`，新工具结果与上下文头在同一事务中提交。达到压缩阈值后保留最近八条及完整工具配对，刷新冻结提示词中的项目记忆段，重新开始计算上下文 token。原工作区、任务 ID 和终结状态继续约束恢复。
- 默认工作目录：`<项目>/.astrion/sub_agent_work/agent_N[_suffix]/`；也可复用已有项目内目录。
- pending_master_messages、pending_work及work_paused持久化。恢复仅消费新格式，不读取旧 sub_agents.json；terminated 永不复活。
- 激活恢复走 `server/context/resources.py`，按明确对话合并，构造 manager 不自动发模型请求；恢复 idle 后等待新消息，已接收且未暂停的待处理消息可以继续消费。切换对话不清理其他对话的运行实例。

执行器职责拆分：task 管生命周期；cancellation 管可恢复即时取消、缺失结果补齐和来源；engine 管模型／工具批次循环；runtime 管预算、排队和 MCP；communication 管问答；model 管 API 流；history 管压缩、媒体、用量和快照；execution 管可信内置工具资源。

### 11.4 最终通知与主任务门闸

普通中间输出只写子活动记录；每轮只把最终回复作为 user 消息发送给主对话。问答是额外的明确通信，子子提问／答复也向主对话汇报。

生产者只入 `MultiAgentState.pending_master_messages`。接收端统一处理：

1. 主任务运行中，在完整工具批次后或下一次模型请求前消费，保持队列顺序。
2. 主任务空闲时，poll 预占主任务门闸，再经 RuntimeService 派发 notice；token 经 InternalDirectives 移交。
3. 主最后一轮无工具调用时，先消费已到达子消息，仍有工作则继续处理；未完成子任务由后续轮询接续。

**Pool 优先**：有子消息就处理，不等全部 running 子实例退出。ask_master 工具本身仍处 running，等待全部退出会互锁。目标模式暂停／阻塞仍遵守目标策略，不因自动子通知解除。

受理失败时恢复消息队首并释放门闸。前 N−1 条通知只能在任务成功受理、执行体认领门闸后持久化；最后一条由正常主输入链持久化。运行中逐条消费若中途写失败，只把尚未写入的尾段回队，不重发已成功前缀。不要从同一个 tool 位置反复插入多条消息而倒置顺序。

后台命令／工作流通知与子协作通知使用独立池。传输字段 `has_running_multi_agent` 现在表示命名子实例 running 或有待消费消息，不代表对话类型；idle 子实例不能延长工作计时。REST 任务事件流是唯一实时通道。

### 11.5 显示和工具结果

输入栏显示“X 个子智能体”，与容量限制同样只排除terminated；点击展开QuickDock并仅滚动其内部栈到子智能体卡片，移动端打开对应悬浮层，不弹批量停止确认框。异步定位受对话session／epoch与请求代数约束。形象的后台子智能体计数只接受running，idle或failed不触发工作状态；后台命令继续沿用自己的状态规则。

子智能体工具时间线在普通弹窗与 QuickDock 使用同一状态映射：完成、失败和取消都结束工具步骤，不挪到最终回复之后。参数只显示已知工具的对应字段（兼容旧活动记录的 `arguments`），不会展开任意参数。软停止在该轮末尾持久化可续接的说明，不额外回显主代发通知。

协作消息继续使用 `auto_message_type=multi_agent_*` 和 `metadata.visibility="chat"`。主任务运行中消费通知时保持 `starts_work=false`。主任务已经结束时，仅实际触发新任务的通知设为 `starts_work=true`，同批其他通知保持 `false`。主任务正常、失败或停止均结算本轮，子任务仍在运行仅影响对话活动状态。通知隐藏时仍保留独立工作轮次。持久化与事件使用同一 message_id，显示恢复仍走单一快照／游标链路。

- 主、子、Asta 共用 `backend-rust/src/model/tool_results.rs`。历史与执行事件保存原始结果，发给模型时按调用 ID 找回目标工具，保留子任务状态、工作范围、错误和最终答复。
- 前端主／备用路径共同委派 `toolRenderers.ts` → `subAgentResults.ts`。
- meta 只放名称、参数、权限、目录等；最终正文、问答和失败内容放 content。
- 新增工具还须同步 `core/tool_config.py` 类别、子工具系列／只读清单、动态加载注册及中英文文案。

### 11.6 MCP 与内置权限

四档固定内置权限和原生文件／命令隔离见 `sub_agent_access.md`。MCP 外置插件不套这些目录写沙箱。

每子实例独立 MCPClientManager，复用父服务配置和可见 alias，不共享活动客户端。默认 Playwright profile 加入稳定 actor_id；未显式设置 cwd 的子服务以 working_dir 为 cwd，显式配置优先。详见 `mcp_runtime_scope.md`。

### 11.7 调试和回归

复用 `modules/multi_agent/debug_logger.py::ma_debug()`。关键轮次、pending消息、门闸预占／受理失败、恢复、跨循环回答和 runtime_injected 路径写入运行态日志，禁止终端刷屏。

统一回归：`test/2026-10-22_子智能体统一/README.md`。还需按改动运行固定权限、显示快照、工作区导航、动态加载和 MCP 作用域回归。离线通过不等于真实模型、浏览器和所有原生平台验收。

### 11.8 私有项目记忆快照（2026-12-22）

Rust 本地子实例创建时从所属工作区加载 MEMORY.md，作为一条隐藏 `initial_context` 用户角色消息保存在子历史中。继续和恢复沿用原快照，不以子工作目录另建记忆。子压缩刷新记忆，摘要通过 `<conversation_summary>` 投影，清理旧系统提示词的记忆标记段。远程子实例不注入控制端记忆。默认由主智能体维护共享记忆，子将变更建议汇报给主，不改变执行权限。位置、读取边界和回归见 `docs/workspace_memory.md`。

### 11.9 Agent 对话的 Swarm 协作模式

模型菜单中，横向滑动选择推理档位，下拉 50px 后松手切换 Swarm，再次下拉退出。键盘聚焦滑杆时可用方向下键切换。圆钮外层定位，内层绕圆心回弹，纵向切换时圆心的横坐标保持不变。

为兼容已有对话，接口和存储沿用 `ultra_selected`（菜单选择）与 `ultra_effective`（实际生效状态）。主模型的 `reasoning_effort` 和子模型配置独立保存。

普通发送和运行中引导均携带点击发送时的选择。首次用户输入开启 Swarm 时，系统提示词直接包含 `prompts/main_agent/dynamic/ultra.txt`。后续仅在真实用户输入导致状态变化时，在其后追加隐藏的 user 通知，并在同一存储事务中更新 `ultra_effective`。引导在消费时逐条应用各自的快照，停止后仍在队列里的引导保留原生效状态。后台任务、子智能体通知和目标续跑沿用上次生效状态。压缩重建系统提示词时使用 `ultra_effective`。
