# Dream 与 Asta 实施记录

## 依据与顺序

依据本工作树的设计审阅稿、七份专题记忆及主工作区 `Asta-Dream项目记忆` 副本。历史决定冲突时回查双方原文，以较晚的用户明确决定为准。先实现并验证 Dream，再接入 Asta。所有代码由主智能体编写，资料查证可交给只读子智能体。

## 本轮自行决定

下列条目须在确认历史未规定后记录，实施过程中持续补充。

- Dream 的“已总结了 X 天”累计统计成功交付正文实际覆盖的本机日期，空白日期计零。相同日期、补交和重复投递去重。来源为审阅稿第四节明确保留的实现细节。
- Dream 的输入快照、分组稿、最终报告持续保留，随其所属本机用户数据一起管理。来源排除只影响后续选取，既有报告不自动删除。重新纳入后按保留游标补读期间更新。此决定保留用户可回查的原文定位。
- 批次与模型对话分别落盘，首次模型调用前保存逻辑会话身份。一次性 Dream 工作者退出后保留材料和断点，不加入 Asta 的子智能体注册表。

## 实施与验收

下表区分代码接入、自动化行为和实机验收。过程记录中的“待复跑”保留当时状态，最新结论以本文最后一节和测试README为准。

| 范围 | 代码与自动化状态 | 实机或外部验证边界 |
|---|---|---|
| Dream 设置、首次回顾、来源与累计天数 | 已接入；设置HTTP与持久恢复核心通过 | Chrome首次弹窗、来源、保存与三主题两分支通过 |
| Dream 增量、整对话分组、快照与行号 | 已接入；核心回归通过 | 合成历史夹具，不使用用户正式历史 |
| Dream 两级只读工作者、模型回退与身份 | 已接入；本地HTTP、缓存字段及finish断点通过 | 真实嵌套沙箱与Dream→Asta报告读取交接通过；真实供应商未调用 |
| Dream 部分报告、补缺、断点和幂等投递 | 已接入；核心回归通过 | 缺口、游标与天数按持久文件验证 |
| 夜间空闲与先压缩后Dream | 生命周期已接入；阈值、空闲与失败节流通过 | 未经过真实过夜/睡眠唤醒验收 |
| Asta 常驻、欢迎、显式发送与真人引导 | 已接入；真实Runtime与本地模型循环通过 | 隔离Chrome完整交互及Electron源码壳页面通过 |
| Asta 派工、子任务和自用计划 | 已接入；派工、50并发、权限、恢复取消回归通过 | 任意外部程序或真实用户工程未用于验收 |
| Asta 四路压缩、归档、记忆与身份 | 已接入；并行、失败续跑、边界、出站身份通过 | 本地HTTP不等于供应商端到端；token为增量估计 |
| 前端、形象、五卡、媒体与虚拟消息 | 已接入；完整构建和组件/store行为通过 | 三主题/窄屏/媒体/五卡/长历史通过；M2约60fps短测；默认程序打开文件未实测 |
| 桌面通知与浏览器桥 | 已接入；outbox、主进程mock、取消及只读下载行为通过 | 真实Electron浏览器及原生通知show通过；正式包通知身份未测试 |
| 构建与隔离Host | 完整前端与最新后端已构建；自有8093已更新并验证认证入口 | 自有8093已更新最新二进制；真实交互证据来自脚本新建fixture；未登录正式应用 |

### 历史查证后补充的自主决定

- 只读历史核对确认空闲时长和默认夜间钟点都未定。采用空闲 10 分钟、夜间默认 03:00。时间可在 Dream 设置中修改，Asta 压缩读取同一份配置。开机不会另起倒计时。
- Dream 独立工作者并发为 8，独立于 Asta 直属子智能体 50 并发。默认分组模型继承低档，汇总继承高档。连接配置不可用依次回退低档与全局默认。
- 首次启用完成确认后，历史回顾可在下一次满足空闲条件时开始，日常批次使用统一夜间时间。
- Dream 范围包括已登记工作区与普通 Chat。Asta 自身长期对话另有四路压缩和可见原文归档。
- Asta 关闭期间，Dream 报告在本机 Asta 收件队列持久等待，重新开启后交给当时的主模型。Dream 独立启用时仍照常完成整理。

这些决定依据 DreamArchive 对第 3–5 次完整压缩、`cache/asta-design-review/对话正文.md` 和审阅稿的核查。空闲时长、默认钟点、Dream 并发、Asta 关闭时报告处理均没有用户确认过的具体实现。

### Dream 初轮验证

- 已运行五项核心回归，全部通过。覆盖整对话 40,000 字符分组、真人与机器消息投影、首次启用与重启、只打开无增量与正文改写、部分交付范围和累计日期去重。
- `npm run build` 通过，包含 TypeScript、全量样式检查、正式 Vite 构建。
- 设置 HTTP 测试通过。真实模型工具循环测试已走通本地 HTTP 请求及 `finish_task`，但其 `run_command` 启动 macOS 内部只读沙箱返回 `Operation not permitted (os error 1)`。单次完全访问复跑被目标模式门闸以 `goal_interaction_denied` 拒绝，未进入自动审核。该沙箱实跑验收保持待核实，不能写成通过。测试保留真实断言。

### 第六次压缩后续实施

- Dream 已挂载 Web 和 headless 的现有会话认证路由，生命周期启动维护循环并在停机时取消和等待工作者。
- 修正显式模型失效时错误先选默认档位的问题；显式配置失效直接回低档、再全局默认。连续无工具回复限制为 10 次，工作者续读重试预算持久化。
- 失败批次当夜不再每 10 秒重试；失败组保留，下一个到期夜间重置重试预算。关闭取消不消耗该夜资格。
- 无消息时间戳的旧导入采用持久内容更新时间回退；排除 `metadata.asta=true` 内部会话。
- 确认 Dream 需要不继承全局额外路径授权，新增共用 `configure_isolated` 固定材料沙箱入口；普通工作区命令保持原授权。macOS 固定材料模式不放行广泛临时目录。
- 正式设置修正旧轮询错误回写、离开页面 timer 泄漏、未改时间失焦状态和模型保存锁定。
- 六项 Dream 回归通过，前端构建通过。新增真实 Chat 分支改写、旧消息时间回退、夜间失败节流和 finish receipt 恢复测试，待本轮编译。
- 再次请求完全访问运行真实嵌套沙箱测试，仍被工具门闸 `goal_interaction_denied` 拒绝，未进入自动审核。没有转人工或绕过。

### Dream 只读审阅后的选择

- 采集以 SQLite 只读连接读取，不创建或迁移来源库；坏来源或坏对话记录缺口，其余来源继续。旧 Python 无时区 ISO 日期按本机时区解释，逐消息日期继续独立累计。
- `metadata.message_source` 按真人来源白名单过滤，排除压缩交接和自动工作流消息，保留真人运行中引导。
- 零成功组时由宿主生成仅列未完成范围和错误的缺口报告，不请求模型推断未读材料；游标和天数均不推进。后续有成功材料才做新的模型汇总。这是未指定分支的自主决定。
- 工作者连续无效工具调用也计入 10 次无进展预算，有效只读命令不设总轮数上限，以支持超长整对话阅读。真实鉴权/模型不可用时继续低档与全局默认回退，暂时网络失败仍用既有重试。
- 审阅建议“失效显式模型先回同档”不采纳：与已经确认的低档→全局默认顺序冲突。
- 审阅关于 stopped/failed Chat 用户输入脱离当前分支的判断，经核对 `legacy/tree.rs::begin` 不成立：其中 parent 在写 turns 前已被替换为本轮新用户消息 ID，`latest_leaf_id` 指向该用户消息；失败前的真人输入仍在当前分支。保持现有 Chat 树语义。
- 两个沙箱相关用例在外层沙箱中受限：真实内部命令执行，以及生成策略时 canonicalize 宿主默认禁读目录。真实成功断言继续保留；其他回归单独执行。独立 Chromium 缓存运行时的 ICU 资源不可读导致启动失败，页面交互验收尚未通过。

### 第七次压缩后接续

- 已读取最后 Dream 日志：13 项通过、0 失败；两个受外层沙箱影响的真实用例仍单独保留未验收。
- 共用 `enqueue_guidance` 改造后 `cargo check` 通过。
- 新增真实 HTTP 401 → 低档模型回退测试，通过；只发出两次请求，断点保留原 session，错误格式已与 `chat.rs::response_error` 对照。
- 系统 Chrome 复跑仍在启动阶段 SIGABRT，未进入页面；Playwright 日志同时记录清理进程时 EPERM。没有改变产品代码迎合此失败，没有读取正式登录凭据或申请人工交互。
- Asta 继续使用普通 Runtime 的真实 Agent conversation 持久历史、审批和工具循环；独立 SQLite Timeline 只保存真人上屏输入及显式发送内容。子审阅期间新增的 service/guidance 文件不以较早静态报告判定为不存在。

### 第八次压缩后接续：已验证范围与待完成项

- Asta 专属记忆使用 `<DATA_DIR>/asta/memory/MEMORY.md`，发送工具与命令读写同一文件。与 state、消息数据库和 inbox 分开，只将 memory/archives 纳入助手写根，避免因允许维护记忆而顺带授权覆盖运行状态。这是目录布局的自主决定。
- Timeline 使用独立递增 revision；更新同一个流式气泡保留原顺序和首次发言时间。中断的显式发送保留已显示片段并标记 interrupted，归档只收实际 sent 内容及真人输入。
- 已通过两项增量 JSON 字符串解码测试及两项 Asta Timeline/本地 HTTP 真实工具循环测试。仅此范围通过，不代表全部 Asta 完成。
- 正式 `prompts/asta/tools.json` 与运行时 BUILTINS 分别表示全套目标定义和当前已接入工具；子任务、计划、压缩、前端未完成时不宣称支持。
- 专用 Default 路径固定复用 Chat→Work 的目录函数，不把用户当前选中的默认工作区当成专用 Default。
- 已确认 dispatch 装配编译成功；最后的 ReadOnly 子档位和跨工作区恢复改动也已 cargo check 成功，仍待行为回归。
- 再次申请单次完全访问运行隔离 Dream 正式页面测试，实际工具门闸仍返回 `goal_interaction_denied`，没有进入自动审核。保留页面/两个嵌套沙箱用例未验收状态；不转人工，不修改产品来迎合外层环境。

### 第九次压缩后接续：原文纠正与已实现选择

- AstrionDispatch 回查双方原文，确认四路必须同时并行；150k 为全天空闲阈值，另有统一夜间检查。第八次助手将150k归纳成仅夜间的说法错误。接续按用户原文修正，保留现有10分钟空闲与主/直属子/派出工作区共同判定。
- 新批压缩编号在已提交索引与上个checkpoint索引最大值后递增，接续稿失败后也保留02–04旧稿，不覆盖旧归档。并行路共享同一固定批次和串行落盘锁，各路请求独立重试，已完成路恢复时不重复请求。
- Dream汇总失败时，宿主交付成功组原稿并清楚标明尚未跨组汇总；保留缺口和错误以供后续补做。坏活动checkpoint只解除失效指针，保留所有材料和已提交游标。
- Asta主任务重启使用稳定机器恢复通知续办，提醒核实中断工具结果；不重写真人原话。派工回程保存实际任务终态与本轮最终文本，避免从后续对话扫描错取报告。
- Asta计划子实例按计划ID与revision复用，occurrence receipt与真实Runtime Task身份分开。此实现还需幂等与消费行为验收。
- 压缩接续稿失败而原历史仍在实际模型窗口内时继续原历史，本任务不逐轮重复压缩。空闲失败无新活动时等下一夜再试，避免10秒轮询反复请求。
- 前端草稿保存文字、附件和稳定发送ID；网络结果不明时复用ID，卡片答复独立发送，不覆盖输入草稿。
- 已明确验证：Dream17项（另两项内部沙箱受限）、Asta52实例最多50个同时请求且等待可取消/获槽后计预算、readonly原生写拒绝、四路原实现两项真实HTTP测试、Host与计划装配cargo check。并行与全天空闲修正后需重新回归。
- 第九次接续初次cargo check再次通过。隔离Host页面可读取，当前停在免登录入口；尚未操作登录，旧隔离二进制也不能代表最新Asta。

### 第十次压缩后核对与决策

- 真并行四路和全天150k空闲压缩已通过真实HTTP barrier回归；Asta现有8项通过。硬阈值完整任务回归仍待补。
- Dream失败批次独立进入retry_batches；每夜先各补做一次，再扫描其他新对话。原快照、成功组与模型身份保留。连续汇总失败且无新成功材料不重复投递；仅推进首次交付组游标，丢失最终报告从保留组稿重建。20项可执行回归通过，两个内部沙箱用例仍受外层权限限制。
- Dream待补状态即使当夜新扫描为空或重启也保留，并向设置页投影真实待补批数；主动关闭清当前错误但保留待补材料。
- 个人计划executor延续默认sub_agent，子执行者显式指定工作区、读写档位与浏览器权限。enabled省略采用false；受托执行工具应显式true，建议卡显式false。缺省name取原指令首行80字符，覆盖时保留旧名。个人计划仍共用现有计划数据库与调度器。
- Asta正式页面、五卡、输入附件、形象设置、独立导航与设置已接入。最近头像参数缺失已修正，完整前端构建通过；真实页面/壳层交互尚未验收。
- Asta浏览器和保留回收使用稳定助手workspace/conversation身份，不使用桌面标签key；静态头像每套外观只绘制一次。
- 通知只在实际显式sent文本/媒体/文件或ask_user卡时同事务写outbox。其他卡以前一句介绍通知，避免重复。关闭助手或通知清pending，重启保留未投递消息；前台抑制系统弹窗。桌面主进程是唯一OS通知消费者，网页当前仅前台toast。相关行为测试和桌面实测仍待补。
- 计划starting断点可继续幂等入队；主计划未实际入模时为Waiting，取消未消费计划引导不停止真人主任务；子计划同run原子续发。新行为需专项回归，不以cargo check代替。
- 所有修改继续由主智能体亲写；未提交、合并、发布或重启正式应用。

## 第十一次压缩后接续：验证与实施决定

- Dream 最后 active batch 待补计数改动已复跑：20 passed。`settings_page.cjs` 最新语法通过；完整页面运行启动了隔离 Host（`test/2026-12-09_Dream/ui-run-Upx3st/host.log`，127.0.0.1:58276），但清理子进程时 `kill EPERM` 覆盖原错误。已改脚本先落盘原始异常与自有 pid/origin，再独立报告清理错误。现有权限禁止 `ps`；不能确认该测试进程是否残留。单次完全访问请求被工具入口 `goal_interaction_denied` 拒绝，未进入自动审核。禁止冒称 Chrome 页面通过；也未动正式应用。
- 最新完整前端构建通过（7.95s），其后修正更多按钮 `ellipsis`/`common.moreActions`，需最终复跑。
- Asta 首次欢迎新增测试初跑：14 passed、1 failed；失败在夹具复用同一 Runtime 再绑定 Asta（`Asta is already attached`）。已改为释放整个 Runtime 后真实重开，并补共享称呼/语言断言，待复跑。
- 形象编辑器新打开时重置 busy，保存捕获名字和外观快照；设置页卸载保护、模型选择可访问名称正在收尾。
- 材料读取复用原只读目录能力，仅增加 Asta memory/archives、Chat memory、Dream batches 四个根；普通 Agent 不放开 runtime data。媒体复用统一格式判断和 Blob 投影，使用已授权 ReadFile 能力。
- 自主实施决定：scheduler 获取唯一 owner 后，在标记旧 active runs interrupted 前，先同步撤销其持久化 Asta inbox/child pending 副作用；此步发生在 Asta flush/child activate 与 HTTP serve 前。恢复失败保留错误并阻止这些 worker 启动，不盲重跑旧 run。子计划取消按 run identity 原子清除 pending、暂停并保留实例；不 terminate。
- 自主实施决定：停止失败保持 stopping，并把 cancel_failed 原因写进运行记录，允许后续重试；不能只写 stderr，也不伪称 stopped。
- 沿用历史自主材料保留策略：排除来源影响后续选取，已有选定快照继续处理/补做，不据推测重拆或取消已有批次；此处不是逐字用户决定。

## 第十二次压缩后接续：实施决定与回归

- 计划卡测试沿用真实 CAS：enable revision2 后当前 revision3；重复当前 revision3 幂等，旧 revision2 继续409。修正后 Asta 原23项全部通过。
- 前端新建真实 Pinia + deferred HTTP 行为测试：首屏失败有界重试、旧请求作废、history/changes乱序、问答不改草稿、发送稳定ID、已接受消息不误报失败、configure代际、browser scope及逐条通知ack，共8项首次全部通过。只读下载无文件系统调用测试1项通过。
- 浏览器本地HTTP协议新增 guarded future drop/HTTP500/非法JSON取消以及成功不取消，首次两项通过；不访问用户浏览器资料或凭据。
- 修正设置页模型label、卸载后导入回写、通知 `/asta/` 及单条ack失败阻断问题。设置保存采用每store串行PATCH，避免忙时静默丢弃第二次编辑；这是正常交互细节的自主实施决定。
- 形象编辑器已有snapshot时同步初始化且不再等待刷新覆盖用户编辑；没有snapshot时禁用编辑/保存，加载失败可局部重试。保存后刷新失败保留错误，不假报关闭成功。名字与外观仍是两个真实API，未声称原子保存。
- 问答POST已成功时，后续timeline刷新失败交由轮询重试，不把已提交回答报告为失败；计划卡自动刷新成功清过期错误。
- 主计划取消改用稳定 `cancel-<run>` 内部inbox事件保存 schedule_cancel，忙时仍按引导边界消费，闲时/重启后不会丢弃该取消事实。原计划未消费则只撤销，不停止真人任务。此持久落点是自主实施决定。
- 对已入历史但receipt未关联的重复投递，以同事务的 active marker.message_id 恢复owned task；无可靠身份明确Interrupted，不盲目重跑。损坏receipt在scheduler start中分类Failed，临时不可用仍Deferred。
- 恢复策略继续在owner锁取得后、任何Asta worker启动前撤销active run，再将调度DB改Interrupted；失败阻止worker启动，active行保留供下次重试。这是明确的自主策略，不宣称用户指定了清理先后。
- 小窗口容量保护：只读历史复核没有找到200k模型具体处理决定；200k是catalog缺失时的代码兜底。保留配置150k/400k；额外以 `min(硬阈值, 模型窗口×75%)` 触发四路压缩，75%沿用Dream现有容量余量。该比例是主侧自主决定，不冒称用户确认。新增上下文计量沿上游usage + 本地增量估算，不是精确tokenizer。
- 新压缩测试首次失败4项：3项是主侧夹具用 `_` 立即drop删掉fixture，1项是legacy自定义模型固定走Chat而server仅响应Responses；已修夹具存活与双协议路由，待复跑。未把失败归咎环境。
- Dream页面脚本修正后 node --check 已通过；真实Chrome与两项嵌套沙箱验证仍保持此前具体权限阻塞状态，未重复申请已被入口拒绝的同一动作。

## 第十三次压缩后接续：卡片、派工与记忆契约

- 已用真实本地模型 SSE 和生产 Agent 工具循环验证：介绍文字先送达再发卡；介绍执行失败时保留已显示片段，后续卡片返回 `asta_introduction_not_delivered`；参数校验失败时整批不执行。按声明顺序执行，不重排调用、不回滚已发送内容，失败限制仅在本批内有效。
- 修复派工附件跨根路径：从已授权工作区或明确的内部材料根读取，按内容哈希复制至目标工作区 `.astrion/user_upload/`，派工载荷只引用目标相对路径。文件与图片均验证目标字节一致，重复同call不重派、不增附件。首次附件测试发现复制后仍标 `host_files` 会进入外部绝对路径授权链，已改为普通工作区 `files` 并通过最新专项。
- 派工真实集成覆盖：新建真实受理；重复调用；普通目标无内部数据目录广泛读取能力；关闭Asta后派出的普通任务不停止；实际final_text持久保存与稳定结果事件去重；忙时引导已消费但receipt无task_id时由task_finished补真实报告；重新打开Runtime后缺少终态证据时明确Interrupted且final_text为空，不从后来历史扫描猜结果。
- 这次恢复测试通过清除已生成的终态凭据并重新打开Runtime重现缺证据状态，忙时关联测试在同进程删除link重现写入窗口；没有把它们宣称为操作系统强杀崩溃验收。生产新任务在receipt保存task_id后才spawn，因此受理后、receipt关联前的崩溃没有已经执行完成的新任务结果。
- 记忆历史复核：七份专题与双方正文未要求任意shell参与原子CAS。设计稿第91行是“核对当前内容”的操作约定，`docs/workspace_memory.md`明确排除外部编辑器/shell/多后端的跨进程CAS保证。保留协作工具进程内串行和写前SHA检查；提示词明确替换/删除前读取最新文件并按当前内容确认序号。此细化为主侧实施决定，不扩大为任意shell写入框架。普通Chat记忆仍只有用户明确要求才改。
- 上轮最新结果已核实：Asta41项、Node16项、schedules36项、Dream20项（另两项真实嵌套沙箱未验收）、前端TypeScript/stylelint/Vite完整构建通过（7.14s）。其中包括01压缩失败后真实Agent继续原历史、同任务仅一次四路压缩、OpenCode五次回环HTTP请求头身份一致，以及真人忙时计划取消的真实后续模型请求。
- 本轮最新Asta专项47项全部通过（8.66s）；普通导航8项、引导7项、压缩23项全部通过。不同筛选范围有交叉，不把数量简单相加为独立用例总数。桌面壳七个指定JS文件/测试脚本语法检查通过。
- 最新后端二进制构建与隔离Host更新还在执行；Chrome/Electron、OS通知、三主题窄屏动画和GPU验收仍未完成。已有权限拒绝不是产品测试通过，不用旧8093进程代表最新实现。

## 第十三次接续阶段快照（历史，以下阻塞已在后续解除）

本轮可在现有权限内执行的代码收尾、专项、相关回归、构建与交付说明已完成；全部产品实机验收仍受下面的明确限制，不把它标记为全部通过。没有提交、合并、发布、修改正式配置或重启正式应用。所有生产代码与测试仍由主智能体亲写，复用low子智能体只读查证。

| 验证范围 | 最新实际结果 | 日志 |
|---|---|---|
| Asta完整专项 | 50 passed，0 failed，8.30s | `cache/asta-tests.log` |
| Dream可执行核心 | 21 passed，0 failed，0.90s；两个真实沙箱用例单独保留未验收 | `cache/dream-tests.log` |
| Pinia/Vue setup、只读下载、桌面通知模块行为 | 19 passed，0 failed | `cache/asta-node-tests.log` |
| 普通导航/引导/压缩 | 分别8/7/23项通过 | `cache/asta-navigation-regression.log`、`cache/asta-guidance-regression.log`、`cache/asta-compression-regression.log` |
| 普通与个人计划 | 36 passed，0 failed | `cache/asta-schedules-regression.log` |
| 完整前端构建 | TypeScript、stylelint、Vite通过，7.14s；此后未改前端生产源码 | `cache/asta-frontend-build.log` |
| 最新后端构建 | locked/offline通过，9.94s；包含最新提示词、卡片限制和派工附件修复 | `cache/asta-backend-build.log` |
| 壳层语法与差异格式 | 指定7个JS/测试脚本语法通过；git diff --check通过 | 本轮工具回执 |

测试范围有交集，不把表中数量简单累加。未运行全仓所有平台用例，也未调用真实供应商或使用用户凭据。

本轮末尾补齐的验收：

- `child_transport.rs`验证所选模型与低档模型都401后第三次真实HTTP请求发给全局默认，并保存实际model_key；实际Responses请求在生产压缩函数执行、上下文保存及下一次计划指令后仍携带相同prompt_cache_key。
- Dream新增低档也失效时转全局默认，原selected→low用例保留；使用相同持久session。
- `presentation.rs`从真实进程工具入口验证缺失activity拒绝、read/write/search/execute四种活动投影和非run_command进程工具拒绝。用非法timeout在spawn前退出，不冒充OS命令实跑成功。
- 新增桌面主进程模块三项行为测试：实际lease/CSRF确认、前台与独立窗口抑制、点击打开/asta、原生不支持错误、disable/quit清理及stop后迟到claim不弹。Electron API为替身，不等于操作系统弹窗验收。
- 完整并行回归发现原四路夹具按HTTP到达次序编路号导致偶发失败；已按实际末条摘要提示词识别路号，保留四路barrier和01单独失败断言。产品代码未为此调整。最新50项全通过。
- 通知夹具首次使用固定15次microtask未等待完整异步ack链，2项失败；改用事件循环自然排空后19项全通过。子上下文测试首次调用私有save方法编译失败，改为现有registry.save_context接口。均为主侧测试装配问题，未归咎外部环境。
- AstaDialogueAudit最后只读核查未发现新增已定功能代码缺口。此前memory/shell CAS推论已按原话与正式文档排除；派工缺link窗口已用真实任务报告测试核实；此结论属于静态核查结果，不替代运行时验收。

隔离服务：对自有`dream-isolated-host`发送Ctrl-C后旧服务仍响应；重置该自有终端，实测8093连接失败确认端口释放，再以原独立config/data/project启动最新binary。当前 `http://127.0.0.1:8093/api/csrf-token` 返回200，`/asta`与`/settings/dream`按认证返回302。没有登录，302不算功能页面验收。原URL不追加版本参数。后端日志为`cache/dream-host/server.log`。

剩余实机验收的具体硬限制：

1. 两个Dream真实嵌套沙箱用例此前分别遇到`sandbox-exec`执行`Operation not permitted (os error 1)`及默认禁读路径canonicalize被拒绝。成功断言保留，不改策略绕过。
2. 隔离Chrome测试此前启动阶段SIGABRT/ICU资源不可读，清理子进程还出现kill EPERM。单次完全访问申请实际在工具入口以`goal_interaction_denied`拒绝，未进入自动审核。本轮未再次申请或换通道绕过。
3. 内置浏览器当前停在隔离Host登录页；目标模式禁止登录/人工交互，因此未登录继续点页面。Electron实机、OS通知、三主题窄屏、媒体打开、页头滚动与形象动画/GPU也没有可宣称通过的实机证据。Node模块测试和HTTP协议测试明确保留其边界。

继续实机验收需要允许Chrome及嵌套沙箱正常启动、并可在独立fixture内完成认证的执行环境；本轮不转人工确认、不动正式应用。上述是验证阻塞，不是把已知失败隐瞒为任务完成。


## 第十四次接续：真实页面、桌面和最终核验（当前最新）

用户关闭目标模式并明确要求申请单次完全访问后，具体测试命令已实际获准。旧`goal_interaction_denied`不再是当前阻塞。所有生产/测试代码仍由主侧亲写，low子只读补查；没有提交、合并、发布或修改/重启正式应用。

### 实机发现的产品缺陷与最终修正

1. `actor/poses.ts`迁为模块时漏导入`ASTA_SHADERS`，`@ts-nocheck`使构建未捕获运行期异常；设置页静态导入AstaActor，连Dream设置也变空白。补真实import后两页恢复。
2. 长历史真实页面中，Asta的`height:100%`没有确定父高度，整页撑开，输入栏落到视口外。弹层点击产生document scroll，菜单立即关闭。改用正式`--app-viewport`约束独立页；同时空changes轮询不重复follow，composer用独立watch源避免相同snapshot触发测量。最初只修改poll未解决全部现象；事件诊断与整页截图确认高度才是菜单关闭的主因。没有改公共UiPopover或给测试强制点击。
3. Asta此前复用Chat上传/显示端点，但Agent验证/模型读取的媒体根是主data，真实附件POST返回400。新增`/api/asta/media`上传/下载，复用现有格式检查、锁、安全blob与index处理，根目录明确传Agent data。Asta图片50MB、视频100MB；Chat原25MB图片限制及GC路径不变。收发、草稿与灯箱统一此端点，不复制或授权整个Chat数据根。
4. 持久化Asta标签的browser_scope从Pinia读出来是Vue Proxy，直接过Electron IPC出现`An object could not be cloned`。作用域边界只返回由原始字段组成的普通对象，保留原身份语义。新增真实reactive→structuredClone回归，实际原生WebContentsView导航随后通过。

正文衬线字体已与`_global.scss`及普通对话规范核对，沿用正式设计。三主题早期截图只写缓存/DOM属性会被后端个人偏好覆盖，是夹具问题；改为真实保存API，刷新后同时校验html/body主题和实际背景。登录会轮换CSRF，测试改用登录后的新token。模型下拉严格定位限定到当前具名dialog，避免退出过渡期DOM造成误报。

### 当前已验证结果

| 范围 | 实际结果与证据 |
|---|---|
| Dream完整专项 | 24 passed，0 failed，1.28s；`cache/dream-full-access-tests.log` |
| Asta专项 | 50 passed，0 failed，8.24s；`cache/asta-tests.log` |
| 普通Chat相关回归 | 35 passed，0 failed，1.35s；`cache/asta-chat-regression.log` |
| Pinia/Vue setup/下载/通知行为 | 20 passed，0 failed；`cache/asta-node-tests.log` |
| 相关导航/引导/压缩/计划 | 既有8/7/23/36项通过；筛选交叉，不相加 |
| 最新正式构建 | Rust locked/offline通过34.41s；TypeScript/stylelint/Vite通过7.61s |
| Dream真实Chrome | `test/2026-12-09_Dream/ui-run-ITzKP1/`和`ui-run-MUQFnd/`：跳过历史/回顾14天，两套fixture、三主题实际保存 |
| Asta真实Chrome | `test/2026-12-09_Asta/ui-run-x8c3lo/`：欢迎、问答、草稿、收发媒体、五卡、改名外观、刷新、三主题、窄屏、240条历史、停止关闭重开通过 |
| Electron源码壳 | `test/2026-12-09_Asta/electron-run-0gEnD7/`：Asta标签、稳定browser_scope、正文链接实际进入原生浏览器，本地网页真实加载；后台outbox到原生Notification观察到show |
| 动画/局部页头采样 | M2/ANGLE Metal真实WebGL2，4.0015秒240次draw≈59.98fps，median16.7ms/P95 18.4ms；形象156×100.09；页头320×36对应1280×144（每维1/4）；按键轻戳前后像素不同 |

Asta页面测试已实际操作avatar/ask_user/settings/conversation/schedule五卡，计划卡启用原ID并检查后端持久状态，目标设置/对话页面真实挂载。媒体实际解码、视频播放、灯箱Esc关闭，草稿一图/一视频/一文件刷新保持及发出清空。长历史实际before HTTP分页，prepend后scrollTop=2616，采样挂载16行。菜单跨两次空轮询保持打开。stop不关闭Asta，关闭再开同一对话且不重复欢迎。

新增Dream→Asta交接测试使用真实deliver/inbox、Asta run循环和生产Agent：关闭时不消费，重开后run_command在沙箱内cat读取已授权报告内容，再显式发一条回复，相同delivery重投不重发。第一次测试超时的实际原因是主侧夹具漏调用`configure_host_processes`，run_command根本不在该夹具工具菜单；补齐正式Host装配后24项全过。未为此修改产品逻辑或弱化成功断言。

测试脚本遇到的其他装配问题如新建对话未传完整settings、菜单role实际为option、虚拟行尚未通过changes同步/尚未挂载、Electron求值环境不支持动态import、模型fixture误解析favicon GET等均已修正。修正以真实状态/观测为依据，不将错误归咎用户环境。

### 自主决定与实际边界

- 媒体端点复用格式与存储实现，但显式接收Asta的Agent数据根；Asta媒体不进入Chat GC。这是为落实既定收发附件行为所需的接入决定。
- 只有实际timeline revision变化才自动跟随；用户正在阅读旧记录时维持既有pinned语义。固定高度取正式视口变量，含既有桌面分离窗口补偿。
- Electron测试使用独立HOME/userData/data/config/project与开发运行时，不启动正式包更新。原生show确实观察到；正式Astrion.app通知权限/身份与真实OS点击尚未验收，不能用开发身份冒充。脚本退出只清理自己拥有的Host/壳，不声明正式应用退出流程已测。
- 短时约60fps不代表全部设备或所有活动姿态的GPU占用率；没有实际默认程序打开文件、真实过夜/睡眠唤醒、多平台或真实供应商端到端结论。图片和截图为主侧诊断/复核，不代替用户视觉认可。
- Dream8路并发、夜间先压缩再Dream的组合时序及本体/子权限跨根组合尚没有独立端到端用例；已有对应生产结构与各部分专项，不把静态查证升级成新实测。后续可在常规持续回归中补足，不以此宣称覆盖所有组合。

隔离预览仍使用原地址`http://127.0.0.1:8093`，无版本query。已重置任务自有终端、确认旧端口释放，再启动当前构建的binary与最新静态资源；认证入口检查与正式功能验收分开记账。正式应用未被重启。


## 用户追加交付：本地测试.App（2026-12-09）

用户明确要求“构建一个测试版.App和启动指令”。按既有测试包约定，交给用户自行启动的命令沿用现有正式数据根与默认Electron资料，要求先⌘Q退出正式版；主侧自动冒烟仍使用独立临时资料、合成模型和工作区。

- 产物：`desktop-electron/dist/asta-dream-test/mac-arm64/Astrion.app`，arm64约316MB，版本沿用工作树0.99.10。
- 构建编号：`f2eea291-6603-4619-86b4-e0b10514d205`。Release构建2m04s、干净前端7.40s，原生Quick组件随包打入，`--publish never`，本地ad-hoc签名严格验证通过。
- 155个前端文件名称与哈希全部匹配当前干净构建；Asta相关壳层源码匹配，内嵌后端与Release构建一致。codesign会改变Mach-O签名及`__LINKEDIT`映射容量；校验仅在临时副本移除签名并归一该签名容量字段，交付App原签名不修改且另行严格验证。
- 已直接启动这个App本体，使用其包内Release后端与静态资源（没有源码覆盖），Asta页面、稳定标签/浏览器作用域、真实原生WebContentsView与系统通知show均通过。证据：`test/2026-12-09_Asta/electron-run-JNmjW3/`，日志`cache/asta-dream-packaged-smoke.log`。这是本地签名测试包的结果，不宣称已发布/已安装正式包的全部用户状态均被覆盖。
- 启动脚本、说明、构建回执在`output/asta-dream-test/`。默认数据根已只读核对为`~/.astrion/astrion-desktop`。没有退出、替换或重启用户正式版。


## 第十六次接续：用户试用修正、新卡片和修正版App（当前最新）

本轮用户要求查空结束误报、输入栏复用正式样式、删除Asta独立停止、修追底与底部消失区域、补真正流式气泡；随后明确要求全部测试后构建并交启动指令，并追加直接接入其新卡片稿 `_experiments/2026-12-09_Asta卡片demo/asta-cards.html`。已保持原工作树，主侧亲写全部生产/测试代码，low子只读审阅。没有提交、合并、发布、安装、改正式配置或结束用户旧App。

### 真实记录与修复

- 只读检查真实Asta SQLite：欢迎与“先做简单设置”两轮各有文字和卡片，send工具均success:true、timeline均sent；随后state记录EMPTY_REPLY。metadata含responses_output_items，实际协议为Responses。没有保存上游原始空终止dump，不冒称看到完整上游SSE。
- Asta专属空final语义只接受正常解码完成、唯一错误EMPTY_REPLY且最近原始提交工具批含成功send、无失败结果。确认按assistant.tool_calls/call_id匹配，不依赖会被剥除的tool.name。显式批次确认存为asta_sent_batch，避免媒体/浏览器截图user投影误打断确认；真实guidance消费/新notice/压缩/无工具的新轮会使确认失效。after_step引导在当前轮结束后消费属于原设置语义，不把尚未交给模型的排队输入当作已回答；immediate中断会先清确认再消费。
- Responses此前arguments.delta只缓存到done，Asta既有部分JSON解析链拿不到增量。新增展示专用ToolCallPreview：parser累计原始参数＋call ID，model透传给Asta SendStream；不进入Assistant正式参数拼装。done仍走原sanitize/正式执行。双协议暂停done前的真实HTTP测试核对两条交错气泡、稳定ID、准确全文、断流interrupted。
- 输入栏真正复用stadium外框/输入字体/按钮/send-icon，R18/padding10、32/R8按钮、15/23 Iowan；grid探针测真实compact列宽，换行/删短/改宽度重测，snapshot/running不重测。删除原自绘壳、running四列、stop按钮与字体污染。
- Asta独立stop路由/public方法已删除。关闭stop_owned仍取消main、直属子、browser资源；跨工作区/子/定时任务stop不删除。普通任务结束不再触碰Asta.close_streams。
- 追底用公共createElementScrollFollow和唯一pinned锁；内容增长不脱锁，用户上滚脱锁/回底重锁；footer RO实测占位，输入增高贴底推末条或保留历史位置。滚动视口下沿等于输入框下沿，无底部mask、无footer渐隐、无输入上方模糊。
- 用户新卡片已接入AstaCard.vue/AstaCardIcon.vue/cards.scss，生产真实接口不替换成demo toast。R20/padding10、380px/86%、气泡同色、无边框阴影、内部R10/40px行、48px槽、三主题hover层次；形象按正式156:100渲染中的本体缩到40px，保留用户外观。计划卡保留CAS与真实enabled/next_at，conversation使用真实最新task_status，选项竖排并显示已答勾。完整问题在此前文字发送，卡片只显选项、aria保留question。
- 回答API补card_message：返回用户回答＋更新后的原卡片行，store立即merge两条。原测试曾mock成错误的“message就是已选卡片”，已改为真实响应；changes失败也即时保留勾与禁用，不清用户草稿。

### 最终验证和构建身份

| 范围 | 实际结果 | 日志/证据 |
|---|---|---|
| Asta专项 | 57 passed，0 failed，12.64s | cache/asta-final-complete.log |
| Dream专项 | 24 passed，0 failed，1.40s | cache/dream-final-tests.log |
| Pinia/Vue/公共滚动/下载/通知模块 | 41 passed，0 failed | cache/asta-card-answer-node-final.log |
| Chat/Responses/retry相关 | 分别56/21/16项通过，筛选重叠 | cache/asta-chat-python312.log、asta-responses-regression.log、asta-retry-regression.log |
| 正式前端 | TS/stylelint/Vite通过9.06s | cache/asta-final-frontend.log |
| 最终Release | locked/offline真实return0，3m13s | cache/asta-release-final.log |
| Responses完整Chrome | 新卡片三主题、慢流、追底、输入、附件、五卡、分页、关闭重开通过 | test/2026-12-09_Asta/ui-run-fhuk19/ |
| Chat完整Chrome | 同套功能通过 | test/2026-12-09_Asta/ui-run-xU0MMa/ |
| 最终App本体 | 包内Release/静态资源，独立资料启动、慢流发送/正常空final/R18/无stop/锁定/原生浏览器及通知show通过 | test/2026-12-09_Asta/electron-run-aozOiw/；cache/asta-revised-packaged-smoke.log |

最终App：`desktop-electron/dist/asta-dream-test-revised/mac-arm64/Astrion.app`；工作树版本0.99.10，arm64；buildId **cdad13fc-c77b-4164-9063-725997e72851**。包内后端SHA256 **8963b29e46afdf3ff431977deff27f63c9d81bedd1a21ccb7cfbabb9c0b1263f**；源Release签名前SHA256 f409f46b1a0f5642762f89fb544159b68dd29c73ada3184898d6999f08fa55d7。155个前端文件全哈希、指定壳源码与Release后端比对通过，本地ad-hoc签名strict/deep验证通过。回执 `output/asta-dream-test/build-receipt.json`。

用户脚本同路径更新为revised包，沿用正式data与默认Electron profile。用户须先⌘Q退出正式版和旧测试版；主侧没有自行停止它们。自动冒烟只用独立HOME/profile/data/config/project和合成模型，未运行该用户脚本。

### 本轮测试装配/构建失误与处理

- 首次Release后台命令仍给120秒，实际超时被kill；后台通知no_output未显示失败，随后打包曾误用旧后端。主侧通过收集run状态、缺Finished行、源文件时间/SHA发现，并向用户纠正。该中间包未交付/未供用户启动；最终900秒时限真实完成Release，最后小改再增量构建3m13s，重新打包签名和本体冒烟。不能只凭后台完成通知宣称build成功。
- legacy Python回归用系统3.9无法解析Z后缀；一次审批请求填不存在的/opt/homebrew/bin/python3被自动审核拒绝。已只读探测实际python3.12版本，使用该路径和新日志运行，Chat56过。原失败日志保留。没有改产品时间戳迁就旧解释器。
- billing旧夹具8秒等终态且假定普通502立即失败，落后于普通任务也10秒重试的既有契约。改夹具为不可重试失败、断流后最终失败、Retry-After:0的502→成功、缺usage成功，保留失败尝试不记账，retry16过；产品退避不变。
- 50并发测试一次创建52个，不能保证child-51是等待者；停止active后permit释放，而旧HTTP handler仍计数，max会到51。现先等前50实到，再创建两个并确认waiting_for_slot后停止child-51，最终完整57过。没有改生产50槽位。
- Chrome夹具辅助请求可能走Chat且浏览器会发GET，不能统一按Responses body.input或JSON解析GET；已按实际endpoint识别并让GET404。边框初始450ms过渡与footer RO提交必须等真实布局稳定；不改生产样式迁就同步采样。卡片截图居中防被overlay输入栏遮挡。

原更大组合边界仍如实保留：Dream8路实际并行/不占Asta50槽位、夜间先压缩后Dream完整顺序、Dream专用600秒门槛、Asta本体/子跨根权限组合尚未各有独立端到端用例。本轮完成当前反馈与修正版交付，不扩称所有组合或真实供应商、真实过夜/睡眠唤醒、多平台验收。视觉已由主侧截图复核，不等于用户最终认可。


## 用户再次试用调整：取消顶部模糊、滚动条对齐、正常对话锁定（当前最新）

用户明确要求本轮“改完不要测试，直接构建我来看”。本轮没有运行测试、没有启动Chrome或App验收，不沿用上一版通过记录来声称新改动已实测。

- AstaShell移除headerEdge导入、采样canvas和装配/清理，样式删除顶部模糊覆盖层。形象和名字本身保留。
- 新 `conversationScrollFollow.ts` 提取ChatArea原有锁定证据判定、单向追底目标与200ms easeOutCubic回锁计算；ChatArea同位置改为调用这些共享函数，保留原有阈值、程序标记、布局排除与扩展块/快捷导航专属流程。Asta不再使用思考块的createElementScrollFollow，改为使用共享正常判定的完整输入/滚动适配器，包含wheel、touch、keyboard、scrollbar、程序写入140ms排除与布局尺寸排除，不能只改一个距离数值。
- scroller实测offsetWidth-clientWidth写--asta-scrollbar-width；flow宽度补回gutter后再按同一820px上限计算居中，窄屏同样使用实际横向空间，解决消息列相对输入栏偏左。
- 前端正式构建通过（自带TS/stylelint，Vite7.28s），随后目录包和ad-hoc签名实际return0，总构建29.17s。未运行任何功能/视觉测试。
- 新App `desktop-electron/dist/asta-dream-test-scroll/mac-arm64/Astrion.app`，版本0.99.10/arm64，buildId **2fc04711-8488-4a89-bb0e-e593e09b4e27**。复用未改动的上一版Release后端，包内后端SHA256仍8963b29e46afdf3ff431977deff27f63c9d81bedd1a21ccb7cfbabb9c0b1263f。
- 同一用户启动脚本已更新指向scroll包，沿用正式数据/default profile。旧App目录不覆盖，未结束用户进程。回执显式testsRun:false/appSmokeRun:false。说明同步为本次未验收版本。
- 构建日志 `cache/asta-scroll-frontend-build.log`、`cache/asta-scroll-app-build.log`、`cache/asta-scroll-sign.log`。旧UI自动化中的页头canvas断言属于上一版，需要用户以后允许测试时再同步；本轮未修改或执行测试。

## 形象双位置（2026-12-09）

- `AstaShell.vue` 把活动行＋形象移出页头为 `.asta-person`，`actorDock.ts` 写 `data-actor-place=top|dock`：对话页宽≥720、高≥640 且内置浏览器未展开时停在输入栏右端上方，形象 234×150（原尺寸放大 50%）；否则回页头居中 156×100。离开门槛 690/610 防抖。切换用 FLIP 平滑滑动，首次挂载与减少动态偏好直接就位。
- 底部 `.asta-dock-spacer` 随停靠增高，滚动跟随照常贴底，最新消息落在形象上方；页头留白同步折叠，阅读中由 `updateListGeometry` 补偿 scrollTop。停靠形象背后有静态径向淡底。名字按钮 `hidden`，点击进形象设置的处理保留。渲染器改按布局尺寸分配画布，滑动中不逐帧重建。
- 验证：`test/2026-12-09_Asta_形象位置/`（判定单测＋`ui_page.cjs` 中真实页面几何、双向滑动采样、贴底、阅读行 ±1px、多行输入）；`ui-run-RLotu4/`。整套 `ui_page.cjs` 之后停在既有的 Iowan 字体断言（与 DESIGN.md 系统无衬线规定不符，改动前 `ui-run-4ZXATw` 已同样失败）；`ASTRION_TEST_ACTIVITY=1` 通过；前端 node 测试 44/44。GPU 占用未实测。
