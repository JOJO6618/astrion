# 思考内容摘要

Rust Host 的普通 Agent 与 Chat 使用同一模型流适配。Chat Completions 的思考文本进入实时事件和历史显示。Responses 原生摘要沿用独立显示文件，模型连接范围内的加密推理仍只用于协议回放。开启且指定可用专用模型时，普通 Chat Completions 的辅助摘要与正文并行执行，并在任务终态前收尾。它使用独立的 `thinking_summary` 账本条目和实际用量。

2026-10-29 实现；初次按用户要求仅做语法检查，随后已按用户补充要求完成前端构建。实际效果、提供商请求和视觉由用户验收。

## 同一响应内的交错内容块（2026-12-08）

Rust Agent 与 Chat 共用 `runtime/thinking.rs::ThinkingStream`。一条响应可多次交替产生思考和正文，正文出现只结束当前思考块，后续思考创建独立块。极简显示自然分成“摘要 → 正文 → 新摘要”，普通与堆叠显示使用相同动作顺序，不按模型名称开关。

- start/chunk/end 事件携带 `response_message_id` 和稳定 `block_id`，start 额外携带 `block_order`；思考 generation 使用本块 ID。摘要按 response＋block＋generation＋递增 revision 更新，晚到的旧摘要只更新所属旧块，不创建新摘要行，也不抢当前流式状态。
- Responses 适配器在内部 `_content_block` 传递原生 item ID 和 output index，支持晚到旧小节与 provider 顺序。工具准备事件携带同一顺序信息；缺少原生身份的 Chat Completions 按连续类型变化分块。
- `model.rs` 将 Responses 的原生小节原文传给 `ThinkingStream::push_native`。每个思考块从首行开始，同块后续小节以两个换行分隔。完整回复和中断回复在聚合 `reasoning_content` 时补齐原生块间分隔，普通文本增量保持原样。手机兼容旧历史中的前导空行，显示时按 `mobile/DESIGN.md` 排版。
- assistant 历史新增 `display_blocks`，保存每块的 ID、type、content 和 order；`content`、`reasoning_content` 仍为按块顺序拼接的兼容字段。旧历史没有块信息时沿用“思考在前、正文在后”的恢复方式，无法凭聚合文本还原过去已经丢失的交错边界。
- 当前 attempt 的完整投影位于 `Task.content_blocks`，不依赖有界事件环。bootstrap 和 Chat 轮询恢复全部有序块及稳定身份；停止或最终异常保存所有已收到的有效块，重试只清当前 attempt。半截工具调用与未完成的 opaque 协议项不作为成功结果保存。
- 摘要文件保留 version 1，新增 `responses[response].blocks[generation]`，每块独立保存摘要序列与 revision；response 顶层保留最新条目供旧消费兼容。新历史装配读取每块条目，不用顶层最新摘要覆盖其他块。
- `text_end.full_content` 仅属于指定正文块。前端按块更新，保留 `show_html` 完成后拆出的文字卡片，不能把整条回复复制到最后一段。
- Responses 原生输出另存 `metadata.responses_output_items`，保留 reasoning/message/function_call 原顺序及 message.phase。回放工具参数来自校验后的 tool_calls；加密 reasoning 只在原连接回放。公共显示出口剥离协议元数据，Chat Completions 不接收这些字段，`display_blocks` 不进入任何模型请求。
- Chat 整条正文编辑同步各 text 块及 Responses message 项，保留思考块身份和 phase；改动跨越多个正文块时在首个受影响块放入替换文字，保留未改动的前后缀。引用过滤同样同步正文块与协议文字。

回归入口见 `test/2026-12-08_交错思考/README.md`。源码和隔离 HTTP 验证不代表安装版已经更新；真实模型流和视觉仍需在使用新构建后验收。

## 设置与范围

设置 → 通用 → 思考摘要模型／思考内容摘要。默认关闭，必须明确选择注册表中的一个模型才可开启，没有自动选择或其他模型回退。后端个人配置 `thinking_summary_model` 与 `thinking_summary_enabled` 双注册；空模型时启用状态归一为关闭。选定模型失效时不发起摘要请求。

开启后可修改「摘要生成间隔（秒）」，配置键 `thinking_summary_interval_seconds` 在后端默认与sanitize、前端表单类型／默认／读取均注册；默认20秒，整数范围1–3600秒，支持恢复默认。每个工作段开始读取一次，保存后从下一次任务生效；首次摘要固定3秒，不受此项影响。

Rust Agent 与 Chat 共用 `runtime/thinking_auxiliary.rs` 的辅助摘要调度，按注册模型选择快速配置，凭证和协议由统一 ModelConfig 处理。摘要模型使用 `Runtime::with_conversation_session` 绑定原对话：ChatGPT 订阅沿用会话标识，OpenCode 注入原对话的 `x-opencode-session` 与 `User-Agent: Astrion/1.0.0`。

主模型 `api_protocol == responses` 时**不发起任何辅助摘要请求**，直接使用 Responses 原生 reasoning summary（2026-11-10）：`utils/api_client/responses/translate.py` 在每个 `response.reasoning_summary_text.done` 小节的 chunk 顶层附带内部字段 `_reasoning_summary`（该小节清洗后的原文）；`server/chat_flow_stream_loop.py` 从 `thinking_chunk` 的 `_native_summary` 内部字段取出交给 `NativeSummaryBlock.feed_native`，并在透传前端前 pop 掉该字段。这条路径**不受**「思考内容摘要」开关、摘要模型和间隔设置影响，零费用，也不写入模型请求上下文。`reasoning_content` 正文仍是完整拼装文本（多小节间空行分隔），不受影响。

## 生成规则

- 每次思考块首个片段到达起，至少 3 秒且累计至少 200 字符才发起首次请求。
- 后续距上次请求至少达到设置间隔（默认20秒），且新增至少500字符，两个条件同时满足。
- 同一思考块单飞请求，期间积累新增原文；每次发送待总结新增片段末尾最多2000字符。已跳过的更早内容直接消费，不排队补发，不重复发送上一请求已截取的原文。该上限只作用于当前思考原文，用户原始输入与此前摘要仍按原格式携带；完整思考的保存与展开显示不截断。
- 思考结束后，首次仍守 3 秒／200 字符；后续尚有至少 500 字符的剩余片段可立即补一次。更短的尾段不额外请求。
- 请求超时 30 秒；失败保留此前已显示的摘要，无摘要时保持原始思考首行。
- 正文和工具流不等待摘要请求；正常任务在发布完成事件前异步等待本工作段摘要收尾，确保前端停止轮询前消费最后一次更新。因此摘要尚未完成时，任务的完成状态可能稍晚于正文结束。
- 停止、异常与事件循环关闭时取消未完成摘要，不因页面切换取消。

系统提示词唯一文件：`prompts/thinking_summary.txt`。User 内容依次为固定开头“请为如下内容生成思考摘要”、本次工作原始输入、此前按生成顺序累计的摘要和当前新增思考原文。Chat 重生成从实际 user 节点读取原始问题，压缩续接继承本工作段输入与摘要。

中文以 8–12 字、建议不超过 15 字为软性目标；英文尽量 2–4 个单词。简短、无标点、不强制加“正在”、不把思考计划冒充执行事实等要求仅通过提示词约束。服务端只合并空白为单行、跳过空输出；不检查语言、字数、词数或标点，不因超长丢弃、不截断，也不因此重试。

## 显示与持久化

Rust 调度与模型请求见 `backend-rust/src/runtime/thinking_auxiliary.rs`，显示事件与独立摘要文件见 `backend-rust/src/runtime/thinking.rs`。文件相对于实际对话存储目录写入。

`<实际对话目录>/thinking_summaries/<conversation_id>.json`

沿用现有工作区、Studio namespace 和 Chat 账号存储隔离；文件包含版本号、按 response message ID 与块 generation 索引的摘要、revision 及该思考块已发布摘要序列；旧记录仍可只保存 response 级最新条目。每个成功发布的摘要先原子保存，再发 `thinking_summary` 任务事件；不写入对话历史、模型上下文、reasoning_content 或正文。

事件携带固定 response message ID、思考块 generation 与单调 revision。重试取消旧 worker 并清除其显示摘要，不允许旧代覆盖新代。保存完成释放目录锁后才发布显示事件，保持显示锁 → 存储锁的现有锁序。

统一 bootstrap 在脱离模型上下文的显示副本上装配独立摘要；运行投影按回复与 generation 定位思考动作，不只查找当前活动思考。Chat 整树显示副本同样装配，以便旧分支展示。

极简行在首个摘要前显示原始首行，之后显示摘要并复用扫动替换动画；相同文字不重播。只有思考的组结束后保留最新摘要；已进入工具阶段的组继续显示工具。展开区域始终使用完整原始思考。

工具之后再次思考时，当前行显示最新思考／摘要并继续运行扫光。`settled` 只代表该条文字完成入场，单个思考小节的 `streaming=false` 也不单独触发工具最终统计；后续出现有效正文或任务结束时，才按既有入场收尾规则切最终汇总。空 `text_start` 不算正文边界。进入思考阶段会退役上一批工具滚筒；工具最终统计使用独立完成身份，不冒充思考摘要已入场。2026-12-09 此项微调仅执行必要前端构建，实际动画由用户验收。

Responses 原生摘要（`NativeSummaryBlock`）的发布粒度是**每个原生小节完成一次**：小节文本折成单行后作为最新摘要发布，revision 递增；与上一条文字相同则跳过，不重复写盘和发事件。取消、重试与辅助摘要同一套语义（`api_request_start` 时 cancel + `clear_saved`，新块使用新 generation）。因此历史装配、扫动动画、持久化路径完全复用，不新增前端逻辑。

## 费用统计

Rust 辅助摘要通过 `runtime/billing.rs` 按实际 usage 和请求时精确模型价格入账，计入所属对话总花费，明细单列「思考摘要」。缺少 usage 或单价标记未计价，不补算之前的请求。主模型累计 Token、缓存命中率和 tokens/s 保持原口径，目标模式 Token 限制也不加入摘要请求。完整契约见 `docs/conversation_api_costs.md`。

## 验证边界

初次实现执行 Python AST、TypeScript 和 Vue SFC script/template/style 语法解析及修改空白检查。随后用户要求直接构建，已执行正式前端构建（包含现有类型和样式校验）。初次实现未执行模型请求、功能测试或浏览器自动化；费用接入当时同样只做语法检查与构建。

2026-12-08 修复的定向回归位于 `test/2026-12-08_思考摘要修复/summary.rs`，通过 `cargo test --offline --locked --manifest-path backend-rust/Cargo.toml --lib runtime::thinking_auxiliary::tests` 运行。覆盖原对话 OpenCode 会话头与不同对话隔离、取消长度／词数／标点校验，以及 Chat Completions 和 Responses 长摘要的实际本机 HTTP 请求、事件发布与独立文件保存；长摘要只发一次请求。隔离回归不使用真实账号，不代表安装版桌面应用已更新。使用新的后端代码仍需构建并重启对应后端。
