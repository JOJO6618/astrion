# 首轮保留项复核与待定清单

基线 `c14aef0a` 的 [4,048 个文件台账](../2026-12-20_死代码清理/inventory.tsv) 与[首轮清理记录](../2026-12-20_死代码清理/README.md)已随 `89f08d6f` 提交。[Tauri 退役](../2026-12-20_Tauri退役/README.md)在同一工作树，尚未提交。以下均为调查意见，未删除其他候选或改动审核、终端、上传和历史回放逻辑。

证据分三档。**实测**指实际执行过的用例或样例。**源码确认**指从入口能确定的行为。**候选**指当前仓内未找到有效使用方，对外调用、私有脚本和未经检查的用户数据仍可能改变结论。[逐符号表](symbols.tsv)列出三组原始扫描的 499 条线索，按 `c14aef0a` 标原始行号，包含已处理和误报项。正文行号以本次工作树为准。

## 建议的决定顺序

| 编号 | 建议 | 范围与主要风险 |
| --- | --- | --- |
| A | 优先补接 | 目标与工作流的主动审核。模型可用时仍会因缺取证执行器而停住。保留默认只读模式和自动审批。 |
| B | 优先清理 | 聚焦空请求、文件树空刷新、打不开的文件菜单、无调用的旧聊天操作和旧配额提示。第一步保留后端兼容字段和端点。 |
| C | 可清理 | 六个无映射的监控场景与隐藏的 Python 窗口，五个无仓内调用的 Rust 包装。Windows 键盘旧分支单独做原生验证。 |
| D | 需要选用途 | 独立 `/terminal` 仍发布。无独立使用需求时建议退役，否则迁到当前 REST 通道。 |
| E | 建议移出产品目录 | 两个移动布局演示、语音诊断页、闲置图标和旧 Ink 源码。演示页与图标路径变化会影响直接访问者。 |
| F | 先保留 | 四个有契约测试的 API、旧工具历史展示、旧追加动作、跨平台实现、第三方技能及测试材料。旧类型先验证兼容范围。 |

## A　两个主动审核入口缺少取证执行器

**源码确认。** `backend-rust/src/main.rs:111–116` 在正式入口创建 `WorkflowRuntime` 并调用 `with_goal_reviewer`。全仓搜索和 CodeGraph 影响查询均只找到两个注入方法的定义。两处 `evidence` 都是私有字段，构造时为 `None`，只有各自的注入方法会设置它。

| 入口 | 模式来源 | 走到审核时的结果 |
| --- | --- | --- |
| 目标审核 | `ReviewAgentsTab.vue:110–116` 允许打开主动模式，`web_assets/personalization/schema.rs:90–98` 接受 `active`，`goals/mod.rs:199` 在目标启动时保存，默认 `readonly` | `runtime/goals.rs:22–23,164` 仅调用 `GoalReviewer::new`。`goals/review.rs:48–55,80–83` 在选择模型前返回配置阻塞，`goals/turn.rs:158` 转入 `Blocked`。 |
| 工作流审核 | `workflow/workflowModel.ts:134` 新建默认 `active`。`workflows/definition.rs:213–215` 解析 YAML 时只有显式 `readonly` 关闭主动模式 | `runtime/workflow.rs:47–53,379–405` 先选模型，再把空执行器传入审核。`workflows/reviewer.rs:65–66` 返回 `Unavailable`，`workflows/state/advance.rs:176–184` 保存阶段报告，停在待审核节点。相同配置下重试仍缺执行器。 |
| 自动审批 | 独立的工具审批请求 | `runtime/approval.rs:641–642` 真实创建 `Evidence`，传给 `run_with_evidence`。此次缺口不涉及这条接线。 |

内置 `feature-development`、`bug-fix-triage`、`code-review-pipeline` 均明确为 `active`，且分别定义 1、3、2 个审核节点。影响发生在实际到达审核节点时。`research-report` 显式 `readonly`，不会触发这一缺失条件。

**实测。** 下面 3 项离线 Rust 用例通过。`test/2026-11-24_Rust后端/workflow_contract.rs:532–609` 明确断言不传执行器时返回不可用，模拟上游没有收到请求，传入测试执行器后才完成取证并通过。另两项验证只读审核。目标主动模式依据源码判断，未对真实账户运行目标或工作流。

```bash
cargo test --offline --locked --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib -- \
  active_review_waits_for_a_trusted_read_only_executor \
  readonly_review_needs_a_real_report_tool_from_upstream \
  goal_review_replays_reminder_and_settles_each_round_from_catalog_profile --test-threads=1
```

建议复用 `runtime/review_evidence.rs` 的只读执行能力。现有 `Evidence::new` 依赖具体 `Approval`，需按本次任务绑定工作区、工作树、对话与远程身份，保留只读、取消和回收约束。增加经正式启动装配进入审核节点的回归，覆盖有无执行器、只读、主动、暂停与远程断开。不要把主动模式静默切换到只读。

## B　沿首轮移除的 11 个组件回查

从 `git show c14aef0a:static/src/components/<原路径>` 核对原事件、属性、依赖和样式，再查当前生产者与消费方。以下各项覆盖全部 11 个组件。

| 原组件 | 当前证据 | 建议 |
| --- | --- | --- |
| `panels/FocusPanel.vue` | `app/lifecycle.ts:74` → `app/methods/ui/socket.ts:361,402–406` → `stores/focus.ts` → `/api/focused`。`backend-rust/src/web_status/mod.rs:70,373` 固定返回空对象和零计数。初始化仍等待请求完成。 | 移除请求、store、映射、空面板事件、专属样式和多余状态。管理员策略与旧响应分开处理。 |
| `files/FileNode.vue` | `stores/upload.ts:106,188` 成功后可触发 `stores/file.ts:105` 请求 `/api/files`。`web_status/project_files.rs:31–34` 策略允许后也只返回空树且 `unavailable=true`。初始化 `treePromise` 已固定为空。 | 停止上传后刷新，清空树专用状态和不可达分支，再拆菜单。保留文件搜索、上传、待办和下载。 |
| `chat/actions/ActionSummary.vue` | 原按钮发出复制、应用、运行、下载事件。`app/lifecycle.ts:18–33` 仍注册 `stores/chatActions.ts` 依赖，现行 Pinia 映射、模板、监听器和字符串回调均未找到这些动作的外部调用。 | 去掉旧 store 与专用依赖注册。保留实际命令执行与代码块复制。 |
| `chat/actions/AppendPayloadAction.vue` | `ChatArea.vue:428,491,668,729,1419–1420` 仍有分组与普通两套 `append_payload` 和 `append` 展示。没有找到现行工具事件生产者。 | 暂留，按下方历史样例决定兼容处理。 |
| `chat/actions/ModifyDetailsAction.vue` | 旧 `modify.details` 展开列表与 `toggle` 回调无当前生产者，实际文件差异由工具结果展示。 | 组件外没发现另一个同类详情入口。保留 `edit_file`、工具差异、Git 和版本回溯。 |
| `chat/actions/ModifySummaryAction.vue` | 原 `modify` 占位与元数据不再由当前任务轮询生产。 | 无需再删除当前通用摘要或操作结果。 |
| `chat/actions/TextAction.vue` | `stores/chat.ts:348,372`、`app/methods/history.ts:187`、`chat/display.ts:185` 仍生成 `text`。 | 保留 ChatArea、Markdown、复制和流式块渲染。 |
| `chat/actions/ThinkingAction.vue` | `stores/chat.ts:293`、`app/methods/history.ts:166`、`chat/display.ts:169` 仍生成 `thinking`。 | 保留思考块、摘要、折叠和交错输出。 |
| `chat-mode/ChatChoice.vue` | 原组件只收选项、发 `update:modelValue`，样式局部生效。 | 未找到专用后端或持久化字段。现行选择器、模型与推理强度设置保留。 |
| `personalization/ExperienceOnboarding.vue` | 原四项 `fast / thinking / research / expert` 只发 `confirm` 与 `close`。未发现该组件自行写入的设置键或现行接收者。 | 不据模式名称清理通用配置。Asta 的 `AstaWelcome.vue` 是现行独立引导。 |
| `settings/tabs/providers/PillSwitch.vue` | 原组件只发 `toggle`，样式局部生效。 | 保留实际提供商开关、`UiSwitch` 和连接管理。 |

### 暂停开放的新手教程

`static/src/stores/tutorial.ts:39–49` 自 2026-09-24 起明确关闭教程，保留了 `agents_tutorial_completed_v1` 与 `agents_tutorial_version`。`app/methods/ui/tutorial.ts:5–13` 只把提示设为隐藏，即使开关改成 `true` 也没有打开路径。`App.vue:530–536` 仍挂载提示，唯一找到的 `startTutorial()` 调用来自提示的开始按钮。`stores/tutorial.ts`、`TutorialOverlay.vue`、`NewUserTutorialPrompt.vue` 和 `ui/tutorial.ts` 四个文件共 1,239 行，另有 `_overlays.scss:1875` 起的样式、多语言和散落的 `data-tutorial` 锚点。

源码明确写着暂时关闭，建议单独决定。若不再开放，可整套退役。若要恢复，需补上显示条件并重新核对移动端入口。此处不涉及 Asta 欢迎页或旧四模式偏好弹窗。无须清空用户原有的本地存储。

### 具体删除边界

- **聚焦。** `InputComposer.vue:870,956` 有事件和属性声明，未发现发出 `toggle-focus-panel` 的调用。`App.vue:251,308`、`ChatShell.vue:267` 仍传参。`ui/panel.ts:12–17,40–48` 只翻转 `rightCollapsed` 并可能调整 `rightWidth`。`rightCollapsed` 仅见旧切换器读取，`MobileOverlayTarget` 仍含 `focus`。移除前核对 `_right-panel.scss` 的 `.focused-files`、`.file-tabs` 及 `_overlays.scss` 的移动样式。保留 Git、终端共享宽度与窄屏逻辑。`block_focus_panel` 在 `PolicyApp.vue:369`、`admin_routes/policy.rs:22`、`web_status/preferences.rs:18` 有契约，建议先撤可见开关，兼容读取旧策略。
- **文件树和右键菜单。** `FileContextMenu.vue` 实际挂载在 `AppShell.vue:14`，`stores/file.ts:213–265` 的 `showContextMenu` 是唯一打开途径，未找到调用者。虚拟监控同名方法操作自己的模拟菜单。可删除树展开状态、专属菜单监听、`fileHideContextMenu` 和 Agent、Chat 两边的菜单参数。`app/watchers.ts:100–104` 将树转给 `monitorSyncDesktop`，移除前确保空树时默认桌面仍会初始化。保留 `todoList`、`fileFetchTodoList`。`test/2026-11-26_Rust工作区文件/file_api_roundtrip.py:225–226` 仍测两个旧 API，建议先保留接口形状。
- **操作与下载。** `copyActionContent`、`copyCodeBlock`、`applyActionContent`、`runCommand`、`downloadActionAttachment`、`downloadFile`、`copyText` 只有旧 store 内部调用或定义。`app/methods/resources.ts:158–199` 的 `downloadFile`、`downloadFolder`、`downloadWorkspacePath`、`downloadResource` 随菜单与旧 store 一并核对。`ShowFileCard.vue:374` 和 `quickdock/QuickDock.vue:428` 直接使用 `utils/downloadFile.ts`，须保留。`static/index.html:78–110` 的全局复制函数无仓内调用，现行入口为 `app/methods/ui/system.ts:84–118` 和 `lifecycle.ts` 的委托监听。保留 `/clear`、`executeSystemCommand`、`/api/commands` 及 `chatActions.loaderPoolEmpty`。
- **配额提示。** `AppShell.vue:8` 挂载 `QuotaToast`，`stores/ui.ts:179–193` 的唯一显示方法只找到 `app.ts:66` 映射。可连同计时器、旧 `.quota-inline*`、`.quota-grid`、`.quota-label`、`.quota-value`、`.quota-reset`、`.quota-toast*` 专用规则及 `useBrowserSurface.ts` 的对应匹配清理。`ToastStack.vue` 仍使用 `quota-toast-fade`。保留订阅额度、用量统计、CrossPet、Chat 与任务额度错误和目标重试判断。

### 历史追加动作的兼容边界

旧 `useLegacySocket.ts.backup:1417,1437` 监听 `append_payload` 和 `modify_payload`。现行 `conversation/bootstrap.ts:154–169` 分开重建历史和活动快照，`app/methods/history.ts:160–238` 将正文、思考和工具转为动作。Rust 活动快照来自 `web_status/bootstrap.rs:129–148`、`chat_mode/routes.rs:179–192`，现行写文件使用工具动作。

**实测。** 用 TypeScript 转译当前 `utils/responseBlocks.ts`，分别传入四种合成 `display_blocks`。`text`、`thinking`、`append`、`append_payload` 的类型都能透传，但额外的 `append.path` 不进入输出。未读取用户历史，不能证明真实旧档存在这种块。建议先用脱敏旧档验证，再决定删除两套展示或统一为兼容转换。`write_file.append`、记忆追加与 `chat_mode/tree.rs:325` 的同名消息树函数均应保留。

## C　监控动画、平台实现与 Rust 公共方法

### 动画与旧工具名

`app/methods/taskPolling/tool.ts:185–186` → `app.ts:167` → `stores/monitor.ts:375–387,674` → `MonitorDirector.playScene`。队列由 `TOOL_SCENE_MAP` 选场景，未找到手工写队列或第二个播放入口。对比全部映射与处理函数，映射目标均有实现。下列判断仅针对当前内置工具，保留历史工具的通用展示。

| 对象 | 证据和处理建议 |
| --- | --- |
| `focus`、`unfocus` | `MonitorDirector.ts:3166–3243`、`progressMap.ts:19–20` 和 `VirtualMonitorSurface.vue` 的聚焦菜单都没有映射入口。建议连同专用状态、菜单与翻译移除。 |
| `todoFinish`、`todoFinishConfirm` | `MonitorDirector.ts:3321–3335` 只有实现与别名，未映射。可移除。保留 `todo_create` 和 `todo_update_task` 的真实场景。 |
| `wait`、`sleep` | `MonitorDirector.ts:2908,3511` 为原实现与别名。实际工具 `sleep` 映射 `terminalSleep`，后者必须保留。 |
| `appendFile`、`genericTool` | 两者都不直接出现在映射值里。`modifyFile` 复用 `appendFile`，服务 `write_file` 与 `edit_file`。`genericTool` 是未知工具的后备场景。均保留。 |
| `create_folder`、`create_file`、`rename_file`、`delete_file` | 对应动画仍有旧名映射，当前 Rust 工具注册无这些内置工具。`web_assets/personalization/schema.json:147–156` 仍列名称，`toolRenderers.ts` 仍支持历史结果。核对旧名和扩展工具约定后再退役专用动画。`storage_stats` 的 `create_file` 是文件系统方法。 |
| `ocr_image`、`terminal_run`、`todo_delete_task` | 当前无同名内置工具。前两项分别与 `vlm_analyze` 和 `run_command` 共用场景，只考虑撤旧别名。`todoDelete` 仅由旧删除工具映射，可单独退役。`view_video`、`vlm_analyze` 与真实终端照常保留。 |
| Python 窗口与图标 | `VirtualMonitorSurface.vue:109–118`、`MonitorDirector.ts:149,2348` 和 `_virtual-monitor.scss:330–395` 仍有节点、桌面图标、锚点及样式。未找到显示该窗口的调用。手动监听只处理拖动、关闭及终端操作。可移除隐藏窗口与引用。图标仍参与桌面排列，是否去掉由视觉决定。 |

### Windows 迁入模块内部

`native/windows-helper/src/main.rs:53–69,82–98` 实际使用键盘监听、窗口校验、屏幕捕获、裁剪与编码。四个模块迁移时均保持原字节。以下两项只是后续候选。

- `keyboard.rs:9–17,98–106,117` 中 `take_bare_alt_menu` 原来只供 `89f08d6f:desktop/src-tauri/src/quick/input.rs:37` 调用。现行 Helper 仍记录 Alt 松开时间和前台窗口，但没有读取方。建议仅移除这段旧菜单抑制记账。保留双击 Alt 识别、组合键与鼠标打断、监听器回收。
- `keyboard.rs:106` 发送 `KeyEvent::Escape`，当前 Helper 仅转发 `Toggle`，Electron `quick/controller.js:222` 只消费 `toggle`。快捷窗 `QuickEntry.vue:251` 与截图 `capture-ui.js:35` 自行处理 Escape。建议先在 Windows 验证前后台快捷窗与截图取消，再决定移除未消费的通知。不能删除 Escape 的实际关闭逻辑。

### 九个未见仓内调用的公开方法

两个 Cargo 包均设 `publish = false`，仍可供仓外路径依赖直接编译。下表中的清理建议都以项目不承诺这些 Rust 库调用为前提。

| 方法与定义 | 调查结果 | 建议 |
| --- | --- | --- |
| `goals/review.rs:53` `with_evidence` | 主动目标审核安装取证执行器的入口 | 补接，见 A |
| `runtime/workflow.rs:51` `with_review_evidence` | 主动工作流审核安装取证执行器的入口 | 补接，见 A |
| `goals/mod.rs:287` `blocks_background` | 查询 `resumable()`。同文件 220 行的自动任务准入已直接阻止暂停与阻塞目标被唤醒 | 可删查询包装，保留准入判断 |
| `runtime.rs:308` `with_price_identity` | 当前从 `selected.price_identity` 构造模型配置，见 276 行 | 可删独立设值方法，保留身份字段和计价链 |
| `runtime.rs:595` `create_task_scoped` | 只转给 `create_task_scoped_with_receipt(..., None)`，`gateway.rs:472` 直接走后者 | 可删旧包装 |
| `net.rs:48` `display_url` | 直接返回 `url` 字段 | 可删 getter，保留代理解析 |
| `net.rs:213` `describe_current` | 拼接当前代理地址及来源，未见调用 | 可删描述函数，保留 `resolve`、错误诊断与客户端配置 |
| `goals/retry.rs:33` `from_details` | 支持结构化错误码、状态码和重试时长。`runtime/goals.rs:224,231`、`model/retry.rs` 目前主要用 `from_message` | 有独立语义。建议先定模型错误是否保留结构化字段，确定仅使用文本时再删 |
| `remote-device/src/catalog.rs:103` `clear_grants` | 按来源批量清除。正常单条撤权走 `catalog.rs:239`，忘记设备走 `identity.rs:127–130` 事务清空授权、身份和共享。断开连接也不等于忘记授权 | 目前没有批量清除入口。若不提供按来源清空，可撤此方法。保留正常单条撤权和忘记设备 |

### 明确保留的跨平台和框架代码

| 对象 | 使用依据 |
| --- | --- |
| `runtime/host_policy_setup.rs` 的 `Setup.resources` | 106、108 行分别传给 Linux 与 Windows 安装器。macOS 编译告警不代表可移除。 |
| `Diff::card` | `runtime/modify_history.rs:175` 实际生成留痕卡片。编辑归档编译单元单独告警。 |
| `copy_verified`、`summarize_local`、`patch_rows` | `runtime/remote_edit.rs:132–133`、`runtime/remote_child.rs:418` 和 `tools/edit_archive.rs:147` 仍使用。 |
| `ProcessSessions::active` | `remote_host.rs:215` 判断连接是否仍有活动。 |
| `from_request_parts`、8 个 `visit_*`、`deref`、`deref_mut`、`process_token` | Axum、Serde、Rust 解引用与 HTML 解析器的 trait 回调。 |
| macOS 的 `speechRequest`、`closeSpeech`、`macos_workspace.js` 的 `run` | Swift 原生导出与 C 桥、`native_actions/macos.rs:21` 嵌入的系统脚本入口。 |

## D　独立终端页面需要决定去留

`backend-rust/src/web_assets.rs:75,201`、`web_assets/static_file.rs:40` 和 `host_web.rs:273` 仍提供与保护 `/terminal`、`/static/terminal.html`。`desktop-electron/scripts/prepare_rust_backend.mjs:11` 也复制页面。`static/terminal.html:420,567–606,806` 依赖 CDN Socket.IO、`window.requestSocketToken()` 和一组订阅事件。`static/security.js:89–107` 请求 `/api/socket-token`。当前 Rust Host 没有匹配的 token 路由或 Socket.IO 服务，页面可返回并不保证会话可加载。未连接用户实际服务。

建议无独立窗口需求时撤页面、路由、装配清单及专用 token 函数，同步检查页面权限测试和 `test/2026-12-17_macOS原生语音输入/electron.cjs` 的页面依赖。保留通用 CSRF。若需要直接打开终端，建议复用 `TerminalPanel.vue:273,301` 的会话列表与输出轮询，保留工作区、对话身份和访问策略。`runtime/process_resources.rs:811–812` 已提供两个 REST 接口。`app/methods/ui/socket.ts` 仍负责初始化和状态轮询，不能整体删。

## E　独立页面、资源和存档

| 路径 | 判断 |
| --- | --- |
| `cli/legacy-ink-src/` | 10 个旧 Ink 文件。`cli/package.json:6–11` 使用 `bin/astrion` 和 `src/main.tsx`，`tsconfig.json:12` 只纳入 `src`。建议保留历史提交定位后撤出当前目录，同步 CLI 文档。 |
| `static/mobile-overlay-demo.html`、`static/mobile-overlay-fab.html` | 两份独立移动布局原型，未找到应用入口，桌面 staging 清单未收录。建议迁入测试示例目录。 |
| `static/voice_test.html` | Web Speech 诊断页面，`assets_contract.rs:253–256` 测试静态响应。可迁入测试目录并换测试样例，若保留直接访问用途则留原址。与 macOS 原生听写分开。 |
| `static/headless.html` | `backend-rust/src/main.rs` 直接 `include_str!`，保留。 |
| `static/src/desktop-startup/main.ts` | `vite.config.ts` → `scripts/build_desktop_startup.mjs:18` → `desktop-electron/src/startup-view.js:25`，独立构建入口，保留。 |
| `static/src/env.d.ts`、`components/input/ultraWrap.d.ts` | `tsconfig.json:22` 包含声明文件，`EffortSlider.vue:10,291` 使用 `ultraWrap.js`。保留类型支持。 |
| Electron preload 和直引脚本 | `browser/tabs.js:8` 指向 `passwords/page-preload.cjs`，`quick/controller.js:69` 和 `quick/capture.js:47` 注入各自 preload，`quick/capture.html:11–12` 引入 `capture-windows.js` 与 `capture-ui.js`。`update-policy-window.js` 与 `update-policy-ui/index.html:8` 加载 `app.js`。全部保留。 |
| Asta 角色 | `AstaShell.vue` → `AstaActor.vue` → `actor/client.ts` 通过 `new SharedWorker(new URL(...))` 加载 `worker.ts`，由 OffscreenCanvas 渲染。保留 `renderer.ts`、`poses.ts`、`programs.ts`、`shaders.ts` 和 `actorDock.ts`。首轮删除的 `headerEdge.ts` 是已撤下的顶部效果。 |

### SVG 图标

- 普通图标中 `flask-conical`、`folder-git-2`、`graduation-cap`、`mouse-pointer-click` 共 1,546 字节。`static/src/utils/icons.ts:17–54` 会把它们内嵌并生成变量，没找到实际界面选用这些名称。建议移出 glob 目录，保留设计素材。`UiIcon` 和 `ScheduleIcon` 允许动态名称，移前仍需检查运行数据或外部传入值。
- 提供商目录共 61 个 SVG。当前 `config/providers_catalog.json` 指向 17 个不同文件，均存在。`backend-rust/src/providers/catalog.rs:70–74,132–141,229–238` 由目录生成 URL，`ProviderIcon.vue` 按 URL 展示。另 44 个未配置文件共 66,665 字节，未在选定产品源码找到其完整文件名。建议移到备用素材目录或保留，节省空间有限。若外部依赖静态 URL，迁移会使链接失效。
- 首轮未命中的 23 个提供商图标为 `aihubmix-color`、`aihubmix`、`azure-color`、`bedrock-color`、`cerebras-color`、`cerebras`、`claude-color`、`deepinfra-color`、`deepinfra`、`doubao-color`、`fireworks-color`、`githubcopilot`、`google-color`、`huggingface-color`、`newapi-color`、`newapi`、`novita-color`、`novita`、`nvidia-color`、`ppio-color`、`qwen-color`、`vertexai-color`、`vertexai`。
- 本轮逐文件比对配置后补出的 21 个为 `anthropic`、`azure`、`bailian`、`bedrock`、`claude`、`deepseek`、`doubao`、`fireworks`、`gemini`、`google`、`huggingface`、`minimax`、`mistral`、`nvidia`、`openrouter`、`ppio`、`qwen`、`siliconcloud`、`together`、`volcengine`、`zhipu`。品牌词在源码出现不足以证明对应文件被选用。

## F　27 条固定 API 与独立维护代码

### 23 条确认有调用或生成入口

首轮检查 158 条固定路径，以下 27 条在选取的客户端范围内缺完整字面量。本表的路径均为完整 URL 路径，前端位置相对 `static/src/`。同一行列出的路径各计一次。

| 路径 | 使用位置与用途 |
| --- | --- |
| `/api/asta/avatar-poke`、`/api/asta/welcome/retry` | `components/asta/AstaShell.vue:78,117`，头像互动、重试欢迎消息 |
| `/api/asta/changes`、`/api/asta/messages`、`/api/asta/reset` | `stores/asta.ts:51,135,173,185,254`，统一封装增量、消息与重置 |
| `/api/asta/compress` | `components/asta/AstaSlashMenu.vue:62`，手动压缩 |
| `/api/asta/skills`、`/api/asta/tasks`、`/api/asta/workspaces` | `AstaSlashMenu.vue:307–314`，根据当前菜单拼接请求 |
| `/api/asta/notifications/claim` | `composables/useAstaNotifications.ts:12`、`desktop-electron/src/asta-notifications.js:29`，领取通知 |
| `/api/asta/open-file` | `components/asta/AstaMessage.vue:33`，打开文件 |
| `/api/host/workspaces/rename`、`/api/host/workspaces/set-default` | `app/methods/ui/hostWorkspace.ts:122,278`，在 Host 路径常量后拼接 |
| `/api/mcp/servers`、`/api/mcp/settings`、`/api/mcp/sync` | `components/settings/tabs/mcp/useMcpSettings.ts:57,101,136,154,187`，配置读取、创建服务与同步 |
| `/api/project-memory-migration/startup` | `stores/projectMemoryMigration.ts:3,64`，启动迁移提示 |
| `/api/project/app-icon` | `backend-rust/src/native_actions/routes.rs:204` 生成带应用标识和校验信息的图标 URL |
| `/api/remote/device/forget`、`/api/remote/device/pair`、`/api/remote/device/policy` | `components/settings/tabs/RemoteDeviceSettings.vue:36,90,95,204`，设备管理 |
| `/api/schedules/notifications/claim` | `desktop-electron/src/schedule-notifications.js:12,37`，领取定时通知 |
| `/api/schedules/preview` | `components/schedules/useSchedules.ts:95`、`SchedulesShell.vue:259`，预览执行时间 |

### 4 条未找到内置界面调用，建议保留契约

复查了 Web、CLI、Electron、Android Remote、Rust 内部、文档和测试中的完整路径与分段名称。未查用户日志、私有脚本或仓外客户端。测试能证明接口被定义及维护，无法证明实际外部访问量。

| 路径 | 功能与证据 | 建议 |
| --- | --- | --- |
| `/api/chat/memory` | GET/POST 管理 Chat 记忆，`chat_mode/routes.rs:28,89`，`chat_mode_contract.rs:966,987`、`preferences_web_roundtrip.py:27` | 保留。独立于 `/api/memory`，底层记忆也由 Chat 和 Asta 使用。 |
| `/api/conversations/statistics` | `web_conversations.rs:25,79–83` 返回工作区会话统计，`query_web_roundtrip.py:22` 覆盖 | 保留接口。若确认无脚本使用，可单独弃用。 |
| `/api/project-storage` | `project_storage.rs:97,142–162` 查询选定项目的占用，`project_storage_roundtrip.py:28` 覆盖 | 保留。与统计应用数据根的 `/api/storage-stats` 口径不同。 |
| `/api/remote/workspaces/verify` | `remote_host/sharing.rs:219–237` 提供远程工作区验证，`web_http_e2e.py:721` 覆盖。`remote_host/connection.rs:100` 直接使用同一底层验证能力 | 保留。即使以后撤 HTTP 入口，也要保留实际连接验证。 |

### 维护脚本与演示服务

| 文件 | 复核结果 |
| --- | --- |
| `scripts/mcp_demo_server.py` | 已用合成 stdin 消息执行 `initialize` 与 `tools/list`，返回 `echo_upper`、`add_numbers`。可迁入 MCP 示例目录。 |
| `scripts/mcp_calculator_server.py` | 同样实测返回 `calculator`。建议与上项一起作为示例维护，原路径可能存在于本地 MCP 配置。 |
| `scripts/desktop_update_policy_server.py` | `docs/desktop_update_policy.md:117` 的独立策略服务入口。保留。 |
| `scripts/start-sandbox-test-instance.cmd` | Windows 专用安装向导测试。第 37 行仍启动 `python -m server.app`，该入口随 `0256001c` 退出。建议迁移到独立 Rust Host 测试实例，保留隔离数据根、端口与 WSL 缺失场景。`backend-rust/src/process_runtime/windows.rs:21` 仍读取 `HOST_SANDBOX_WSL_DISTRO`。 |
| `desktop-electron/scripts/assemble_windows_delivery.py` | 校验 Windows 包与安装钩子、生成便携包和校验记录，见 `test/2026-11-13_WindowsElectron/README.md:72`。保留。 |
| `desktop-electron/scripts/build_windows.mjs` | 正式 Windows 构建入口。保留。 |
| `desktop-electron/scripts/dev_quick.mjs` | `desktop-electron/package.json:10` 的 `dev:quick`。保留。 |
| `desktop-electron/scripts/run_builder.mjs` | `desktop-electron/package.json:13–14` 的正式构建与目录包命令。保留。 |
| `desktop-electron/scripts/vendor_playwright_injected.mjs` | 独立更新 Playwright 注入脚本的生成器，见文件头与 `docs/native_browser.md`。保留。 |

### 第三方脚本、示例及历史测试

`agentskills/impeccable/scripts/live-browser.js` 是第三方浏览器注入脚本。按 ESLint 作用域和技能目录交叉搜索，以下 10 项未见从局部作用域外调用。建议保留上游原件，更新技能时统一对照。不要删除整个注入器。

| 位置与符号 | 判断 |
| --- | --- |
| 306 `cssId` | 仅本文件解构绑定闲置。`live-browser-dom.js:101,196,260,300` 有真实实现与调用。 |
| 1383 `configureModifierPillStyle`、1430 `bindConfigureModifierPillHover` | 样式与悬停辅助函数只见声明。 |
| 3129 `paramsPanelInner` | 3191 赋值，12393 清空，无读取。 |
| 5451 `scopeCssBlock` | 5474 自递归，无外层初始调用。 |
| 7004 `prevTarget` | 读取滚动目标后没有使用局部值。 |
| 9509 `commitAcceptedVariantToDom` | 未发现入口，不能据此删除仍在工作的变体交互。 |
| 10328 `loadPickPref`、10332 `savePickPref` | 只见偏好辅助函数声明。 |
| 13553 `highlightBold` | 只见局部格式化函数声明。 |

[逐符号表](symbols.tsv)的 499 行按以下范围归类，行数表示扫描线索，不代表待删代码量。

- Python 378 条。通过基线 AST 核对，315 条来自 314 个测试类和 `tearDownModule`。54 条 Manim 示例包括 40 个 `Scene`、12 个 `ThreeDScene`、1 个 `Animation` 子类和 `get_paragraph`。科学可视化的 7 个外部调用辅助函数保留。DOCX 的 2 个私有函数已在首轮处理。
- JavaScript 89 条。58 条来自历史实验、第三方压缩库及测试夹具。14 条为算法艺术模板，含 p5 的 `setup`、`draw` 与示例辅助函数。另有上表 10 条、macOS 脚本入口 1 条、Electron 首轮处理 3 条、旧 WebView2 脚本 3 条。历史测试按套件保留，未逐个在原运行环境执行。
- Rust 32 条。9 个公开方法见 C，6 个由首轮处理，12 个为框架回调或隐式解引用，5 个为测试入口。Android `settings.gradle.kts` 由 Gradle 加载，旧壳生成物见迁移表。动态 `--file-kind-*` 样式仍由 `FileChips.vue` 使用。

## 验证边界

本次只做代码追踪、可达性复核和定向测试。没有连接用户真实服务、读取私人对话、发起付费模型请求、在用户机器上安装客户端或发布版本。首轮未通过和未完整运行的测试仍按[首轮报告](../2026-12-20_死代码清理/README.md#未通过或未覆盖)记录，本轮的局部通过不覆盖这些缺口。
