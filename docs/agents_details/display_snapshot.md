# 运行中对话显示快照（完整）

> 本文由 `AGENTS.md` §19 小节**原样下沉**而来（2026-10-08 压缩 AGENTS.md 时导出，内容未改写）。
> 用途：`AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单在此查阅。
> 若与代码冲突，一律以代码为准，并回来同步本文与 `AGENTS.md`。

---

## 19) 运行中对话显示快照（2026-10-08）

- **显示加载唯一入口**：`server/conversation_bootstrap.py` + `static/src/app/methods/conversation/bootstrap.ts`；契约见 `docs/运行对话显示快照契约.md`。服务端 `conversation_view/` 冻结已提交历史前缀并增量维护当前任务显示投影，同一显示事务捕获投影、主任务摘要和绝对 `next_event_idx`；前端离线构造后一次提交，再用 `attachSnapshot` 从该游标续接。有限事件 deque 只用于增量，不用于重建全部显示。
- **手机端可选传输编码**。Rust Host 在取得授权快照后才对历史正文做[增量编码](../astrion_remote.md#手机端对话与附件同步)。本地预览和历史文件不能恢复写权限、审批或任务游标。手机校验完整历史后使用该次快照的显示与绝对游标。
- **禁止恢复旁路**：不要恢复 `restoreTaskState`、从事件 0 重放、末条角色/工具猜边界、文本匹配去重、全历史扫描补工具注册、mounted/watcher 第二次恢复、对账独立写消息/归零游标或全局 task handler。新任务从 0 接收自己的新事件属于正常发送路径。
- **所有权**：导航使用 `conversation/session.ts` 的 session 身份与 epoch，空页面也推进 epoch；轮询独立使用 generation/request owner。所有异步响应、catch/finally、timer 在写状态前检查归属，不能只比较 conversation/task 字符串 ID。辅助请求复用 `auxiliaryOwnership.ts`，实时更新及交互处理完成需失效较旧同类 GET。
- **身份与生命周期**：事件和持久化共享用户 `message_id`；动作使用 task/event 身份，工具 preparing/execution/call 别名在 hydrate 一次登记。重试只重置明确动作区间。压缩提交后 rebase 显示前缀并接管新快照；检查点按用户/工作区/对话退役旧显示。前台结束但后台仍活动时保持活动状态；新任务绑定释放旧完整显示副本。
- **存储边界**：`read_conversation`（兼容名 `load_conversation`）不做迁移回写；主 Agent 系统提示词的旧字段合并只发生在恢复执行、首个模型请求构建前，采用存储事务且不改历史消息（`docs/system_prompt_snapshot.md`）；同持久化目录共享锁保护完整读合并写。锁顺序为显示锁→任务锁，不在任务锁内反向获取显示锁；持久化提交释放目录锁后再发布显示事件。仍维持单后端进程约束。
- **回归**：`test/2026-10-07_运行对话快照/`，统一入口 `python -B test/2026-10-07_运行对话快照/run_regressions.py`（需已安装项目依赖及 Node；本机验证解释器为 `/opt/homebrew/bin/python3.11`）。测试隔离运行态、不启动服务、不读真实对话。视觉由用户验收，首次历史仍全量读取，不将离线回归等同于所有卡顿消失。
- **跨对话索引（2026-10-09）**：`ui/workspace.ts` 的 `/api/tasks` 覆盖所有工作区，使用独立请求身份，不使用对话内辅助请求的导航 session；新请求撤销旧请求写入权，旧 catch/finally 不得清状态或重排定时器。切换对话不停止刷新，失败保留缓存并重试，卸载时取消请求和 timer。空闲输入被任务缓存拦截前先刷新核实；不能把网络失败当空闲。任务索引补同步后台标题，最近完成且仍为占位标题时最多继续检查 90 秒。
- **标题缓存（2026-10-09）**：实时事件、快照与补查共用 `applyConversationTitleUpdate`，由 `conversation` store 原地更新双类型列表、工作区分组、搜索与任务标题，标签栏同步。补查 `/api/conversations/<id>/metadata?workspace_id=...` 不选择后端当前对话、不重载显示；请求和重试 timer 仍服从对话 session，导航 ABA 后不得写入或续排。

## 压缩摘要投影（2026-12-22）

- 同一任务可以压缩多次。每次压缩的 `summary_id` 从排队保持到提交，成功后成为 Agent 的 `message_id` 或 Chat 的摘要归档 ID。任务内 `compression_stream` 只保存当前尝试的文本和重试状态，与主回复的 `content_blocks` 隔离。
- `compression_delta` 只传新增正文。`compression_retry` 带失败尝试序号 `attempt` 和总尝试上限 `max_attempts`，清空失败正文并显示 `attempt / (max_attempts - 1)`。第二次请求是第一次重试。停止及最终失败清除临时展示，不写入部分摘要。
- Agent 的 `compression.stream` 与任务游标在同一把锁下获取。普通状态探测不返回正文。提交后 `compression_finished` 提供最终正文，前端沿用同一行直到统一快照接管。Chat 使用 `display.state.compression`，已提交摘要从当前路径有效归档生成只读显示行。两者均不向模型历史插入临时消息。
- 回归见 `test/2026-12-22_压缩摘要展示/`、`test/2026-11-27_Rust压缩与续跑/` 和 `test/2026-11-27_RustChat深压缩/`。

## Rust 有序内容投影（2026-12-08）

`Task.content_blocks` 保存当前请求的全部 thinking/text 块及块 ID、顺序、文本、streaming 和独立摘要 revision。该投影由现有任务事件入口增量更新，在请求检查点或 stream_reset 清空，不从事件 0 重建，也不依赖 20,000 条事件环是否仍保留首个 start。旧 stream/thinking_stream 字段仅为完整投影派生的最近同类块。

Agent bootstrap 与 Chat display 使用同一块动作生成器，按原生 output index（缺失时按到达顺序）组织内容，并将工具准备动作合入对应位置。每块 ID 跨轮询和持久化保持；活动思考取实际 streaming 块，正文之后的新思考不能复用旧摘要行。停止／最终异常先保存所有有效块再结束任务，Chat 的已停止任务不再继续报告 cancel_requested。

持久消息的 display_blocks 与协议回放的 responses_output_items 分离；历史恢复、延迟摘要、正文编辑及引用清理的契约和回归见 `docs/thinking_summaries.md` 与 `test/2026-12-08_交错思考/README.md`。

## 工作区导航与轻量读取（2026-10-12）

- **桌面标签协调（v3 多视图，2026-11-14）**：后端 `modules/desktop_navigation/` 是标签唯一写者，命令和版本快照见 `docs/desktop_navigation.md`。每个标签一个独立视图，页面按自身 URL 走唯一 bootstrap，不再有「同一文档改指向其他目标」的 commit 门禁，也不另建显示恢复链；`ui/desktopView.ts` 只负责 attach（renderer 所有权）。切换对话＝发 `open`/`workspace` 命令由壳层切视图，点击本视图已显示的对话为空操作；加载失败只标记本标签。桌面 URL 保留明确 workspace_id，视图不读写 session 选中工作区；发送必须验证 attach、renderer 所有权、标签身份与可见 session、工作区、对话一致。隐藏视图降频，任务事件游标/快照对账机制不变。
- 工作区和对话是同一个导航身份。`ui/workspaceNavigation.ts` 并行准备选择、目标草稿与 bootstrap，目标准备成功后一次提交工作区、对话、输入作用域、模式与任务订阅。加载期间旧视图保留且旧 session 退役；迟到响应必须检查 session/epoch。选择写入由 `workspaceSelection.ts` 串行完成，不能取消后立即派发下一次选择写入。
- `workspaceRequestScope.ts` 在派发时为同源应用 API 捕获可见工作区，保留显式 header；query 工作区优先于 header，header 优先于 body。服务端验证对话属于该工作区，普通查询不得更改选择身份。任务创建必须从已验证的工作区构造 principal，不能依赖切换中的 Cookie。
- 首次页面进入由 `workspaceStartup.ts` 先用无显式工作区的 `/api/workspace-view` 获取认证后的真实选择，再恢复草稿和绑定路由 session。未知初始作用域不得猜为 `default`；零工作区不读取草稿，身份就绪前的输入保持在本地。这一顺序独立于完整设置/目录初始化，避免路由等待自身尚未开始的初始化。草稿读取失败须反馈并让后续页面初始化继续。工作区目录刷新只更新目录、默认项与运行计数，不能用 Cookie 的选择覆盖已提交视图；失败保留可用目录和可见身份。
- `server/context/workspace.py` 解析可信身份和路径；`data.py` 提供真实存储上下文；`resources.py` 仅装配执行实例。bootstrap、列表、草稿、Token、模式、状态、Git、终端数量等读取不得为查询而创建 WebTerminal、容器或复制技能。只读 ConversationManager 不 mkdir、迁移或修补索引；缺失/损坏索引可在内存重建。执行侧存储准备按数据目录合并。显式多智能体索引修复只写所属存储，不装配执行资源；Docker 项目列表保留旧布局发现，但完成迁移且无旧目录时只做固定路径检查，不为目录查询准备共享配置或运行环境。
- 快照捕获、绝对事件游标与显示锁→任务锁顺序保持不变。bootstrap 复用捕获的数据构造队列、待办、Token 与预览信息；有效模式共用 `modules/conversation_modes.py`，待生效模式随视图一起提交。需要恢复的子智能体由 `context/background.py` 按完整身份异步合并激活，`restore_for_activation()` 保留固定权限、原路径校验及恢复为 idle 的规则。不能用缺少 terminal 推断无后台工作，也不能让恢复阻塞完整历史显示。
- 技能准备的成功版本属于工作区，实现在 `modules/skills_sync.py`；锁内重新核对启用配置、源与目标内容版本，失败不记录成功，项目 `.agents/skills` 原地读取。运行实例并发获取合并；原路径仍有活动工作时拒绝替换实例，失败的未发布实例清理执行资源。
- 统一导航收尾只刷新一次辅助状态，currentConversationId watcher 不再额外 GET 草稿、版本及 Token。工作区列表缓存按工作区/类型/筛选保存，空列表也是有效缓存；刷新与失效都使用请求 owner。全工作区任务索引继续使用页面级归属。纯工作区切换通过轻量 workspace-view 查询最新活动主任务，复用已准备的选择和草稿进入该对话，否则提交空视图。
- **对话草稿（2026-10-23）**：按已认证用户、真实工作区与对话 ID 隔离，`/new` 每工作区另存一份。`ui/composerDrafts.ts` 绑定可见编辑器身份；`draftStorage.ts` 同步写 localStorage 后后台重试服务器保存，整页离开不使用缺 CSRF 的 beacon，也不等待远端保存才导航。文字、技能引用、富文本元数据及附件一起保存；旧 ACK 只清已提交版本，迟到 GET 不覆盖更高服务器 revision。后端 `server/composer_drafts.py` 校验明确 conversation_id（空页为 new），使用 `modules/composer_drafts.py` 的目录锁、原子替换、CAS revision 与 client/sequence 水位；空草稿仍留水位，多窗口冲突保留本地并提示。服务器暂不可达而本地副本已保存时后台重试，不反复弹网络错误；本地持久化失败必须提示。旧工作区单草稿仅迁入该工作区 `/new` 一次。
- **运行中发送（2026-10-23）**：删除提前输入 UI、自动续发与公开排队接口，主任务运行中直接提交 runtime_guidance，未接受时保留草稿。图片/视频/文件复用普通发送的 media_paths/file_paths 隐藏通知，主输入栏引导标记 media_paths_only，实时注入及历史重建都不插入多模态图片内容。整批工具回填后或无工具回复结束时消费引导；结束受理与入队共用任务锁，压缩续接在同一任务重新开放受理。停止/失败后的未消费引导及历史提前输入通过权威快照/终态事件恢复到当前对话草稿，附带媒体；recovered_ids 去重且只在草稿原子保存成功后确认移除来源，禁止自动发送下一轮。恢复超容量保留原记录。
- 新回归目录 `test/2026-10-12_工作区切换重构/`，具体命令见其 README。沿用运行快照、发送守卫、标题、子权限和费用回归。离线通过不代表所有环境的速度达标；2026-10-12 用户本机实测反馈无明显问题，跨工作区加载速度已接近同工作区切换对话。临时计时接口、请求头、包装器与插桩已移出主线，原采样日志保留为本地证据；未取得新版本量化耗时，不宣称具体提升百分比。

## `/new` 配置准备（2026-10-16）

- Agent 首次发送通过一次 `POST /api/tasks` 提交 `conversation_settings`、消息和 `first_submission_id`。工作区数据库在同一事务保存对话、首条消息和受理回执；同一编号的相同请求恢复原任务，内容冲突返回 409。启用版本备份时，序号 0 保留发送前的初始状态。
- 本地校验通过即显示用户气泡、附件及「正在发送」，并清空已提交的草稿版本。受理后复用该气泡、订阅任务并绑定原桌面标签。响应丢失时重试原请求，收到已有回执后恢复权威快照。标签绑定失败只重试视图同步。

- GET `/api/workspace-view` 只返回可信工作区身份和活动主任务，不再另行装配空页模式。进入 `/new` 明确调用 POST `/api/new-conversation/settings`，这是允许取得工作区 terminal 的准备操作，仍不得创建对话文件；真实对话仅在首消息按完整前端快照创建。
- 显式新建即使目标工作区有活动任务也保持 `/new`；普通工作区切换保留优先进入活动对话的行为，无活动对话时再准备空页。导航来源只在同工作区显式新建时传刚离开的可见对话 ID，跨区传 null。
- 配置、工作区、空页与草稿沿原导航 session 一次提交；保留空页 session，避免提交后退役使 loading/finally 无法清理。请求返回必须检查归属；失败恢复原可见身份。空页本地选择不回写共享 terminal，状态轮询不得覆盖；首消息捕获一次快照，创建与首任务使用同一份模型/思考配置。
