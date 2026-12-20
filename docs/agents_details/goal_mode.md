# 对话级目标模式（2026-12-08 更新）

当前实现为 Rust：`backend-rust/src/goals/` 管理状态、限制和审核，`backend-rust/src/runtime/goals.rs` 连接任务生命周期，`runtime/guidance.rs` 处理安全边界通知。下文保留的 Python 路径仅对应旧实现。

## 产品行为

- 入口是输入栏快捷菜单中的目标模式。点击打开目标弹窗，填写目标，点击开始才发送真实 user 输入；草稿输入框中的内容不被当作目标，也不被清空。
- 空页首次开始沿用正常新对话创建流程，只创建一次。后续审核、压缩、重试、暂停和继续全部保持同一个 conversation_id。
- 启动／继续会将 work_mode 设为 execute；权限已为 auto_approval 或 unrestricted 则保留，其余设为 auto_approval。不临时恢复 plan 之前的 direct 权限。
- QuickDock 的目标窗口独立显示目标、状态、最近信息及控制。仅有目标时也能显示 Dock。弹窗统一复用 UiDialog / UiDialogButton / UiSwitch，仅提供可选轮数限制；活动及暂停目标可通过“修改目标”编辑，已完成或关闭的目标只读。
- 关闭目标只结束目标管理、审核及重试，不调用任务 cancel，不停止当前任务。关闭后保持已生效的工作／权限模式。
- 输入栏停止会取消当前主任务并持久暂停目标。paused 和 blocked 均可手动继续；不要求先探测阻塞已解除。普通用户消息不会把 paused/blocked 隐式改为 running。
- 进程重启不自动续跑目标；首次读取发现旧进程的活动状态时，原子校准为 paused，原因 process_restarted，清掉重试时间。前端从 bootstrap 恢复文件快照并提供继续按钮。

## 唯一权威与身份

- 唯一权威：`<工作区 data_dir>/goal_states/<conversation_id>.json`，由 `backend-rust/src/goals/state.rs` 读写；任务 goal_progress 和前端 store 都是显示投影。
- 状态：running / reviewing / retrying / paused / blocked / done / stopped（界面显示“已关闭”）。前三个是活动状态；paused/blocked 可继续。
- run_id 标识一项目标，继续保留；新目标换 run_id。task_id 标识当前接管目标的主任务，process_id 标识当前进程。revision 对所有文件更新单调递增，前端拒绝旧 revision 事件。
- 所有同路径 store 共用互斥锁；文件写入采用随机临时文件、fsync 和原子替换；旧实例不得覆盖较新的 revision。goal_version 单独标识目标编辑版本，旧文件缺字段按 0 读取，用量更新只增长 revision。
- 自动重试回调绑定 run_id + task_id + next_retry_at，并检查当前 Timer 身份。不能绑定总 revision：后台子任务的用量写入也会递增 revision，不应使唯一的重试丢失。
- 锁顺序：Runtime store／writer 锁 → 目标状态锁 → 对话数据库写入。持目标锁时不得重新获取 Runtime store 锁；费用账本锁释放后才进入目标状态锁。
- 手动压缩任务不接管目标的 task_id；自动压缩仍在原任务中续接，重注入目标规则，不能重新 start 或更换目标／对话 ID。
- 目标规则只在开始／手动继续时作为 `goal_prompt` user 消息持久追加一次；压缩提交时为活动／可继续目标恢复一次，已保留同内容规则时不重复。工具续轮、审核续发、普通消息与网络恢复均沿用已有历史，禁止每次请求临时追加再移除目标提醒，禁止因此改写冻结 system。修改目标仍通过持久 `goal_update` 通知传达。
- 主请求准备时，在同一 Runtime writer 锁内消费已接受的引导／目标修改并读取 `goal_version`，保证审核版本对应实际送达的目标；仅做版本校验不生成提醒正文。

## 受理、控制与显示

- `/api/tasks` 使用 goal_action=start|continue 与可选 goal_options={max_turns,max_tokens}。旧的 goal_mode=true 布尔启动入口被拒绝，不能恢复“下一条输入成为目标”的 armed 语义。
- 开始／继续走 Rust Runtime 的任务受理入口，维持同一对话主任务互斥、门闸及显示快照链路。状态在受理、启动 worker 前保存；受理时统一校准工作／权限模式。
- `POST /api/conversations/<id>/goal` 接收 close|pause|update 和当前 run_id；update 还需 goal、goal_version；max_turns 省略时保留，显式 null 表示不限轮数。旧 run 或编辑版本返回 409，空目标／非法轮数返回 400，终态目标不允许编辑。控制不取消主任务，通过已有任务事件流发布快照。
- bootstrap 与 running-status 都读取文件状态。前端 bootstrap 是唯一恢复入口，不新增 mounted 恢复旁路；控制响应和目标事件均受会话 session、工作区和 revision 检查。
- 暂停／阻塞时，传统后台通知和多智能体通知在消费前等待，受理层再拒绝自动通知；传统目标通知禁止降级为不带 TaskRecord 的直接执行。多智能体通知的池消费及同步任务受理处于同一 VIEW_LOCK 事务。

## 中途修改目标

- 快捷目标窗口的“修改目标”打开同一统一弹窗。保存期间禁用重复操作；轮询不覆盖草稿；请求响应及通知受对话 session 所有权约束。
- 保存保留 conversation_id、run_id、task_id、累计统计和当前授权区间基线，更新目标、轮数并解除旧 Token 限制。清空旧审核历史／无进展判定及完成摘要；未改动的重复保存不生成新通知。
- 每次有效修改生成唯一 message_id 的 role=user 通知，source/message_source=goal_update、visibility=chat、starts_work=false、is_auto_generated=true，正文包含新目标和轮数。不重建冻结 system。
- 任务运行中，通知持久写入现有 guidance 队列，在完整响应或整批工具结果之后进入历史及模型上下文。目标修改不触发“立即引导”中断；队列满或任务已在结束时拒绝保存，并回滚目标状态。
- 空闲／暂停时直接持久追加 user 通知；保存保持 paused/blocked，不自动继续。保存后立即取消由任务收尾补存通知；重启后遗留的已接受通知在下次受理时恢复一次，早于本次输入，不作为待发送草稿展示。
- 主模型请求捕获实际目标 goal_version；开始审核、审核重试和应用审核结论均核对版本。修改使旧审核作废，不会把旧响应按新目标判为完成。主模型网络恢复仍保留原 Timer 的 run/task/next_retry_at 身份。
- 目标文件和对话数据库是两个持久存储；通知写失败会回滚目标，revision 仍单调。此流程不提供跨文件崩溃原子事务保证。

## 无人工交互

- 活动目标的执行层拒绝 ask_user、submit_plan 和需要人工确认的工具；Web ask_user 批处理在创建问题前跳过，常规工具结果仍保持 tool_call 配对。
- 单次完全访问申请例外（2026-11-13）：仅在「允许自动审核通过单次完全访问请求」开启且权限为 auto_approval／unrestricted 时放行——该组合与 `resolve_approval_requirements` 的 auto_full_access 完全一致，即审核智能体单独裁决、没有人工闸；开关关闭或人工审批／只读状态仍按 `goal_interaction_denied` 拒绝。判定在 `modules/goal_policy.py::auto_review_covers_full_access`，配置读取失败按未开启处理。
- 直接 handle_tool_call 入口再次拒绝上述工具与 NEED_CONFIRMATION 中需要询问的工具。目标活动期间不能切到 ask/plan 或人工审批／只读权限。
- 正常自动审核允许；审核拒绝交还模型调整方案，不要求人工批准。智能体间 ask_master/ask_other_agent 是内部通信，不按人工交互禁用。
- 目标注入语（`server/goal_flow.py::goal_mode_prompt`）与目标审核提示词（`prompts/goal_review_agent.txt`）按同一放行条件切换措辞：允许时说明申请由审核智能体自动裁决、拒绝后不得反复申请；不允许时保持禁止。
- 目标规则同时禁止等待人工登录／回答／批准。MCP 客户端目前不支持 elicitation/create；任意外部工具内部自行打开登录网页或等待输入无法靠工具名完整识别，不能宣称已对所有第三方工具行为做静态判定。

## 故障、调度和审核

- 主模型和目标审核模型各自重试当前请求，首次加最多 9 次重试，按供应商的 `Retry-After` 等待，缺省为 10 秒。空回复或工具协议损坏用尽本轮重试次数后进入 blocked。主模型最终失败事件标记为 fatal，使 TaskRecord 以 failed 结束。普通工具错误沿用工具结果处理流程。
- 网络、连接、超时、临时限流和 HTTP 5xx：主任务退出且门闸释放后保存 retrying，后端 Timer 等待 30 / 60 / 120 / 240 / 300 秒（封顶）重新发起 goal_recovery user 消息。消息提醒核实已执行操作，避免重复副作用。
- 明确额度耗尽、认证失败、配置错误和未知错误进入 blocked，不无限自动重试。HTTP 429 仅在不含明确 quota/usage-limit 证据时视为临时限流。继续会再次执行，若条件未恢复可再次阻塞。
- 关闭或暂停取消 Timer。旧任务结束不得修改新 task_id 对应的状态。应用启动不扫描并重新安排旧 Timer。
- 审核模型失败时单独重试审核，不让主模型重复执行已完成操作。当前 `GoalFailure::from_message` 从错误文本识别 HTTP 状态和 `Retry-After`，再结合消息内容分类。主请求和目标审核均使用此路径。
- 审核输入包含原目标、近期审核与有限的实际 user/assistant/tool 证据，排除思考内容。结论是 done / continue / blocked。文本任务无工具也可以完成，不要求无关测试或把明确交给用户的视觉验收变成无限自动补做。
- `runtime/goals.rs` 根据本轮保存的审核模式准备审核员。`active` 每轮只绑定一次任务身份、执行根及远程连接，审核重试沿用该实例。`readonly` 仅使用传入的对话证据。
- 目标与工作流共用 `runtime/review_evidence.rs` 的独立只读沙箱，固定受限网络和 60 秒前台命令。主任务的 direct、写权限不会传给审核。任务取消或执行位置变化后拒绝旧实例。网页启动工作流仅传入认证审核身份，不额外授予主任务工具权限。
- 先审核是否达成，再检查可选轮数／Token 限制。在恰好达到限制时完成的目标可以 done。重复的主输出＋审核意见连续出现会因 no_progress 阻塞。

## 限制与统计

- 默认不设轮数上限；目标弹窗只提供轮数开关与数值。前端开始／继续明确传 max_tokens=null，编辑也清空旧 Token 限制；后端保留旧 API 的 max_tokens 字段以读取历史及处理已有调用。设置页只保留审核方式及审核智能体配置。
- 继续保留累计统计，但从新的 turn_baseline / token_limit_baseline 开始计算本次授权执行区间的限制。
- Token 统计来自同一对话新提交的主／子请求费用账本 total_tokens，按 request UUID 防重，不使用工作区总量差分。三个审核智能体本来不计入费用账本，因此也不计入这个目标 Token 上限。
- 限制在执行／审核边界检查，是软上限，单次模型请求和后台子任务可能使累计值超过阈值；不把它当作硬预算拦截。

## 验证

请求前缀及一次性目标规则回归见 `test/2026-12-09_目标模式缓存/README.md`；新编辑链路见 `test/2026-12-08_目标模式编辑/README.md`；旧生命周期回归见 `test/2026-10-17_目标模式重构/README.md`。自动化回归不等于真实模型缓存命中率／真实网络恢复已验收；界面视觉由用户检查，不用浏览器自动化替代。
