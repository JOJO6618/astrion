# 对话 API 花费统计

## 范围与价格

用量面板的「总花费」汇总主智能体、归属于该对话的每个子智能体、思考摘要及三个审核智能体（自动审核、目标审核、工作流审核）的模型请求。现有累计 token 五项仍为主智能体口径，不将子智能体、思考摘要或审核用量混入其上下文、缓存命中率或输出速度。

按每次成功响应返回的真实 `usage` 计算：

```text
USD = ((输入 - 缓存命中输入) × cost.input
       + 缓存命中输入 × cost.cache_read
       + 输出 × cost.output) / 1,000,000
```

不单列缓存写入费用。冷启动豁免只影响缓存命中率，不减免费用。输出按 API 返回的 completion/output token 口径，不重复加上其中已包含的推理 token。

价格按提供商和精确模型 ID 匹配。`backend-rust/src/usage/pricing.rs` 统一清洗 https://models.dev/api.json 返回的三项单价及 `cost.tiers`。v4 缓存有效期六小时，旧版在下一次刷新时升级。刷新失败保留已有数据，缺少所需价格时标记「未计价」。

每次请求前冻结价格。结算时只看本次 `input_tokens`（含缓存命中），在 `tier.type=context` 中选取严格小于该输入量的最大 `tier.size`。没有命中时沿用基础价。整笔请求的输入、缓存命中与输出均取同一档，账本保存实际 `price.rates` 和命中的 `price.context_over`。不按输出量或对话累计量选档，不从 `context_over_200k` 名字推断阈值，不另加 Fast 倍率。

API Key、ChatGPT 订阅与第三方套餐都按对应模型的 API 单价折算。`backend-rust/src/catalog/codex.rs` 为订阅连接指定 `modelsdev_key=openai` 查价，并用 `provider_id` 保留具体连接身份。

## Codex 周期价值

`providers/quota/weekly.rs` 使用该订阅的额度周期和已用比例。`usage/sources.rs` 只汇总 `price.provider_id` 与该连接完全相同的请求，再按请求 UUID 去重。非订阅 GPT 和身份缺失的记录不计入周报。`weekly_quota.json` v1 的当前与历史金额按原周期和采样截止时间从现存账本重新汇总，后台采样保存为 v2。缺少有效时间的旧样本不展示金额。历史请求保留入账时的金额，不按现价重算。

## 持久化与恢复

- 模型价格：`<DATA_DIR>/modelsdev_cache.json`，保存单价、数据源与获取时间；与原有模型能力同步共用。
- 对话账本：`<工作区 data_dir>/api_costs/<conversation_id>.json`。主、子共享同一文件；`actors` 按主智能体及子任务 ID 累计，`requests` 保存请求 ID、模型／提供商、当时单价、真实用量、USD 金额和登记时间。
- 用 Decimal 累计原始 USD，人民币仅显示换算。请求 UUID 防重复；同目录共享锁和原子替换保护主／子并行写入。沿用项目单后端进程约束。
- 子智能体 `stats.token_usage` 新增 `cached_input` 累计字段；每次响应即时保存统计。两个恢复入口均继承统计，并用已提交账本修复统计文件写入前中断的记录。压缩后上下文清零，不清零历史用量和费用。
- 旧对话、旧子统计没有当时价格／缓存明细，不补算。保留已有 token 基线，新增请求开始计价；无法计价的历史或请求标记「部分统计」。成功响应若不返回 `usage`，登记未计价，不伪装为零费用。

## 工作段输出速度

段级速度是 `Σ有效样本输出 token / Σ有效样本生成秒数`。工具轮、请求重试、即时打断和压缩续接沿用当前工作段。目标审核每次要求继续时，上一段结束，以本次续跑的 user 消息为新锚点。主任务正常完成、异常失败或停止时立即结算。子智能体或后台命令空闲唤醒主任务时，仅实际触发新任务的一条通知开启新段。

Agent 在完整的非空正文结束且无工具调用时消费真人引导，沿用任务 ID。上一轮的计时、速度、最终回复、引导和队列移除在同一事务提交。随后先发布上一轮结算事件，再按原顺序发布引导。同批真人引导均保留 `source=guidance`，前几条带 `guidance_lead_in=true` 和 `starts_work=false`，在两轮之间显示。仅末条带 `starts_work=true` 并从交接时刻独立计时。附件提示、自动通知和目标修改均不取得该锚点。工具批次结束后消费的引导仍属于原工作段。旧历史沿用已有标记。

Agent 将进行中计时保存在任务内，按锚点 ID 投影到用户消息事件和运行快照。服务重启后不从旧时间戳猜测活动状态。工作段结束时将 `metadata.work_timer` 与可选的 `metadata.token_speed` 同事务保存到锚点，随后发送携带消息 ID 的 `token_update`（有速度时）和 `work_timer_completed`。计时包含压缩和重试等待，速度只统计有效输出。前端保留隐藏通知开启的段落边界，工作中在回复头部计时，结束后在底部依次显示复制、速度、用时。无样本时省略速度，旧记录缺时长不补算。

Chat 将速度写入对应版本的最终 assistant 消息，回复完成后的轮询与刷新均从该版本读取。旧 Chat 记录可沿用 user 消息上的速度。

- **Chat Completions**：`backend-rust/src/chat.rs` 从首个正文、思考或工具增量计到流结束，使用包含思考的完整输出 token。
- **所有 Responses（含 Codex OAuth 与普通 API Key）**：样本输出为 API 的 `output_tokens − output_tokens_details.reasoning_tokens`，只衡量正文与工具调用生成。思考 token 明细在 usage 归一化中可选保留，明确的 `0` 有效，缺失不能视作 `0`；缺失、非法、超过总输出或没有非思考输出均跳过样本。
- **Responses 原始事件计时**：`backend-rust/src/responses/timing.rs` 在协议转换前观察 SSE。正文从首个非空 text delta 至对应 text/item done，函数调用从含工具名的 item added（或首个参数 delta）至 arguments/item done。多个区间取并集。未单独发送 done 的网关在 completed 收尾已观测的区间。无有效正时长则跳过。
- **采样与计费**：`backend-rust/src/runtime/work_speed.rs` 共用有效样本的段级计算。费用和累计 token 始终使用完整 usage。账本保留通用 `duration_ms`／`ttft_ms`，Responses 另存 `speed_sample={output_tokens,duration_ms}`，空对象表示无有效样本。缺失的历史速度不补算。
- **失败与重试**：每次模型请求独立计时。成功且未被丢弃的模型轮次进入段级样本。这里的速度按客户端收到事件的时刻计算。

Rust 模拟流回归运行 `cargo test --locked --manifest-path backend-rust/Cargo.toml --lib work_speed`。前端回归运行 `node --test test/2026-11-30_Rust工作段速度/display.test.cjs`。原 Python 参考测试位于 `test/2026-10-19_Responses输出速度/`。

## 币种和汇率

外观设置的 `display_currency` 可选 USD、CNY，默认 USD；保存到用户共享的 `personalization.json`。后端白名单与前端类型、默认、读取均注册。

汇率源为 https://api.frankfurter.dev/v1/latest?base=USD&symbols=CNY 。Frankfurter v1 提供参考汇率，工作日公布；按 UTC 日期每日首次读取在后台刷新，持久化到 `<DATA_DIR>/exchange_rates.json`，同时保存获取时间和源汇率日期。失败保留旧缓存，一小时内不反复重试；没有首次成功缓存时显示无法换算，不使用写死汇率。人民币明细显示实际采用的汇率和日期。

用量面板打开时每五秒读取既有 token-statistics 端点，更新子费用及已完成的汇率刷新；沿用辅助请求的对话 session/epoch 所有权，切对话或关闭面板停止该轮询。主请求费用同步走现有 token_update 事件。悬停金额在下方展示主＋各子明细，浮层受最大宽高限制；币种切换不改原始账本。

## 等待状态

`api_request_start` 已有事件置位 `apiRequestPending`。状态头像现在优先采用本轮明确的 API 等待态，覆盖旧工具意图、残留工具或思考字段；响应开始清除标记后恢复正常思考／工具判断，停止任务不重新出现等待提示。

正文输出期保留工作形象，但旁边不显示状态文字。正文 action 是工具意图保留的边界，正文结束后到任务终结之间也不重新显示此前工具文案；新的工具意图或 API 等待按新状态显示。人民币使用窄货币符号 `¥`，总额和各执行者明细共用同一格式，不带 `CN` 前缀。

补充回归：`node test/2026-10-08_主子费用_02/avatar_and_currency.cjs`（正文状态 8 场景、币种格式 6 场景，不启动服务）。

## 验证

```bash
/opt/homebrew/bin/python3.11 -B test/2026-10-08_主子费用/run_regressions.py
npm run build --silent 2>&1 | tail -n 5
```

回归使用临时运行目录和合成模型、用量、汇率，不读取真实对话或凭证、不启动服务。覆盖三类计费、缺失单价／usage、价格快照、多模型累计、并行写入、重复提交、子恢复、压缩、统计落盘中断修复、每日汇率及失败保留缓存、币种保存、头像等待状态，并执行现有后端冒烟。另含订阅模型按 API 单价计费、codex profile 单价注入与无单价标「未计价」。

需用户验收：工具完成后到下次响应期间显示「等待 API 响应…」；第六格及明细浮层位置／滚动；三主题和人民币切换。离线回归不等同真实提供商账单核对或网络刷新实测。

## 思考摘要请求（2026-10-29）

`modules/thinking_summary/billing.py` 复用统一价格捕获、usage 归一化与对话账本，以 `actor_id=thinking_summary`、`kind=thinking_summary` 单列费用来源。每次请求使用独立 UUID，在发起前捕获选定模型的精确价格；Chat Completions 与 Responses 摘要模型共用这一计费入口。账本目录取所属 ContextManager 的 data_dir，与该对话的主请求保持一致。

入账发生在原始请求结束／清理阶段，早于摘要长度和格式校验：摘要未用于显示、重试废弃旧摘要或停止时已拿到真实 usage，仍按真实消耗计价。成功但无 usage、已接收部分输出却未获得最终 usage 的请求标记未计价；完全未收到输出／usage 的认证或网络失败不登记为付费请求。缺少精确价格时同样未计价，不估算、不标免费；此前未记录的摘要请求不补算。

摘要费用计入总金额，明细本地化为「思考摘要 / Thinking summaries」。提交后复用完整 token_update 载荷刷新费用，只读取主模型原有累计 Token 字段，不增加主模型 Token 或 tokens/s。费用面板的定时查询及重载继续读取同一账本。`record_request(count_goal_usage=False)` 保持目标模式 Token 限制仅统计主／子请求。

本次按用户要求做语法检查与前端构建，不运行模型请求、功能回归或浏览器验证；真实提供商账单与显示效果仍需用户验收。

## 审核智能体请求（2026-11-06）

`modules/review_model_caller.py::call_review_model` 是三个审核智能体唯一的模型调用出口，统一经 `APIClient` 流式请求（Chat Completions 与 Responses 同一路径），固定思考模式、不设置推理强度。调用方在构造审核智能体时传入所属对话 ID（`auto_approval_service`、`goal_flow`、`workflow_flow`），由 `review_billing_for` 结合 terminal 的 ContextManager `data_dir` 生成账本归属；对话 ID 缺失或为 `temp_` 临时 ID 时不计费并记 warning。

- **账本身份**：`actor_id=review_agent:<agent_key>`、`kind=review_agent`、`name=<agent_key>`（`auto_approval`／`goal_review`／`workflow_review`），三个审核智能体各自独立累计；前端按 key 本地化为「自动审核／目标审核／工作流审核」，未知 key 原样显示。
- **逐轮计费**：每一轮模型请求一个独立 UUID，发起前捕获审核模型（注册表 key）的精确价格，不借主模型价格。入账口径与思考摘要一致：成功响应、或已拿到 usage／部分输出的请求入账；无 usage 记未计价；完全没有响应的认证／网络失败不登记。`record_request(count_goal_usage=False)`，不占用目标模式 Token 上限。
- **超时与重试**：无产品层请求超时（2026-11-07 取消 `timeout_seconds`，不再用 `asyncio.wait_for` 包裹）；HTTP 层与主智能体一致（`APIClient(request_timeout=300)`），流式响应连续 300s 无数据块即断流。失败按 `modules/retry_policy.py` 分类，网络/超时/429/5xx 最多尝试 5 次（固定 10s 间隔），认证、配置、额度与未知错误立即上抛；每次尝试独立入账，部分输出后失败同样记账。
- **刷新**：入账后仅当该对话正是 ContextManager 当前对话时复用 `safe_broadcast_token_update`；费用面板的定时读取兜底。
- **历史**：此前的审核请求没有 usage 记录，不补算。

回归：`python3 -B -m unittest discover -s test/2026-11-06_审核智能体计费 -p 'test_*.py'`（替身 APIClient 模块与临时账本，不依赖 httpx、不调用真实模型）。
