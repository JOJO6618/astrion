# 设置页与提供商体系（完整）

> 对应 `AGENTS.md` §15，初版从 2026-10-08 的规范拆出，后续随实现更新。
> 用途：`AGENTS.md` 只保留硬约束与「改代码必须知道」，机制细节、历史沿革、逐条清单在此查阅。
> 若与代码冲突，一律以代码为准，并回来同步本文与 `AGENTS.md`。

---

## 15) 设置页与提供商体系（2026-09-24 新增）

> 设计稿：`cache/settings-demo/index.html`（用户拍板的静态稿）；后端 API 契约：`docs/providers_api.md`。

### 15.1 `/settings` 全屏设置页

设置由 `SettingsShell` 统一承载，分区以 `settingsNav.ts` 的 `NAV_GROUPS` 为准。个性化在「通用」独立卡片，累计 Token 在「账户 → 用量统计」。路由沿用手写 History API。

**硬约束（改代码必须知道）**：

1. **路由前后端双登记**。Rust `backend-rust/src/web_assets.rs` 注册 `/settings` 与 `/settings/{*section}`，前端 `route.ts` 将 `settings` 与 `settings/*` 登记为独立路由。网页进出整页跳转，桌面页签用 `conversationTabs.openPage()`。`activeSection` 默认 `general`。
2. **挂载在 App.vue 的 Agent 加载门槛之前**：`<SettingsShell v-if="settingsRoute" @close="closeSettingsPage" />`；后续加载页和 Agent 内容用 `v-else-if`／`v-else` 互斥。组件在 `app/components.ts` 异步注册。SettingsShell 自己加载账号／偏好／分区数据，`lifecycle.mounted` 在设置路由只恢复桌面导航和必要监听，不启动 Agent 连接、工作区运行态或轮询。禁止以 `isConnected` 阻挡设置页挂载，否则跳过 Agent 初始化会造成永久加载（2026-10-26 已实测复现并修复）。
3. **URL 深链**：`/settings/<section>` 由 SettingsShell onMounted 解析（先 `await fetchSessionStatus()` 确保管理员判定就绪），非法分区、或非管理员访问管理员分区时不生效回默认。
4. **个性化与共享上下文**。`SettingsShell` 独立提供 `personalizationContext` 给各分区。`GeneralTab` 内的 `PersonalizationSettings` 直接复用个性化 store。输入栏快捷入口使用 `/settings/general?focus=personalization`，设置内容就绪后定位并高亮区块。桌面快捷入口在请求中附带独立 `focus_request`，常驻设置页从自身页签快照接收并消费一次。
5. **新增设置分区三处同步**：`settings/settingsNav.ts` 的 NAV_GROUPS + SECTION_TITLE_KEYS（新增设置行同时登记该文件的搜索索引）、SettingsShell 的 SECTION_COMPONENTS、stores/settings.ts 的 SettingsSection 类型；文案走 `settings` 命名空间（zh-CN 为源）。
6. **管理员分区**：`SETTINGS_ADMIN_SECTIONS`（stores/settings.ts）= codex/admin/providers；导航过滤 + 运行时降级回退 general 由 SettingsShell 处理。
7. **侧栏底部菜单**。Agent、Chat 和 Electron 侧栏共用 `ConversationSidebar.vue`。桌面菜单包含设置、帮助、软件更新。网页菜单包含设置、帮助、退出登录。
8. **自动保存统一走合并队列（2026-11-18）**：改完即存的设置一律用 `static/src/utils/saveQueue.ts`。停手 1s 保存，连续修改最长 3s 一次，每个窗口同时最多一个请求在途，在途期间的修改随后补发。个性化 store 的 `scheduleAutoSave(key)` 只登记当前视图实际修改的字段，同一批字段合并成一次 `POST /api/personalization`，由后端合并到最新设置，避免旧窗口覆盖其他窗口保存的值。主题、简略消息、个性化总开关和 Git 状态栏通过同一队列立即保存。输入框失焦、切换分区、离开设置页、页面隐藏或关闭时调用 `flushAutoSave()`（卸载使用 keepalive，请求体超 60 KB 退化为普通请求）。Chat 设置分区复用该队列。空态下 `app/methods/ui/model.ts` 改默认模型沿用需同步结果的单字段 POST。
9. **业务接口限流与 host 模式（2026-11-18）**：`server/security.py` 的 `@rate_limited` 默认 `host_exempt=True`，host 模式（桌面端恒为 host）下认证后的业务接口全部放行；认证后仍属猜密码性质的接口须显式 `host_exempt=False`（现有：管理员二次验证）。登录前入口（登录、注册、Host 密码、未认证的 `/api/client_debug_log`）直接调用 `check_rate_limit`，任何模式都限流。Web 模式个性化保存限额为 60 次／分钟。`server/app_legacy.py` 中的旧限流副本已删除，只维护 `server/security.py` 一份。

10. [语音输入](../macos_voice_input.md)仅在有语音桥的 macOS 桌面端开放 `/settings/voice`。菜单、搜索和深链共用 `canShowSection`。设置经合并队列立即写入 Electron 用户目录，查询权限不发起授权请求。

### 15.2 提供商体系（opencode 式）

**机制一句话**：设置页「提供商」分区选服务商 → 填 API key → 后端 GET 其 `/models` 自动拉取全部模型注册进模型库；「模型」分区按提供商分组做可见性开关（用户级）+ custom_models.json 的 UI 化管理。

**硬约束（改代码必须知道）**：

1. **目录与存储**：`config/providers_catalog.json`（28 条静态目录：id/name/base_url/icon/auth/protocol_note/key_url + 2026-09-25 新增 modelsdev_key/protocol_map/protocol_source + 2026-09-26 新增 static_models；**双站拆分原则=一个 base_url 一条目**，如 minimax-cn/minimax-global、zhipu-cn/zhipu-global；**编程订阅套餐条目**（badge=「编程订阅」，如 kimi-code-cn、glm-coding-cn、bailian-coding、volcengine-coding）与按量条目并列，套餐 Key 与按量 Key 不通用；`static_models`=可选静态模型清单，仅当 GET /models 失败或为空时由 `provider_manager._static_models_fallback` 回退使用——部分套餐端点官方不提供模型列表，在线发现永远优先）；凭证存 `<DATA_DIR>/providers.json`（0600 原子写，**不纳入 git**）；现行目录、模型发现与存储见 `backend-rust/src/providers/{catalog,discovery,store}.rs`。
2. **协议支持 = Chat Completions + Responses 双协议（2026-09-25 泛化）**：`/models` 不标注协议，裁决走混合策略——catalog 静态 `protocol_map`（最高优先）→ models.dev `npm` 字段（`protocol_source="models.dev"` 门控，Rust 实现见 `backend-rust/src/providers/modelsdev.rs`）→ 默认 chat；Responses 请求统一走通用层 `utils/api_client/responses/`（translate.py 纯协议转换 + mixin.py `chat_responses` 编排，bearer / codex_oauth 双 auth），按加密 reasoning 处理（无策略配置）。Anthropic Messages / Google 原生协议**不做适配**：模型正常注册显示，`chat()` 按 `api_protocol` 明确报错，配置页 tooltip 提示（catalog() 输出 `unsupported_protocol_count`）。`_fetch_models` 在 fetch 层剔除非聊天模型（embedding/tts 等），**解析层 `parse_models_payload` 保持纯净**（兼容 `{data:[]}` / 裸数组 / `{models:[]}` 三种形状）——过滤逻辑不要下沉到解析层。
3. **注册表三路合并**：`get_registered_model_profiles()` = 手写 custom + provider 同步 + Codex；provider 模型 key = `{provider_id}/{model_id}`（codex 为 `openai-codex/{slug}`）、`provider_type="provider"` + `api_protocol` 字段（chat_completions/responses/anthropic_messages/google），chat 链路复用 chat_completions + `profile["headers"]` 经 `extra_headers_resolver` 链式合并；get_profiles() 同时用 models.dev enrich 四字段（思考支持/图片视频多模态/上下文窗口/最大输出），查不到回退原默认。
4. **权限=管理员级**：`backend-rust/src/providers.rs` 使用 `require_admin_session` 校验路由；前端 SETTINGS_ADMIN_SECTIONS 含 providers；用户级 key 是后续预留方向（注册表全局单例，改动深，勿擅自做）。
5. **推理强度滑块绑思考能力（2026-09-25 用户拍板）**：`supports_reasoning_effort` 在所有路径统一跟随 `supports_thinking`——provider 同步（provider_manager.get_profiles）、手写 custom（model_profiles.py）、codex（codex/models.py 硬编码 True）三方一致；Responses 链路 effort 透传，chat 链路随请求体发 `reasoning_effort`。
6. **custom_models.json UI 化**：`/api/custom-models` CRUD 直接读写部署目录 custom_models.json（存量手写条目自动出现在 UI「自定义」分组，`${ENV_VAR}` 引用原文保留可编辑）；`_sanitize_custom_model` 白名单校验，写入始终落 `DEPLOY_CONFIG_DIR`。
6. **模型可见性=用户级**：`personalization.hidden_models`（后端只注册字段 + sanitize，**过滤在前端** stores/model.ts 做，所有选择器消费同一过滤后数据源）；与提供商管理（管理员级）是两条独立权限线，不要混。
7. **Codex 即 openai-codex**：OpenAI 拆两条——openai-api（api key）与 openai-codex（ChatGPT 订阅 OAuth，auth=codex_oauth，连接状态用现有 Codex 凭证文件判定，前端复用 `/api/codex/login/*` 既有流程，不要为 OAuth 发明新端点）。**连接管理单一入口（2026-09-25 用户拍板）**：openai-codex 的连接/断开/刷新模型只在「提供商」分区操作（登录唯一实现 = `settings/tabs/providers/useCodexLogin.ts` + `CodexConnectDialog.vue`）；设置页 Codex 分区（CodexTab.vue）只保留状态展示 + 用量/重置额度/代理等高级管理，**禁止**再内联登录/断开/刷新按钮。契约对齐：`/api/codex/models/refresh` 与普通提供商 refresh 一样返回 `models_count`（含 304 路径）。
8. **图标**：`static/icons/providers/`（61 个 SVG，来自 lobehub/icons，按 catalog 的 icon 字段引用 `/static/icons/providers/<icon>.svg`）；新增提供商先补图标再补目录。
9. **ollama/lmstudio 是 auth=none**：本地服务无需 key，connect 直接探 `/models`。
10. **models.dev 数据源（D 方案）**：`config/modelsdev_snapshot.json` 仓库瘦身快照兄底（`scripts/update_modelsdev_snapshot.py` 生成）+ 在线缓存 6h 节流刷新（connect/refresh_models 顺带）；`protocol_source` 门控必须存在（openai 官方 npm=@ai-sdk/openai、xai/openrouter 用自家包名，无脑按 npm 裁决会误判单协议 provider）。
11. **跨协议切换**：Agent、Chat 和定时任务可在 Chat Completions 与 Responses 之间切换。历史正文、工具调用及结果仍使用共享的消息表示。仅向同一 Responses 连接回插加密推理。模型暂缺时保留对话和设置的已有模型 key，对话显示「未选择模型」。OAuth 重连使用原连接的身份校验和凭证更新流程，保持连接 ID，后台刷新一次该账号的模型后才返回登录完成。前端收到完成状态后同步各视图的模型目录。
12. **codex 身份已彻底泛化（2026-09-25，无向后兼容）**：`provider_type="codex"` 消亡，`codex/mixin.py`（chat_codex）已删，身份标识改 `responses_auth="codex_oauth"`（api_key 豁免/instructions 注入/effort 档位校验/429 订阅文案都按它判定）；老对话 `codex/xxx` model_key 直接失效需重新选择。
13. **`x-opencode-session` 无条件下发（2026-11-27 移除开关）**：原 `external_session_header` opt-out 开关及前后端 UI 已删除，只要模型端点是 OpenCode 就发送会话头（缺头时网关直接 400 `MissingSessionID`）。全链统一走 `ModelConfig::with_opencode_headers`（同时注入 user-agent）：主对话、Chat、自动标题、子智能体，以及三个审核智能体（`runtime/approval.rs`、`goals/review.rs`、`runtime/workflow.rs` → `workflows/reviewer.rs`）。目标审核与工作流审核按 `conversation_id` 反查会话身份（`automatic_title::external_session_id`），workspace 为空时扫描 `data_dir/conversations/*` 定位。


---

### Codex 网络（2026-12-14）

- 账号共用 `codex_models.json` 的 `proxy_enabled` 和 `proxy`。持有 Host 实例锁后、初始化运行数据前执行一次迁移。首次安装关闭。已有 Host 令牌、运行记录、Codex 数据或用户配置的旧安装，检测到手动地址、环境变量或系统代理才开启。已有布尔值始终优先，自动发现的地址不存入手动字段。损坏文件不覆盖。
- `CodexNetwork.vue` 的开关即时保存，手动地址单独保存，关闭时保留已保存的地址。关闭后不读取自动配置，HTTP 客户端显式 `.no_proxy()`，系统路由仍可经过 TUN。开启时优先手动 HTTP(S) 地址，手动留空按环境变量、系统代理自动发现，两者都没有时由系统路由。该策略覆盖后端 Codex 登录、刷新、模型、用量、兑换和 Responses，不改变浏览器或其他提供商。
- `providers/codex_oauth/network.rs` 只复用传输层。数据目录、开关、代理来源、地址或绕过列表变化时切换池，5 秒和 10 秒连接超时各用自己的客户端，每个主机最多保留 4 条空闲连接，空闲 30 秒过期。已发请求继续使用原客户端。收到完成事件后，后台读取 HTTP 尾部最多 500 毫秒，超过 16 KiB 即停止。
- `model/retry.rs` 保持原尝试上限和供应商等待时间。仅 `request_error: connect:` 首次等待 0.5 秒，随后 1、2、4、8 秒，之后 10 秒。发送中断和流中断沿用原规则。`codex_network.log` 复用 Host 日志目录和轮转，只记时间、代理来源、客户端缓存命中、阶段、耗时、HTTP 状态和白名单错误类型。客户端命中不能证明 TCP 已复用。
- 离线回归和独立 TLS 对照探针见 `test/2026-12-14_Codex代理与连接/`。

### ChatGPT高速模式（2026-10-30）

- UI：顶栏模型弹窗底部右侧「高速模式」开关（2026-11-18 起，左侧为「默认推理」），悬停显示「模型输出更快，但会消耗更多额度」。仅 `responses_auth=codex_oauth` 的模型显示；模型不支持时禁用。Agent／Chat／手机共用 `ModelEffortPanel.vue`。
- 能力：`utils/api_client/codex/service_tier.py` 按所选账号模型目录的 `service_tiers[].id=priority` 或官方旧字段 `additional_speed_tiers` 包含 `fast` 判断。模型 API 与 Chat 设置目录分别下发 `is_chatgpt_model` 和 `supports_chatgpt_fast_mode`；不按模型名或提供商前缀猜测。
- 状态：唯一权威 `metadata.chatgpt_fast_mode`，布尔值，旧对话缺字段为关闭。Agent 新空页继承显式同工作区 `previous_conversation_id`，无来源关闭；Chat 空页保留刚离开对话的值。首消息捕获并保存本次选择；现有对话从 bootstrap／Chat 文档恢复，空页不受状态轮询覆盖。
- 写入：Agent `POST /api/chatgpt-fast-mode` 明确传 `conversation_id`，持显示锁→任务锁检查 pending/running/cancel_requested 和门闸，事务成功后才同步运行实例；Chat 复用设置 PATCH 及任务受理校验。运行中不可切换，保存失败不伪报成功。
- 请求：OAuth、开启且目录支持时，在共用 Responses 链路发送 `service_tier=priority`（官方 Fast.request_value 的实际取值）。关闭或非 OAuth 不发送；保持思考模式和 reasoning effort 独立。子智能体、标题、摘要等独立客户端不自动继承。
- 回归：`test/2026-10-30_ChatGPT高速模式/`；离线捕获请求体不代表真实订阅已授权或实际吞吐已达某个倍率，实机速度与视觉由用户验收。

### ChatGPT 订阅额度展示与查询（2026-10-31）

- 宿主机用量抽屉仅保留上下排列的 Token 统计与 ChatGPT 订阅额度；容器模式保留原四格。输入栏圆环复用同一额度状态，桌面 hover／键盘焦点展开、手机点击开关，原 Token 上下文始终显示。悬停小卡只显示额度数字与重置时间，不显示百分比条；点击打开的大面板与手机点击态才显示条。
- 使用 ChatGPT 订阅模型时，按精确选中模型的 `isChatgptModel + providerId` 定位 OAuth 连接；使用其他模型时，也显示额度，选择账号列表中第一个已登录订阅（跳过缺凭证／未连接条目）。不按模型名或普通提供商 ID 猜测 OAuth 身份。管理查询仍只允许管理员；普通用户的圆环保留原 Token 信息。
- `static/src/stores/chatgptQuota.ts` 按账号隔离数据和在途请求，30 秒缓存、请求 30 秒截止。`components/token/useChatgptQuota.ts` 共用窗口百分比与本地重置日期格式，仅可见期间每分钟刷新，卸载清理；百分比统一为已使用。
- `/api/codex/usage` 返回显式 `account_id`、`account_hash` 和 `usage`；`refresh=1` 为手动刷新。后端 `utils/api_client/codex/usage.py` 按账号合并查询，缓存 30 秒，凭证文件元数据变化即失效；成功兑换限额重置后失效缓存。Rust 传输层按上文网络策略复用，账号身份和请求头逐次构建，connect=5 秒／read=10 秒；只读 GET 连接失败重试一次，不重试兑换 POST。
- `CodexAuthManager.get_access_token_sync()` 与异步模型请求共用同一刷新锁并做二次检查，防止设置页同时查询 usage/reset-credits 导致重复轮换 refresh token。网络刷新使用 connect=5 秒／read=10 秒。
- 离线回归：`test/2026-10-31_ChatGPT额度/`；真实代理网络、订阅服务稳定性与移动端视觉仍需实机确认。

### 完全访问审核设置（2026-11-05，2026-11-07扩展）

设置 → 审核智能体 → 自动审批的「允许自动审核通过单次完全访问请求」绑定用户级 `allow_auto_approve_full_access`，默认 false。auto_approval 与 unrestricted 模式下，新建单次 full_access 请求读取同一开关，开启时由审核智能体批准即可执行，无需人工；关闭时 auto_approval 保持自动＋人工双批准，unrestricted 保留人工审批。approval 模式始终人工审批；普通 unrestricted 操作和已在 direct 环境的命令不受此开关影响。条件在请求创建时快照，设置中途变化不修改 pending 请求。审核智能体的取证命令始终使用只读沙箱。风险提示的用户级 `full_access_warning_dismissed` 同样默认 false，两字段均在后端默认配置和 sanitize、前端表单默认值及加载映射注册。

## 主 Agent 完整 system 冻结（2026-11-12）

主 Agent 在应用当前模型配置后，首次构建时将提供商基础指令和 Codex 桥接纳入 `frozen_system_prompt`。Responses 通过内部消息标记识别已有完整快照，不在每轮请求中重新加载或重复前置指令；该标记不外发。辅助模型、独立 Chat、子智能体维持原有路径。压缩允许整体重建，普通运行禁止改写。见 `docs/system_prompt_snapshot.md`。

### 发送快捷键与输入框占位文案（2026-11-19）

- **设置**：用户级 `personalization.send_shortcut`，`mod_enter`（默认，Ctrl/⌘+Enter 发送，Enter／Shift+Enter 换行）或 `enter`（Enter 发送，Shift+Enter／Ctrl/⌘+Enter 换行）；后端默认值与 sanitize 在 `modules/personalization_manager.py`，非法值回落 `mod_enter`。入口为设置页「通用 → 快捷键 → 发送消息」。
- **唯一判定实现** `static/src/utils/sendShortcut.ts`：主输入框（InputComposer，Chat／Agent 共用）与桌面快捷窗口（`quick/QuickPrompt.vue`，每次唤出经 `quick/runtime.ts` 读 `/api/personalization` 刷新）共用，**禁止各自再写 Enter 判定**。输入法组字中的 Enter 不处理；触屏设备上 `enter` 模式不生效（回车换行，按钮发送）；Mac 上 ⌘ 与 Ctrl 等价。主输入框中带修饰键的发送优先于斜杠／@ 菜单，纯 Enter 先交给菜单选中条目。
- **占位文案**：`static/src/utils/composerPlaceholders.ts` 的 16 条 Astrion 口吻文案池（i18n `input.placeholder*`），切换对话、发送后输入框清空时随机换一句，不定时轮换；快捷键提示移到发送按钮悬停提示。回归 `test/2026-11-19_发送快捷键与输入框文案/`。

### 简略消息显示（2026-12-22）

- `compact_message_display` 支持 `full`／`brief`／`hidden`／`hide_all`。默认 `hide_all`（全部隐藏），已保存的旧选项继续保留。
- 全部隐藏保留真实用户输入（`user`、历史 `presend`、无来源的普通旧消息）、运行期引导（`guidance`）和压缩摘要。其他 user 消息全部隐藏，包括多智能体通信。原有隐藏附件通知仍不显示。
- 完整信息沿用原有消息展示。其余三档均显示 `compression` / `compression_handoff` 的展开入口，显式 `visibility=hidden` 仍优先。Agent 和 Chat 共用 `CompressionSummary.vue`，四档均不弹压缩通知。浅压缩只清理工具记录，不生成横线。
- 全部隐藏在摘要分组前移除隐藏消息，`starts_work=true` 也不会产生显示分隔。连续助手步骤复用 `mergeAssistantDisplayRuns` 合并，用户输入、引导及助手正文仍保留各自边界；不改原始历史和模型上下文。旧 `hidden` 保留通信豁免与工作段分组行为。
- 默认配置和校验位于 `backend-rust/src/web_assets/personalization/schema.{json,rs}`，前端表单／缓存／设置选项同步。回归见 `test/2026-12-08_全部隐藏消息/`。

### Agent 和 Asta 的媒体附件

图片与视频可同条发送，不限数量。Host 按消息在 `metadata.direct_media` 固定本次实际直发的范围。支持图片时取前九张，有图片就不直接附视频。没有图片且模型和协议都支持原生视频时只直接附第一个。其余附件保留完整媒体记录和路径，明确告知「尚未进入你的上下文，需要调用工具阅读」。不具备相应能力时仍允许发送路径。普通文件、运行时引导、远程工作区隔离及 Chat 沿用各自规则。

首发和重放在读取媒体内容前按原序号筛选，旧消息沿用原记录。Asta 的 `read_mediafile` 仅接受当前对话真人附件对应的 `/api/asta/media/` 链接或原有授权文件。回归见 `test/2026-12-30_MediaRouting/`。

### Agent 本地视频理解

`supports_gpt_video` 独立于 `multimodal` 的原生 `video`。Codex 目录同时提供 image 和 audio 且未禁用工具调用时启用。官方 OpenAI API 连接还要求实际地址为 `https://api.openai.com/v1`，models.dev 明确声明图像、音频、工具调用且无直接视频输入。自定义模型可通过「GPT 视频（Responses）」显式选择，选中后该连接走 Responses，请填写 API 基址。不要仅凭模型名向第三方网关发送音频。旧缓存缺工具声明时等目录正常刷新。

Agent 主工具复用 `view_video`，子智能体复用 `read_mediafile`。Chat 不开放工作区媒体工具。用户上传时只将视频路径通知模型。`video_paths_only` 标识与整条消息的 `media_paths_only` 分开。工具未指定 `modalities` 或传 `[]` 时只查元数据，`frames`、`audio` 可独立或同时读取。同一页最多 12 帧、60 秒原声，按实际片段和 `next_cursor` 继续。普通视频模型仍走原协议。增强工具在 Responses 请求副本中以有序 `function_call_output` 内容数组传入时间戳、PNG 和 WAV。工具历史使用媒体引用。同一请求从最新一页向前回放，媒体页受 48 MiB 原始字节总预算约束，超预算的历史页保留明确的未附带说明。首次装配和压缩重建使用 `vision_gpt_video.txt`，旧冻结快照不回写。
