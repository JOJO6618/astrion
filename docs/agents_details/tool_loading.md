# 工具动态加载

## 对话状态与模型工具列表

创建主对话时，将用户选定的内置工具名写入 `metadata.tool_loading.deferred_set`。模型循环使用该会话快照。未启用加载的会话继续按原生工具列表工作。

`backend-rust/src/runtime/tool_loading.rs` 根据实际可声明的定义生成目录和工具列表。新协议在仍有可声明的延迟工具时提供两个入口。`load_tools(tool_names)` 可以一次加载多个定义。原生列表在同一压缩周期内不随加载成功而改变。冻结的系统目录按类别列出工具及用途。固定规则在 `prompts/main_agent/static.txt`，目录在 `prompts/main_agent/dynamic/tool_loading.txt`。冻结契约见 `docs/system_prompt_snapshot.md`。

`initial_exposed` 是首次声明的审计快照。`loaded` 记录本周期成功加载的名字，定义回执与状态在同一个 SQLite 提交中保存。重复加载全部已加载的目标时，返回失败和正确调用方式。`promoted` 记录历次压缩提升的名字。`pending` 为选定集合中尚未加载或提升的名字。

## 执行和显示

遵循根目录 `AGENTS.md` §5.6 和 §13。模型收到的 `load_tools` 成功回执先说明加载状态和调用方式，再用一个 `json` 代码块提供加载器返回的完整 `tools` 数组。`backend-rust/src/model/tool_results/sources.rs` 对整个数组使用 `serde_json::to_string_pretty`，保留两空格缩进、字段顺序、各工具外层结构、扩展字段及嵌套参数。不得拆成多个单行对象。历史回放与首次输出一致，存储和加载状态检查仍读取原始回执。

`call_loaded_tool` 接受本轮有完整原生声明的目标，以及当前周期已经加载且仍可用的按需工具。原生工具直接按名称调用即可；模型沿用包装入口时也执行同一目标，包括压缩后已提升的工具。`arguments` 按定义填写业务参数对象。入口也识别包含单个对象的 JSON 字符串，允许最外层包一对 Markdown 围栏（无语言或 `json`）。嵌套业务字符串按原文传递。目标参数形状错误按调用 ID 回填。

加载器回执保留完整业务 schema，只从顶层 `properties` 和 `required` 移除展示用的 `intent`。开启工具意图时，入口在外层声明并要求 `intent`，取值描述目标操作。关闭时省略。目标工具的类别开关、当前权限、审批、沙箱和单独成批等原有规则继续生效。默认类别开关只改变执行许可。开启「禁用工具时不注入」时同时过滤声明。MCP 服务名单和发现缓存仍按原机制生效。

聊天工具卡、运行中快照和聊天历史按实际目标工具名及业务参数显示。结果透传给原渲染器。完整对话回顾按原始调用生成，模型通过包装入口调用时，回顾保留 `call_loaded_tool` 及其外层参数。模型回放保留原函数名、参数和调用 ID。

## 压缩和兼容

提交实际发生的深压缩、手动压缩或浅压缩时，把 `loaded` 并入 `promoted`，再清空 `loaded`。之后每轮按原生定义声明可用的已提升工具，冻结目录只列仍需按需加载的工具。后续压缩继续累积。摘要用真实工具名记录操作、结果和待办，区分加载成功和执行成功。

旧格式启用加载的会话缺少 `promoted` 数组，在原冻结上下文中继续使用逐工具占位和直接调用。首次成功压缩时进入新版并提升已加载项。未启用的旧会话不会因压缩而开启加载。

## 添加工具与回归

更新 `backend-rust/src/web_assets/personalization/schema.json` 的注册表，核对工具类别、权限、意图、后端结果及前端 renderer。类目通过 `/api/personalization` 提供给设置页，双语类目键为 `personalization.toolLoadingCat.<key>`。子智能体管理沿用 create/send/status/stop/terminate/answer 工具族，保留 `terminate_sub_agent` 作为终结入口。

HTTP 回归覆盖 `test/2026-11-27_Rust内置网页工具/`、`test/2026-11-27_RustAgent设置生效/` 和 `test/2026-11-30_工具禁用与稳定注入/`。
