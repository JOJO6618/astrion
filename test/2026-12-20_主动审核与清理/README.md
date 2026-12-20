# 主动审核接入与确认项清理

基线为 `cleanup/dead-code-20261220` 的 `14a7b8b5`。该提交只包含旧壳退役、迁移与上一轮复核记录。此前[候选报告](../2026-12-20_死代码复核/README.md)按当时状态保留。

## 主动审核

- 目标模式在 `goals/turn.rs` 从已保存的目标读取审核模式，`runtime/goals.rs` 为主动审核准备本轮取证执行器，审核重试复用同一目标。默认只读审核只看已有证据。
- `runtime/workflow.rs` 为主动审核节点绑定任务。网页直接启动工作流时，`workflows/routes.rs` 传入已认证的工作区身份，运行时只保存审核所需身份，不给主任务增加工具授权。绑定失败仍走不可用和保留阶段报告的分支。
- 目标、工作流和自动审批共用 `runtime/review_evidence.rs`。本机使用独立执行者、只读沙箱、受限网络和 60 秒命令上限，校验任务取消、工作区与执行根。已绑定远程目标走已有的远程只读执行和回收路径，位置有变化时拒绝旧请求。三类审核分别记录进度。
- Rust 内部调用有两处签名调整。`activate_workflow` 接收认证身份，`review_turn` 接收按审核模式创建审核员的函数。仓内调用与测试一并更新。仓外若直接按旧签名依赖源码，需要适配。

## 已按确认范围处理

| 范围 | 本次处理 | 保留内容 |
| --- | --- | --- |
| 聚焦与文件树 | 移除初始化空请求、上传后的空刷新、旧右键菜单、专属状态和样式 | 兼容 API 与旧策略字段、文件搜索、实际上传下载、待办、Git 和终端宽度 |
| 旧聊天动作与配额 | 移除旧 Pinia 依赖注册、复制和下载包装、旧配额提示及专用翻译 | 现行复制、`/clear`、通用 Toast、订阅额度、用量与历史动作展示 |
| 虚拟监控 | 移除 `focus`、`unfocus`、`todoFinish`、`todoFinishConfirm`、`wait` 和 `sleep` 旧处理器、隐藏的 Python 窗口及文件树专属刷新分支 | 当前 `sleep` 使用的 `terminalSleep`、编辑和 OCR 共用动画、默认桌面与 Python 图标 |
| Rust 方法 | 移除 `blocks_background`、`with_price_identity`、`create_task_scoped`、`display_url`、`describe_current`、`clear_grants` | 保留 `from_details`、逐条撤权与忘记设备的处理 |
| 教程 | 移除关闭的教程、锚点、语言包、启动调用和样式，修订依赖旧锚点的测试 | Asta 欢迎页及现有用户偏好数据 |
| 终端 | 移除独立 HTML、Socket.IO token 获取、旧页面路由与打包条目，阻止残留 HTML 通过静态路径重新开放 | 会话内终端及 REST 轮询、管理员终端策略、CSRF |
| CLI 与页面 | 移除旧 Ink 目录的 10 个文件。移动布局示例与语音诊断页移到 [demos](demos/)，逐字节对照原件 | 现有 opentui CLI、全部 SVG 资源及其他平台实现 |

## 已验证和仍需验证

- Rust 定向集 30 项通过，2 项默认忽略。其中真实 Vite 资源 HTTP 回归已另行运行通过，合计 31 项通过。`cargo check --tests`、Host 调试构建、管理员 HTTP 策略回归通过。包含登录前后检查、旧路径返回 404 和部署残留旧文件的用例。
- [审核集成测试](active_review.rs) 通过真实任务入口和回环模拟模型检查两种主动审核，包括命令请求、未配置进程服务的失败回填、后续审核结论与进度隔离。[作用域测试](review_scope.rs) 检查只读、受限网络、工作树、任务取消、缺失或跨工作区身份，以及网页任务不获得主工具授权。
- 原生 macOS Seatbelt 的读取成功与实际拒写未完成验证。外层沙箱报告 `Operation not permitted`。自动审批拒绝沙箱外运行，原因是无法确认间接文件、进程和网络副作用范围。旧自动审批测试还暴露了 `/var` 与 `/private/var` 路径别名差异，已调整目录比对，未在原生环境重跑。未做远程设备实链、付费模型、Windows、Linux 或界面视觉验收。
- Node 36 项通过，CLI 类型检查、前端构建和 i18n 审计通过。使用本轮调试二进制复跑 Electron 装配，142 条清单记录涉及 163 个去重资源，全部存在。162 个 SVG 与源文件逐字节一致，旧终端及三份演示页均未装入。
- `npm run lint` 仍因项目要求 0 告警而失败，0 错误、1,551 条格式告警。50 个修改后保留的前端脚本和组件按告警内容比较，修改前后各 60 条，新增 0 条。`git diff --check` 通过。

## 两个公开方法的最终决定

移除没有调用者的 `DeviceStore::clear_grants(source)`。仅移除方法，未修改已有授权记录。现有逐条撤权继续处理通知、暂停连接、相关子任务及浏览器资源。`cargo test --locked --offline --manifest-path backend-rust/Cargo.toml -p astrion-remote-device --lib` 的 19 项测试全部通过，含旧授权迁移和重开后分别撤销两条授权。

保留 `GoalFailure::from_details`，它能读取结构化错误对象中的状态码、服务商错误码、错误类型和重试等待秒数。当前实际调用继续使用 `from_message` 解析已格式化的错误。
