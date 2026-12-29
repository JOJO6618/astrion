# 主／子智能体 API 花费（完整）

> 本文由 `AGENTS.md` §22 小节**原样下沉**而来（2026-10-08 压缩 AGENTS.md 时导出，内容未改写）。
> 用途：`AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单在此查阅。
> 若与代码冲突，一律以代码为准，并回来同步本文与 `AGENTS.md`。

---

## 22) 主／子智能体 API 花费（2026-10-08）

- **范围**：总花费＝主＋每个子智能体＋思考摘要＋三个审核智能体请求（审核自 2026-11-06 起计入，见 `docs/conversation_api_costs.md`「审核智能体请求」）。按非缓存输入、缓存命中输入、输出三项计价，不单列缓存写入；缓存命中率的冷启动豁免不减免费用。原有 token 五项与 tokens/s 保持主智能体口径，目标 Token 上限保持主／子口径。摘要独立费用来源见 `docs/conversation_api_costs.md`。
- **价格与账本**由 `backend-rust/src/usage/` 管理。v4 缓存保留三项单价、上下文分档、来源和获取时间。按提供商和模型精确取价，单次总输入严格超过阈值时整笔使用最高适用档。缺单价或 usage 标记未计价。`ledger.rs` 在 `<工作区 data_dir>/api_costs/<conversation_id>.json` 原子保存请求与执行者汇总，按 UUID 防重并以十进制累加美元。Codex 周报只累计 `price.provider_id` 等于目标订阅连接 ID 的记录。回归见 `test/2026-12-14_上下文定价与订阅隔离/`。
- **子恢复**：`modules/sub_agent/usage.py` 统一归一化、保存 `token_usage.cached_input`、继承累计统计；两个恢复入口都调用。账本可修复统计文件保存前中断，压缩只清上下文、不清历史累计。
- **币种**：外观 `display_currency`＝USD/CNY，默认 USD。人民币只转换显示，不改账本；`modules/exchange_rates.py` 每 UTC 日后台更新 Frankfurter 参考汇率到 `<DATA_DIR>/exchange_rates.json`，失败保留缓存，无首次缓存不虚构汇率。费用明细浮层＋五秒面板轮询复用现有辅助请求所有权。
- **等待态**：头像 `api_request_start` 的明确等待态优先于上次工具意图及残留流式状态；响应开始或任务终结清除，停止后不重显。
- **契约与回归**：`docs/conversation_api_costs.md`；`/opt/homebrew/bin/python3.11 -B test/2026-10-08_主子费用/run_regressions.py`，临时数据、合成模型与汇率，不读真实凭证／对话，不启动服务。网络刷新、真实账单和前端视觉需实际运行验收。

明细按执行者独立显示，审核使用 `actor_id=review_agent:<key>`。价格缓存保留 `cost.tiers`，输入含缓存命中。Codex 周报禁止按模型名猜账号。

## 主回复分轮

完整最终正文后消费真人引导时，上一轮就地结算，同批引导全部可见，仅末条开启新轮。工具中的补充、即时打断、运行中通知、请求重试和压缩续接沿用原计时和速度样本。主任务结束即结算，后台通知重新唤醒、目标审核每次续轮均独立计时。同批通知只认实际触发的消息。运行时头部计时，结束后在最后一条有正文的回复下显示复制、速度和用时。持久化和事件见 `docs/conversation_api_costs.md`。回归见 `test/2026-12-29_GuidanceRounds/`。

## 工作段 tokens/s（2026-10-19）

- Chat Completions 用完整输出，从首个正文、思考或工具增量计到流结束。所有 Responses 采用 `(output_tokens − reasoning_tokens) / 正文与工具调用生成秒数`，缺推理明细或有效时长跳过、不回退。段级取 `Σ样本输出 / Σ样本耗时`，Responses 账本独立保存 `speed_sample`。
- Rust 在 `backend-rust/src/responses/timing.rs` 按原始 SSE 区间取并集，排除思考、首段等待、完成尾段和工具执行。并行工具的重叠区间只计一次。Python 对应 `utils/api_client/responses/speed.py`。
- `runtime/work_speed.rs` 共享段级计算。Agent 段结束后把速度写入锚点 user 消息，并在事务提交后通过 `token_update` 更新显示。压缩续接保留原锚点与样本。Chat 把速度随最终回复入库，使重新生成的各版本可各自恢复。通用 `duration_ms`／`ttft_ms`、计费及累计 token 继续使用完整口径。缺失的历史速度不补算。
- 完整事件边界与空样本见 `docs/conversation_api_costs.md`。Rust 与前端回归在 `test/2026-11-30_Rust工作段速度/`，Python 参考测试在 `test/2026-10-19_Responses输出速度/`。
