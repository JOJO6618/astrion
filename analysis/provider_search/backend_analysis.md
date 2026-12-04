# Astrion 扩展点分析：代码类套餐 Provider（A）与多搜索服务商（B）

> 子智能体 #4 交付物 · 只读分析，未修改任何文件
> 分析对象：`E:\astrion\agent-Specialization`（Python Flask 后端 + Vue3 前端）
> 生成时间：2026-09-26

**信息来源声明（全文通用）**

- **代码事实**：以下所有 `文件:行号`、字段、函数、调用链均为我在本仓库实际读到的代码，属“百分百确定”级别。
- **外部产品事实**（Kimi Code / MiniMax Coding Plan / 阿里云 CodingPlan 的 base_url 与协议形态）来自网络检索，已在 §A.5 逐条标注来源（官方 / 第三方）。这些内容**不属于本仓库代码事实**，落地前请以各家官网为准。
- 行号对应本次分析的仓库快照（文件可能随版本演进变化，仅供参考定位）。

---

## 0. 现状总览（一张图）

```
                         ┌───────────────────────────────────────────────┐
【A. Provider 体系】      │  config/providers_catalog.json  (静态目录, 21 条) │
                         └───────────────┬───────────────────────────────┘
                                         │ catalog_entries()
              modules/provider_manager.py│ProviderManager (进程级单例)
                                         │  connect() ──► _fetch_models()  GET {base_url}/models
                                         │     │                              │
                                         │     │                       parse_models_payload()
                                         │     │                              │
                                         │     └──► <DATA_DIR>/providers.json (0600)
                                         │                 │
                    modules/modelsdev_registry.py           │ get_profiles()
                       resolve_protocol() ◄────────────────┤  裁决 api_protocol
                       get_model_meta()   ◄────────────────┘  enrich 能力四字段
                                         │
                                         ▼
                       config/model_profiles.get_registered_model_profiles()  (三路合并注册表)
                                         │
                                         ▼
                       utils/api_client/chat_mixin.py::chat()  按 api_protocol 分发
                          ├─ "responses"            → responses/mixin.py
                          ├─ "anthropic_messages"   → 明确报错（不支持）
                          ├─ "google"               → 明确报错（不支持）
                          └─ 其他/缺省               → Chat Completions

                         ┌───────────────────────────────────────────────┐
【B. web_search】         │  core/main_terminal_parts/tools_definition/     │
                         │     search_web_tools.py  (工具 JSON Schema)      │
                         │     file_tools.py:274    (save_webpage Schema)   │
                         └───────────────┬───────────────────────────────┘
                                         │ 模型调用
                                         ▼
              tools_execution.py:1712  web_search  handler
                 ├─ record_search_call()          (main_terminal.py:517, 配额)
                 └─ search_engine.search_with_summary()   ← modules/search_engine.py
                        └─ search() → httpx POST https://api.tavily.com/search   (写死的唯一后端)
                        └─ _format_results()  归一化 → {index,title,url,domain,content,score,published_date}
                        └─ build_summary_text() 给模型的纯文本摘要
                                         │
                                         ▼
              modules/citations 注册 [src_xxx] → 前端 citationChips.ts / toolRenderers.ts:271

              tools_execution.py:1773 extract_webpage / :1825 save_webpage
                 └─ modules/webpage_extractor.extract_single_url()
                        ├─ 白名单直提（_direct_extract: jsDelivr / GitHub API / trafilatura）
                        └─ 回退 tavily_extract()  → https://api.tavily.com/extract
```

---

# A. 提供商体系（Provider）

## A.1 `config/providers_catalog.json` 条目字段结构

文件顶部有一条自描述的 `_comment`（`config/providers_catalog.json:2`），说明了各字段语义：

| 字段 | 含义 | 是否被后端代码读取 |
|---|---|---|
| `id` | 提供商唯一 id，正则约束 `^[a-z0-9][a-z0-9_-]{0,63}$`（`provider_manager.py:38`） | ✅ `catalog_entries()` 过滤 + `connect()` 索引 |
| `name` | 展示名 | ✅ |
| `base_url` | 一个 base_url = 一条目（双站拆分原则） | ✅ `_fetch_models` / `get_profiles` |
| `icon` / `icon_mono` | 前端图标文件名（`/static/icons/providers/`），后端拼 `icon_url` | 透传前端（`provider_manager.py:165-166`） |
| `auth` | `api_key`（密钥）/ `none`（本地无密钥）/ `codex_oauth`（ChatGPT 订阅，走既有 Codex 链路） | ✅ `catalog()` + `connect()` |
| `badge` | 前端角标文案 | 透传前端 |
| `key_url` | 官方控制台取密钥页 | 透传前端（仅展示） |
| `local` | 本地服务标记（ollama/lmstudio） | 透传前端 |
| `modelsdev_key` | 对应 models.dev provider key（协议裁决 + 能力 enrich 数据源） | ✅ 仅 `modelsdev_registry` 用 |
| `protocol_map` | 静态协议裁决表（最高优先级，人工兜底） | ✅ `resolve_protocol` |
| `protocol_source` | `"models.dev"` 时启用 models.dev 在线裁决 | ✅ `resolve_protocol` |
| `protocol_note` | `multi_protocol_partial` 提示语义 | 透传前端（后端不解析） |
| `models_response` | 出现在 `mistral` 条目（`"bare_list"`） | ❌ **全仓库无读取点（死字段）**；`parse_models_payload` 自动兼容三种形状 |

### 完整条目展示（3 条）

**(1) 最简标准条目 — `deepseek`（`providers_catalog.json:7-14`）**

```json
{
  "id": "deepseek",
  "name": "DeepSeek",
  "modelsdev_key": "deepseek",
  "base_url": "https://api.deepseek.com",
  "icon": "deepseek-color.svg",
  "auth": "api_key",
  "key_url": "https://platform.deepseek.com/api_keys"
}
```

**(2) 多协议网关条目 — `ocgo` / OpenCode Go（`providers_catalog.json:150-176`）**：含 `protocol_source` + 人工 `protocol_map`

```json
{
  "id": "ocgo",
  "name": "OpenCode Go",
  "modelsdev_key": "opencode-go",
  "base_url": "https://opencode.ai/zen/go/v1",
  "icon": "opencode.svg",
  "auth": "api_key",
  "badge": "Chat + Responses",
  "protocol_note": "multi_protocol_partial",
  "protocol_source": "models.dev",
  "protocol_map": {
    "_comment": "minimax/qwen 系在 models.dev 标 anthropic，但本网关 chat 转换实测可用且本项目暂不适配 Anthropic 协议，强制按 Chat Completions 处理",
    "minimax-m2.5": "chat_completions",
    "minimax-m2.7": "chat_completions",
    "qwen3.8-flash": "chat_completions"
  },
  "key_url": "https://opencode.ai/auth"
}
```

> 注意 `protocol_map` 里混入的 `_comment` 键不会误命中（按 model_id 精确取键）。

**(3) 订阅 OAuth 条目 — `openai-codex`（`providers_catalog.json:96-103`）**：`auth=codex_oauth`，无 `api_key`，连接状态由 Codex 凭证文件判定

```json
{
  "id": "openai-codex",
  "name": "OpenAI",
  "base_url": "https://chatgpt.com/backend-api/codex",
  "icon": "openai.svg",
  "icon_mono": true,
  "auth": "codex_oauth",
  "badge": "ChatGPT 订阅 · OAuth"
}
```

## A.2 `modules/provider_manager.py` 关键位置（行号）

| 功能 | 位置 |
|---|---|
| 模块 docstring：**协议范围声明（仅 Chat Completions）** | `provider_manager.py:1-23` |
| catalog 路径常量 `_CATALOG_PATH` | `:32` |
| 非聊天模型过滤正则 `_NON_CHAT_ID_PATTERN` | `:35-38` |
| provider_id 正则 | `:38` |
| `_mask_key()` 密钥掩码 | `:49` |
| **`parse_models_payload()`**（纯解析，兼容 `{data:[]}` / 裸数组 / `{models:[]}`） | `:59-109` |
| 存储读写 `<DATA_DIR>/providers.json`（0600 原子写） | `:119-147` |
| `catalog_entries()` 读静态目录 | `:149-157` |
| **`catalog()`** 目录 + 连接状态合并（含 `unsupported_protocol_count` 统计） | `:159-228`，统计在 `:183-194` |
| `_codex_connected()` | `:230-238` |
| `get_provider()` / `list_connected()` / `_public_summary()`（剥离敏感字段） | `:240-264` |
| **`connect(payload)`** 校验 → 存凭证 → 立即拉模型 | `:266-340`，`_fetch_models` 调用在 `:326` |
| `disconnect()` / `refresh_models()` | `:342-379` |
| `_modelsdev_keys()` / `_refresh_modelsdev_cache()`（6h 节流） | `:381-393` |
| **`_fetch_models(base_url, api_key, headers)`** → `GET {base_url}/models` | `:394-428` |
| **`get_profiles()`** 输出注册表 profile（协议裁决 + 能力 enrich） | `:430-534`，`resolve_protocol` 在 `:459` |
| 单例 `get_provider_manager()` | `:536-541` |

### `/models` 的调用方式（关键细节）

```python
# provider_manager.py:394-410
url = f"{base_url.rstrip('/')}/models"
request_headers = {"Accept": "application/json"}
if api_key:
    request_headers["Authorization"] = f"Bearer {api_key}"
request_headers.update(headers or {})
```

- **认证头写死为 `Authorization: Bearer <key>`**（`:403-404`）——不支持 `x-api-key`（Anthropic 风格）或自定义鉴权字段。
- `headers` 来自 `record["headers"]`，而 **catalog 条目里的字段不会进入 `record["headers"]`**：`connect()` 仅从请求 payload 取 headers（`:305-308`），目录分支（`:278-287`）只取 `id/name/base_url/auth`。详见 §A.5 改造点。
- 返回后过滤非聊天模型（`:425-426`），空列表返回 `empty_models`。
- 注意 docstring 的硬约束：**过滤逻辑必须在 fetch 层，不能下沉到 `parse_models_payload`**（`AGENTS.md:709`）。

### `parse_models_payload` 输出形状

```python
# provider_manager.py:59-109（要点）
[{ "id": str, "name"?: str, "context_length"?: int }]
# 上下文窗口探测顺序：context_length → max_context_length → context_window
```

## A.3 `modules/modelsdev_registry.py` 的 `resolve_protocol` 机制

数据源两级（在线缓存优先，仓库快照兜底）：`<DATA_DIR>/modelsdev_cache.json` → `config/modelsdev_snapshot.json`（`modelsdev_registry.py:79-92`）。

```python
# modelsdev_registry.py:38-47
NPM_TO_PROTOCOL = {
    "@ai-sdk/openai": "responses",
    "@ai-sdk/openai-compatible": "chat_completions",
    "@ai-sdk/anthropic": "anthropic_messages",
    "@ai-sdk/google": "google",
}
DEFAULT_PROTOCOL = "chat_completions"
SUPPORTED_PROTOCOLS = {"chat_completions", "responses"}   # ← 实际可调用协议白名单
```

```python
# modelsdev_registry.py:105-130
def resolve_protocol(catalog_entry, model_id) -> str:
    # ① catalog 静态 protocol_map（最高优先，人工裁决）
    # ② models.dev npm（仅 protocol_source == "models.dev" 的条目）
    #    命中优先级：model 级 npm → provider 级 npm → NPM_TO_PROTOCOL 映射
    # ③ 默认 chat_completions
```

关键设计约束（`modelsdev_registry.py:15-18`）：**协议裁决只对显式标 `protocol_source="models.dev"` 的多协议网关启用**；单协议 provider（openai/xai/openrouter）一律 chat，避免被 npm 误判。`get_model_meta()`（`:135-155`）产出 `{reasoning, modalities_input, context, max_output}` 四字段供 enrich，**不受 protocol_source 门控**（只要配了 `modelsdev_key` 就能查）。

## A.4 Anthropic Messages 协议：当前态度与代码里的实际行为

**结论：明确“不做适配”，代码里以显式报错兑现。** 三重证据：

1. **请求层显式拒绝**（`utils/api_client/chat_mixin.py:63-80`）：

```python
_api_protocol = str(getattr(self, "api_protocol", "") or "")
if _api_protocol == "responses":
    async for chunk in self.chat_responses(messages, tools, stream=stream): yield chunk
    return
if _api_protocol in ("anthropic_messages", "google"):        # ← anthropic 在此
    yield {"error": {
        "error_text": f"api_protocol_unsupported: {_api_protocol}",
        "error_type": "api_protocol_unsupported",
        "error_message": f"该模型使用 {_api_protocol} 协议，当前版本暂不支持调用（协议适配规划中）。",
        ...}}
    return
```

2. **`api_protocol` 的承载**：`utils/api_client/profile_mixin.py:76` 把 `profile["api_protocol"]` 读进客户端实例；`profile_manager.get_profiles()`（`provider_manager.py:458-462`）写入该字段。前端也从 `/api/models` 拿到同一字段（`server/api_v1.py:752`）。

3. **UI 提示**：`catalog()` 对已连接条目的每个模型跑 `resolve_protocol`，不在 `SUPPORTED_PROTOCOLS` 里就累加 `unsupported_protocol_count`（`provider_manager.py:183-194`），前端 provider 页据此出提示。相关约束见 `AGENTS.md:709`：「Anthropic Messages / Google 原生协议**不做适配**：模型正常注册显示，`chat()` 按 `api_protocol` 明确报错」。

**即：anthropic_messages 模型的“注册/展示”是通的，唯一断点是 `chat()` 分发处。** 此外还有一个副作用：`server/chat/settings.py:299-309` 的“协议级互切锁”按 `api_protocol` 二分（chat ↔ responses 跨协议切换返回 409），anthropic 模型同样会被纳入这套判定。

## A.5 【结论 A】接入两类套餐 Provider 需要改什么

### 情形 A-1：接入「专用 base_url + OpenAI 兼容」的套餐型 provider

**结论：理论上纯加目录条目即可（无需改 Python），但有 3 个必须注意的边界。**

只需在 `config/providers_catalog.json` 的 `providers[]` 追加一条：

```json
{
  "id": "aliyun-codingplan-openai",
  "name": "阿里云 CodingPlan（OpenAI 兼容）",
  "base_url": "<CodingPlan 专属 OpenAI 兼容 base_url>",
  "icon": "<先补 static/icons/providers/ 下的 SVG>",
  "auth": "api_key",
  "badge": "编程套餐",
  "key_url": "https://bailian.console.aliyun.com/"
}
```

理由（逐项对应代码事实）：

| 需求 | 代码现状 | 是否需改代码 |
|---|---|---|
| 专用 base_url | catalog 每条自带 `base_url`，一个 base_url 一条目 | ❌ 加条目即可 |
| API key 鉴权 | `auth="api_key"` → `Authorization: Bearer` | ❌（前提是该端点吃 Bearer，CodingPlan OpenAI 端点是） |
| 模型发现 | `_fetch_models` 打 `{base_url}/models` | ❌ 前提是套餐端点提供 `/models`；若没有则需新增发现方式（见风险） |
| 模型 ID / 上下文窗口 | `parse_models_payload` 已兼容三种形状 | ❌ |
| 协议裁决 | 不配 `modelsdev_key`/`protocol_source` → 恒为 `chat_completions` | ❌ |
| 权限/UI/存储 | `server/providers.py` 全管理员、`providers.json` 存储、前端 ProvidersTab 自动出现新条目 | ❌ |

**必须注意的 3 个边界**（否则“纯加条目”会踩坑）：

1. **图标必须先补**：`static/icons/providers/<icon>.svg`（`AGENTS.md:716`：新增提供商先补图标再补目录），否则前端 `icon_url` 404。
2. **套餐端点的 `/models` 可能不标准或按 key 返回受限模型集**。`_fetch_models` 失败时 `connect()` 仍成功（只记 `models_error`，`provider_manager.py:326-340`），表现为“连上了但 0 模型”。此时需要为「无 `/models` 的套餐」补一条发现链路（静态模型表 / 探测式发现）。**这是本例唯一可能改代码的点**，且需要设计（当前 catalog 无“静态模型清单”字段）。
3. **`models_response` 是死字段，别指望它**（见 §A.1）。若某套餐 `/models` 返回新奇形状，只能改 `parse_models_payload` 或 fetch 层（注意 `AGENTS.md:709` 的“过滤不下沉到解析层”约束）。

### 情形 A-2：接入「Anthropic 兼容协议」的套餐（Claude Code 式）

**结论：缺的不是一个目录条目，而是整层 Anthropic Messages 请求能力；当前 100% 不可用。**

按缺什么分层列出：

| 缺口 | 现状 | 改造量 |
|---|---|---|
| **① 请求层协议适配** | `chat_mixin.py:70-80` 对 `anthropic_messages` 直接报错返回；仓库内**不存在**任何 `/v1/messages` 请求构造/SSE 解析代码 | **大**：新增 `utils/api_client/anthropic/`（translate.py 纯协议转换 + mixin.py 编排），对齐 `utils/api_client/responses/` 的成熟范式（`responses/mixin.py` docstring 描述的“产出与本方法完全同形的 chunk，下游零改动”） |
| **② 能力开关** | `SUPPORTED_PROTOCOLS = {"chat_completions","responses"}`（`modelsdev_registry.py:47`） | 小：加入 `"anthropic_messages"` |
| **③ 鉴权头** | `_fetch_models` 硬编码 `Authorization: Bearer`；Anthropic 原生用 `x-api-key` + `anthropic-version` 头 | 中：需给 record 增加“鉴权方式/静态请求头”概念（见下） |
| **④ catalog 静态 headers** | `connect()` 的目录分支不读 `headers`（只从 payload 读） | 中：`connect()` 目录分支需支持条目级 `headers`/`auth 形态` |
| **⑤ 套餐鉴权表单** | 前端 `ConnectDialog.vue` 只收 api_key（目录条目） | 中：若套餐需要“自定义头/特殊字段”，要扩表单 |
| **⑥ 协议互切锁** | `server/chat/settings.py:302-309` 已能处理第三种协议值（按值比较），无需改 | 无 |
| **⑦ 工具调用/思考块映射** | Anthropic tool_use/thinking 与 OpenAI tools 结构差异需转换 | 大：属 ① 的一部分 |

**接入 Anthropic 套餐的最小可用路径（建议）**：把 ① 做成与 responses 同级的“第三通道”，并通过 ④ 让 catalog 条目能声明 `auth` 形态（例如 `anthropic_api_key` → `x-api-key` 头）与静态 headers。**只做 ④ 而不做 ① 是没用的**——请求层仍会拒绝。

> **外部事实（非本仓库代码）**：以下三家套餐的 endpoint 形态来自网络检索，**落地前须以官网核实**：
> - **阿里云百炼 CodingPlan（来源：阿里云官方帮助中心 `help.aliyun.com/zh/model-studio/coding-plan`）**：套餐专属 key 形如 `sk-sp-xxxxx`，与按量计费 key/Base URL **不互通**；同时提供「OpenAI 兼容」与「Anthropic 兼容」两套 Base URL。官方 FAQ 明确 **“严禁用于后台自动化批量调用、多设备共享等违规场景”**——直连到 Astrion 这类 Agent 产品前需评估 ToS 风险（见 §E）。
> - **MiniMax Coding Plan（来源：第三方 GitHub issue `earendil-works/pi#2768`，社区反馈，非官方）**：其 Anthropic 兼容端点被指“非标准/扩展”，与标准 Anthropic Messages 存在细微不兼容。
> - **Kimi Code（来源：第三方文档 `kimi-k2.org`、`github.com/cline/cline#12399`）**：同时提供 OpenAI 兼容与 Anthropic 兼容两套入口；模型发现走 `GET /coding/v1/models`（按 key 返回可用模型范围）。
> 三家共同点：**一个套餐 = 一个专用 base_url**，正好契合本仓库“一个 base_url 一条目”的目录原则；差别集中在**协议**（Anthropic 兼容占比高）与**鉴权/发现端点**。

### 情形 A-3（补充）：套餐型 provider 若想走「用户级配置」

当前 provider 体系是**管理员级、全局单例**（`AGENTS.md:713`：「注册表全局单例，改动深，勿擅自做」，用户级 key 是“后续预留方向”）。套餐订阅天然是“个人订阅”，若要支持每个用户填自己的套餐 key，需要动到 `provider_manager` 的存储模型（`providers.json` 全局单文件 → 需引入按用户的 key 维度），**这是架构级改动，风险最高**。建议一期先做管理员级目录条目。

---

# B. 搜索工具后端（扩展为多家搜索服务商）

## B.1 完整链路（file:line）

**① 工具定义（模型可见的 JSON Schema）**

| 工具 | 定义位置 | 描述文案 |
|---|---|---|
| `web_search` | `core/main_terminal_parts/tools_definition/search_web_tools.py:94-143`（函数 `_build_search_web_tools` 起始 `:89`） | “当现有资料不足时搜索外部信息…每条来源带 `[src_xxx]` 引用 ID” |
| `extract_webpage` | 同上 `:147-160` | “在 web_search 结果不够详细时提取网页正文…” |
| `save_webpage` | `core/main_terminal_parts/tools_definition/file_tools.py:274` | — |
| **子智能体重复定义** | `modules/sub_agent/toolkit.py:111`（web_search）、`:133`（extract_webpage）、`:261`（save_webpage） | 描述写死为 **“网络搜索（Tavily）”**（`toolkit.py:112`） |

> 参数注入 `intent` 走 `_inject_intent()`（`core/main_terminal_parts/tools_definition/base.py:97`）。工具分类注册在 `core/tool_config.py:26-29`（`TOOL_CATEGORIES["network"]` = web_search/extract_webpage/save_webpage）。

**② 执行 handler**

| 步骤 | 位置 |
|---|---|
| `handle_tool_call()` 入口 | `core/main_terminal_parts/tools_execution.py:1064` |
| 搜索配额检查 `record_search_call()` | `tools_execution.py:1713`；实现 `core/main_terminal.py:517-529`（`usage_tracker.check_and_increment("search")`，host 模式放行） |
| **`web_search` 分支** | `tools_execution.py:1712-1771` |
| └ `search_with_summary()` 调用 | `tools_execution.py:1720-1731` |
| └ citation 注册 + `build_summary_text()` 重排 | `tools_execution.py:1733-1768` |
| **`extract_webpage` 分支** | `tools_execution.py:1773-1820` |
| **`save_webpage` 分支** | `tools_execution.py:1822-1870` |

**③ Tavily 调用（唯一后端，写死）**

`modules/search_engine.py`：

| 成员 | 位置 | 说明 |
|---|---|---|
| `resolve_tavily_api_key()` | `:22-38` | 运行时解析密钥（见 B.3） |
| `SearchEngine.__init__` | `:42-60` | `self.api_url = "https://api.tavily.com/search"`（`:47`，写死） |
| `search()` | `:62-160` | `httpx.AsyncClient` POST `self.api_url`，`Authorization: Bearer`（`:121-131`） |
| `_format_results()` | `:163-189` | **归一化层**（唯一一处把上游 JSON 转内部结构） |
| `build_summary_text()` | `:191-231` | 给模型的纯文本摘要（含 `[src_xxx]` 前缀） |
| `search_with_summary()` | `:233-287` | handler 直接调用者 |
| `_build_payload()` | `:359-536` | **Tavily 专属参数校验/构造**（`search_depth/include_answer/include_images/include_raw_content`，`:363-371`，全是 Tavily 参数名） |
| `_summarize_filters()` | `:538-563` | 过滤条件摘要 |

搜索实例化：`core/main_terminal.py:132` `SearchEngine(data_dir=str(self.data_dir))`（**仅 data_dir 一个构造参数，无 provider 概念**）。

**④ 结果归一化结构 + 输出形式**

`_format_results()`（`search_engine.py:163-189`）产出的统一结构：

```python
{
  "success": bool, "query": str, "answer": str, "results": [...],
  "timestamp": iso, "filters": {...}, "total_results": int
}
# results[i] =
{ "index": int, "title": str, "url": str,
  "domain": str(netloc), "content": str,
  "score": float, "published_date": str }
```

- handler 再补 `citation_id`（`tools_execution.py:1747`），最终 handler 返回体见 `:1749-1760`（`summary/filters/query/results/total_results/citations`）。
- 送进模型上下文的文本：`utils/tool_result_formatter/dispatch.py:108-112` 的兜底分支取 `result_data["summary"]`——**`web_search` 不在 `TOOL_FORMATTERS` 表里**（`dispatch.py:118-152`），所以模型看到的即 `build_summary_text()` 的输出。
- 子智能体侧另有一套摘要逻辑：`modules/sub_agent/toolkit.py:326-332`。

**⑤ i18n key（后端文案）**

- 搜索错误/校验：`modules/i18n_messages/search_engine.py:8-100`（`search_engine.api_key_not_configured`、`api_request_failed`、`invalid_topic`、`time_limit`… 前缀统一 `search_engine.`）。文案里 **“Tavily API 密钥未配置”是硬编码品牌名**（`:9`）。
- 网页提取：`modules/i18n_messages/modules_misc.py:190`（`modules_misc` 内 web 相关）、`:233-235`（`webpage.method_tavily`）。
- 保存网页密钥缺失：`modules/i18n_messages/tools_execution.py:354-356`（`tools_exec.search_quota_exhausted` 在 `:338`）。

**⑥ 前端渲染**

| 组件 | 位置 | 说明 |
|---|---|---|
| 渲染分发 | `static/src/components/chat/actions/toolRenderers.ts:83-86` | `name === 'web_search'` → `renderWebSearch()` |
| **`renderWebSearch()`** | `toolRenderers.ts:271-310` | 直接消费 `result.query / filters / total_results / results[]`（`title/url`），**不消费 `content/score/domain`** |
| `renderExtractWebpage()` | `toolRenderers.ts:312-329` | 消费 `content` / `url` |
| filter 文案函数 | `static/src/utils/chatDisplay.ts:328`（topic）/`:333`（time）/`:356`（domains） | — |
| 引用芯片 | `static/src/components/chat/citationChips.ts:144-160`（`collectConversationCitations`）、`:190` | 扫描 web_search/extract_webpage 的 source annotation |
| 工具名→图标/文案映射 | `static/src/utils/icons.ts:100`、`stores/monitor.ts:98`、`utils/chatDisplay.ts:16,45,72`、`chat/MinimalBlocks.vue:649`、`utils/avatarFace.ts:4` | 均为 `web_search` 键 |
| i18n（前端） | `static/src/locales/en-US/toolResults.ts:50`（`labels.resultCount`）、`:219`（`noSearchResults`）、`:295,324`（running/completed） | — |
| 设置页 UI | `static/src/components/settings/tabs/SearchTab.vue`（全文 210 行） | Tavily key + 白名单直提 |

> 前端 `renderWebSearch` **只用到 `title`/`url`**，对多服务商相对友好；真正的适配压力在后端的**参数构造**与**结果归一化**。

## B.2 结果字段 / i18n 的耦合点（多服务商会碰到的）

1. `filters` 结构与前端强耦合：前端 topic/time/domains 依赖 `filters.topic / time_range|days|start_date+end_date / include_domains`（`chatDisplay.ts:328-363`）。**各家搜索服务的参数名不同**，必须在归一化层映射回这套内部 filters。
2. `_build_payload()` 是 Tavily 专属（`search_depth: "advanced"` 等），且**校验规则也内嵌其中**（时间参数互斥、`days` 仅 news、`country` 仅 general、`include_domains` ≤ 300）——这些规则**部分来自 Tavily 语义**（如 `country`/`topic`），换成 Brave/Exa 后不一定成立。
3. `score` 字段只有 Tavily 给；Brave 原生 SERP 无 score（第三方对比资料，见来源标注），归一化需给默认值（现状 `_format_results` 用 `result.get("score", 0)`，可容忍）。

## B.3 配置读取：Tavily key 存哪？

**三条来源、运行时按优先级解析**（`search_engine.py:22-38`）：

```
优先级 1：personalization.json 的 "tavily_api_key"   ← 设置页 UI 写入（推荐）
              │  读取：modules/personalization_manager.load_personalization_config(data_dir)
              │
优先级 2：环境变量 AGENT_TAVILY_API_KEY              ← config/search.py
              │  TAVILY_API_KEY_ENV_NAME = "AGENT_TAVILY_API_KEY"（config/search.py:5-6）
              │  该 env 可由 .env 或 settings.json 的 search.tavily_api_key 注入
              │  （config/__init__.py:89-90 的 _LEGACY_MAP：
              │     "search.tavily_api_key" → "AGENT_TAVILY_API_KEY"，
              │     "search.tavily_api_key_2" → "AGENT_TAVILY_API_KEY_2"）
              ▼
占位符兜底：值为空或 == "your-tavily-api-key" 时返回“密钥未配置”（search_engine.py:91-96）
```

- key 的 personalization 注册：默认值 `personalization_manager.py:112`，sanitize `:796-798`（trim + 512 上限）。
- 前端三处同步：接口 `stores/personalization.ts:117`、默认值 `:336`、sanitize `:578-579`。写入走 `SearchTab.vue:41`。
- **权限线**：`SearchTab.vue:14` 计算 `canEditTavilyKey = isHostMode || isAdmin`——docker/web 多用户模式仅管理员可见/可改（与 provider 管理同一权限思想）。
- 使用点：`search_engine.py:91`（search）、`tools_execution.py:1777-1784`（extract）、`:1825-1836`（save）。

## B.4 【结论 B】抽象「搜索 provider 注册表 + 各家 adapter + 归一化层」改造清单

### 建议的目标架构（与 provider 体系同构，便于复用既有范式）

```
config/search_providers.json            # 静态目录（id/name/auth/key_url/param_map/capabilities）
        │
modules/search_engine.py
  ├─ SearchProviderRegistry            # 目录加载 + 连接状态（可从 personalization 读各自 key）
  ├─ SearchAdapter (Protocol/base)     # 每家的 build_payload() / parse_response() / auth_headers()
  │     ├─ TavilyAdapter   （现状逻辑平移）
  │     ├─ BraveAdapter    （原生 SERP，无 score/content，需二次抓取）
  │     └─ ExaAdapter / ... 
  └─ normalize(raw, provider) -> 统一结构 {query,results[],filters,total_results,timestamp}
                                   （即复用 _format_results 的输出契约）
```

**核心原则（对齐本仓库既有风格）**：**保持 `_format_results()` 的输出契约不变** → 前端 `renderWebSearch` / citation 链路 / `build_summary_text` 全部零改动。

### 具体文件清单与改造建议

| # | 文件 | 改动类型 | 说明 |
|---|---|---|---|
| B-1 | **新增 `modules/search_providers/` 包** | 新增 | 一家一 adapter：`tavily.py` / `brave.py` / `exa.py` …，统一 `build_payload()`、`auth_headers()`、`parse_response()` 三方法；建议先抽一个 `base.py` 定协议 |
| B-2 | `modules/search_engine.py` | **大改** | ① `search()` 里写死的 `self.api_url`（`:47`）与 `Authorization` 头（`:121-131`）改为 adapter 提供；② `_build_payload()`（`:359-536`）拆成“通用校验（时间互斥/域名数量）”+“provider 专用映射”；③ `_format_results()`（`:163-189`）升级为 `normalize()`，per-provider 解析 |
| B-3 | `SearchEngine.__init__`（`:42-60`） | 小改 | 增加 `provider_id` 概念（或从 personalization 读当前选中服务商）；`core/main_terminal.py:132` 的实例化点同步 |
| B-4 | `modules/search_engine.py::resolve_tavily_api_key` | 改名/泛化 | → `resolve_search_api_key(provider_id, prefs, data_dir)`，各家 key 独立字段 |
| B-5 | `config/search.py` | 小改 | 增加 `/models` 式的多 provider env 名映射（`AGENT_BRAVE_API_KEY` 等），或直接由 personalization 承接 |
| B-6 | `config/__init__.py::_LEGACY_MAP`（`:89-90`） | 小改 | 若允许 settings.json 配置各家 key，需补映射条目 |
| B-7 | **`modules/personalization_manager.py`** | 小改（**双注册**） | 新增 `search_provider`（选中服务商 id）、`brave_api_key`/`exa_api_key`…：① `DEFAULT_PERSONALIZATION_CONFIG`（`:72` 起，tavily 在 `:112`）；② `sanitize_personalization_payload`（`:268` 起，tavily 在 `:796-798`）。**漏一处会静默丢弃**（`AGENTS.md:678`） |
| B-8 | `static/src/stores/personalization.ts` | 小改（三处同步） | 接口 `:117`、默认值 `:336`、sanitize `:578-579`（对齐 `AGENTS.md:424` 的“三处”约定） |
| B-9 | `static/src/components/settings/tabs/SearchTab.vue` | 中改 | 从“单 key 输入”扩为“服务商选择 + 各家 key”；权限线沿用 `canEditTavilyKey`（`:14`） |
| B-10 | `modules/i18n_messages/search_engine.py` | 小改 | 文案去 Tavily 化（`:9` “Tavily API密钥未配置” → 通用/带服务商名）；新增选择服务商相关 key。**注意双语补齐** |
| B-11 | `modules/i18n_messages/tools_execution.py:354-356` | 小改 | 同上（“Tavily API密钥未配置，无法保存网页”） |
| B-12 | `core/main_terminal_parts/tools_execution.py:1777-1784, 1825-1836` | 小改 | `resolve_tavily_api_key(_prefs)` 调用点改为按当前服务商解析 |
| B-13 | 工具 Schema 描述 | 小改 | `search_web_tools.py:94-143`（“当现有资料不足…”）、`file_tools.py:274`、**`modules/sub_agent/toolkit.py:112/113` 的“（Tavily）”** ← 子智能体侧描述是重复文案，容易漏改 |
| B-14 | 前端 `toolRenderers.ts` / `citationChips.ts` / `chatDisplay.ts` | **无需改**（推荐） | 只要后端保持 `filters` 与 `results[]` 契约不变 |
| B-15 | `AGENTS.md` | 文档 | 新增一节“多搜索服务商”，固化硬约束（如“归一化输出契约不可变”） |

### 关键设计判断

- **必须保留的内部契约**：`{query, filters{topic,time_range|days,start_date,end_date,country,include_domains}, results[{index,title,url,domain,content,score,published_date}], total_results, timestamp}`。前端与 citation 全依赖它。
- **各服务商能力差异需显式建模**：Tavily 独有 `topic/news/finance` 与 `country`；Brave/Exa 未必支持 → 要么在 adapter 里降级（忽略/映射），要么在 catalog 里加 `capabilities` 声明，前端据能力灰掉对应控件。这是最容易出“参数被静默忽略”问题的地方。
- **配额口径**：`usage_tracker` 的 `search` 计数是“每次 web_search 调用 +1”（`main_terminal.py:517-529`），与具体服务商无关 → **无需改**；但若某家按 token/结果数计费，需另行考虑（当前无此维度）。
- **超时/错误码**：`search()` 里 `response.status_code != 200` 与 timeout 分支（`:133-155`）通用，可保留；错误文案 i18n key 复用。

## B.5 ⚠️ 对外部产品的事实（与代码无关，仅备查）

- Brave Search API 返回**标准 SERP JSON**（links/snippets，无 LLM 优化格式与 score），与 Tavily 的“为 LLM 优化、带 relevance score/raw content”定位不同 —— 来源：第三方对比文章 `firecrawl.dev/blog`、`brave.com/learn`、`alphacorp.ai/blog`（第三方，非官方）。
- 含义：接入 Brave 类服务时，**`content`/`score` 字段需自行补全或降级**，模型侧摘要质量会下降，可能需要在归一化层做“按需对 top-N 结果二次抓正文”的增强。

---

# C. 网页提取白名单联动分析（`modules/webpage_extractor.py`）

## C.1 结构

| 层 | 位置 | 说明 |
|---|---|---|
| 内置白名单常量 | `webpage_extractor.py:28` | `BUILTIN_DIRECT_EXTRACT_DOMAINS = ("github.com",)` |
| **Tavily 云端提取（回退层）** | `:40-90` `tavily_extract()` | POST `https://api.tavily.com/extract`（`:58`，写死） |
| 格式化（旧路径） | `:93-136` `format_extract_results()` | 消费 `results[].raw_content` / `failed_results` |
| 白名单解析 | `:161-178` `resolve_direct_extract_config(personalization)` | 从 personalization 读 `webpage_direct_extract_enabled` / `_domains`，合并内置域名 |
| 命中判定 | `:180-192` `is_whitelisted_url()` | 精确或子域名后缀匹配 |
| GitHub 专项直链 | `:194-232` | jsDelivr CDN → GitHub API 备用 |
| 通用直提 | `:235-252` `trafilatura`（可选依赖） | — |
| 直提主流程 | `:254-279` `_direct_extract()` | 返回 `(content, method)` |
| **统一入口** | `:295-334` `extract_single_url()` | 白名单直提优先 → **失败/未命中回退 `tavily_extract()`**（`:326`） |
| 批量入口 | `:336-368` `extract_webpage_content()` | 逐 URL 调 `extract_single_url` |
| personalization 注册 | `personalization_manager.py:109-110`（默认值）、`:776-794`（sanitize） | 双注册已到位 |

## C.2 搜索多服务商后，extract 是否要联动？

**结论：不强制联动，但存在两处“隐性绑定”需要决策。**

1. **回退层写死 Tavily**（`webpage_extractor.py:58` + `:326`）。若用户只配了 Brave 而不配 Tavily：
   - 白名单直提（GitHub/trafilatura）不受影响；
   - **命中白名单但直提失败、或未命中白名单的 URL → 提取直接失败**（`api_key` 为空时 `tavily_extract` 返回 `webpage.api_key_missing`，`:54-55`）。
   - 是否要为 extract 也做 adapter（Brave 无 extract 端点，需换 Firecrawl/Exa/自建）取决于产品定位。**最小改动方案**：在设置页说明“未配置 Tavily 时仅白名单域名可提取”，不改代码。
2. **白名单域名列表本身与搜索无关**（它是“直提免配额”优化），**不需要**按搜索服务商变更。
3. **Tavily key 是两个能力的共用凭证**：`web_search` 与 `extract_webpage` 都通过 `resolve_tavily_api_key` 取同一 key（`tools_execution.py:1783/1836`）。若 B 方向让“搜索服务商”与“Tavily”解耦，需要明确：**Tavily key 是否仍作为 extract 的独立凭证保留**。建议保留（否则 extract 回退层会失效）。

**改造清单（仅当决定联动时）**：

| # | 文件 | 改动 |
|---|---|---|
| C-1 | `modules/webpage_extractor.py` | 把 `tavily_extract()` 抽象为 `providers/extract_*.py` adapter，`extract_single_url()` 的 `:326` 回退改为“按配置选 extract provider” |
| C-2 | `tools_execution.py:1783/1836` | key 解析按 extract provider |
| C-3 | `personalization_manager.py:109-112` | 新增 `extract_provider` 等键（**双注册**） |
| C-4 | `modules/i18n_messages/modules_misc.py:233-235` | `webpage.method_tavily` 已是按方法名分发的 key，新增方法只需补 `webpage.method_<name>` 双语 |

> `AGENTS.md:673` 明确硬约束「统一入口是 `extract_single_url()`，不要绕过单写 tavily 路径」——任何 extract 联动改造都应在这一个入口内完成。

---

# D. 改造点清单汇总（文件级 · 可直接当作 checklist）

## A 方向（Provider）

| id | 文件 | 动作 | 量级 |
|---|---|---|---|
| A-1 | `config/providers_catalog.json` | 加套餐条目（OpenAI 兼容）/ Anthropic 套餐条目 | 小 |
| A-2 | `static/icons/providers/<icon>.svg` | 补图标 | 小 |
| A-3 | `modules/provider_manager.py::connect`（`:266-340`，目录分支 `:278-287`，headers `:305-308`） | 目录分支支持条目级 `headers` 与自定义鉴权形态 | 中 |
| A-4 | `modules/provider_manager.py::_fetch_models`（`:394-428`） | 鉴权头不再写死 Bearer；支持无 `/models` 套餐的静态发现 | 中 |
| A-5 | **新增 `utils/api_client/anthropic/`**（translate + mixin） | Anthropic Messages 请求通道（对标 `responses/`） | **大** |
| A-6 | `modules/modelsdev_registry.py:47` | `SUPPORTED_PROTOCOLS` 加入 `anthropic_messages` | 小 |
| A-7 | `utils/api_client/chat_mixin.py:63-80` | 增加 anthropic 分发分支，移除报错 | 中 |
| A-8 | `static/src/components/settings/tabs/providers/ConnectDialog.vue` | 套餐鉴权表单（如需自定义头/字段） | 中 |
| A-9 | `server/providers.py` | 若加“静态模型清单”字段，`connect` 契约与断言同步 | 小 |

## B 方向（Search）

| id | 文件 | 动作 | 量级 |
|---|---|---|---|
| B-1 | **新增 `modules/search_providers/`** | adapter 包（base + 各家） | 大 |
| B-2 | `modules/search_engine.py` | 去写死 url/auth；`_build_payload` 拆分；`_format_results` → normalize | **大** |
| B-3~B-4 | `modules/search_engine.py` | provider 概念 + `resolve_search_api_key` | 中 |
| B-7 | `modules/personalization_manager.py` | 新键**双注册** | 小 |
| B-8 | `static/src/stores/personalization.ts` | 三处同步 | 小 |
| B-9 | `SearchTab.vue` | 服务商选择 UI | 中 |
| B-10~B-11 | `modules/i18n_messages/search_engine.py`、`tools_execution.py` | 文案去 Tavily 化 + 双语 | 小 |
| B-12 | `tools_execution.py:1777,1825` | key 解析调用点 | 小 |
| B-13 | `search_web_tools.py`、`file_tools.py:274`、**`sub_agent/toolkit.py:112`** | 工具描述 | 小 |
| B-14 | 前端 renderer | **无需改** | — |

---

# E. 风险与注意事项

1. **【最高风险】Anthropic 通道是真·新增能力，不是“改配置”。** `chat_mixin.py:70-80` 的拒绝 + 仓库零 `/v1/messages` 代码，意味着 A-2 情形一旦被理解为“加个 catalog 条目就能连 Claude Code 式套餐”，会直接踩空。必须先做 ①请求层。
2. **【容易漏】`connect()` 的目录分支不读条目级 `headers`**（`provider_manager.py:278-287` vs `:305-308`），且 `_fetch_models` 鉴权头写死 Bearer（`:403-404`）。任何需要非 Bearer 鉴权的套餐都会在“拉模型”这一步就失败。
3. **【容易漏】子智能体侧工具描述是独立重复文案**（`modules/sub_agent/toolkit.py:112-115`），与主终端 `search_web_tools.py` 不同步就会出现“主/子智能体描述不一致”。
4. **【契约风险】多服务商改造中最大的隐性破坏面是 `filters` 与 `results[]` 契约**。前端 `renderWebSearch`（`toolRenderers.ts:271`）、filter 文案（`chatDisplay.ts:328-363`）、citation（`citationChips.ts:144`）都直接消费；一旦归一化层输出漂移，前端静默显示异常。
5. **【静默失败】personalization 新键必须双注册**（`AGENTS.md:678`、`personalization_config_whitelist.md` 记忆），否则保存后**不报错但被丢弃**——B-7/B-8 的典型坑。
6. **【能力语义差异】各搜索服务的参数集不同**（Tavily 的 `topic=news` / `country` 是 Tavily 语义）。若统一走一套校验（`_build_payload`），可能在别的服务上“参数被忽略而无提示”。建议引入 `capabilities` 声明。
7. **【法务/ToS 风险（外部信息，非代码）】** 阿里云百炼 CodingPlan 官方 FAQ 明确“严禁用于后台自动化批量调用、多设备共享等违规场景”（来源：阿里云官方帮助中心）。把个人订阅套餐直连进 Agent 产品需评估合规；本文档不构成法律意见。
8. **【信息时效】三家套餐的 base_url/协议/模型清单变动频繁**（第三方资料 2026 年内多次改版）。实现时请以各家官网当次文档为准，不要把本文档 §A.5 的外部信息当权威。
9. **【不可动的既有硬约束】**（改动前务必读 `AGENTS.md`）：
   - `AGENTS.md:709`：`parse_models_payload` 保持纯净，过滤不下沉到解析层；Anthropic/Google “不做适配”。
   - `AGENTS.md:673`：extract 统一入口 `extract_single_url()`，不得绕过直写 tavily 路径。
   - `AGENTS.md:713`：provider 注册表全局单例，用户级 key “改动深，勿擅自做”。
10. **【对称性缺口】** `config/providers_catalog.json` 里的 `models_response` 字段是**死字段**（无读取点）；不要误以为它能解决“非标准 `/models` 响应”。同理，套餐若不提供 `/models`，当前**没有**静态模型清单字段可依赖。
11. **【验证状态声明】** 本任务为**只读代码分析**，我**未做任何功能验证**（未运行、未连接任何真实套餐/搜索服务）。上述“无需改代码”的判断（如 A-1 纯加条目）是**基于代码阅读的推断**，落地后需实测 `/models` 与鉴权行为才能确认；对外部产品 endpoint 的描述来自网络检索，未经实测。

---

# 附录：关键行号速查

```
providers_catalog.json        :2 _comment / :7 deepseek / :96 openai-codex / :150 ocgo(protocol_map)
provider_manager.py           :38 id 正则 / :59 parse_models_payload / :149 catalog_entries
                              :159 catalog() / :183-194 unsupported_protocol_count
                              :266 connect() / :278-287 目录分支 / :305-308 payload headers
                              :326 _fetch_models 调用 / :394-428 _fetch_models(写死 Bearer :403)
                              :430-534 get_profiles() / :459 resolve_protocol
modelsdev_registry.py         :38-47 NPM_TO_PROTOCOL/DEFAULT/SUPPORTED
                              :105-130 resolve_protocol / :135 get_model_meta / :195 refresh_cache
chat_mixin.py                 :63-68 responses 分发 / :70-80 anthropic|google 报错
profile_mixin.py              :76 api_protocol
server/providers.py           :32 catalog / :49 connect / :63 refresh / :73 disconnect
server/chat/settings.py       :299-309 协议互切锁
api_v1.py                     :752 api_protocol 下发前端

search_web_tools.py           :89 _build_search_web_tools / :94 web_search / :147 extract_webpage
file_tools.py                 :274 save_webpage schema
sub_agent/toolkit.py          :111 web_search schema / :112 “（Tavily）” / :326 子智能体摘要
tool_config.py                :26-29 TOOL_CATEGORIES["network"]
tools_execution.py            :1064 handle_tool_call / :1712 web_search / :1720 search_with_summary
                              :1733-1768 citation+summary / :1773 extract_webpage / :1825 save_webpage
main_terminal.py              :132 SearchEngine 实例化 / :517-529 record_search_call
search_engine.py              :22 resolve_tavily_api_key / :42-47 __init__+api_url
                              :62 search() / :163 _format_results / :191 build_summary_text
                              :233 search_with_summary / :359-536 _build_payload
config/search.py              :5-6 TAVILY_API_KEY_ENV_NAME / TAVILY_API_KEY
config/__init__.py            :89-90 _LEGACY_MAP(search.tavily_api_key)
personalization_manager.py    :72 DEFAULT / :109-112 webpage+tavily 默认值
                              :268 sanitize / :776-798 相关字段 sanitize
stores/personalization.ts     :117 接口 / :336 默认 / :578-579 sanitize
SearchTab.vue                 :14 canEdit / :41 保存 key

webpage_extractor.py          :28 内置白名单 / :40 tavily_extract / :161 resolve_direct_extract_config
                              :180 is_whitelisted_url / :254 _direct_extract
                              :295 extract_single_url(回退 :326) / :336 extract_webpage_content
toolRenderers.ts              :83-86 分发 / :271-310 renderWebSearch
citationChips.ts              :144 collectConversationCitations
chatDisplay.ts                :328/:333/:356 filters 文案
```
