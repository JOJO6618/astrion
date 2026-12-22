# 公共执行层契约

本文保留 2026-11-07 的 Python 公共执行层契约及后续 Rust 附件说明。旧 Python 路径可在 `fb0a27032` 查阅。当前本机执行参见 `backend-rust/src/{runtime,process_runtime,tools}/`，当前 Remote 实现见 [Astrion Remote](astrion_remote.md)。早期实验、命令及证据见 `test/2026-11-07_公共执行层/`。

## 早期执行层验证与设计

本契约验证了共享执行资源、默认本地后端及独立进程驱动。Rust Host 的手机网页中转、Relay 部署与设备配对见 [Astrion Remote](astrion_remote.md)。电脑间的 RemoteExecutionBackend 和 Runner 执行通道仍待实现。

被控端在侧边栏工作区菜单选择「设置为远程工作区」，发布已有的本地工作区。控制端按设备查询已开放的工作区。关闭后从目录移除，重新开放同一登记项保留共享身份。连接设计以对话为单位选择目标，控制端负责模型、审批、对话和上下文。目标机上的项目可以独立存在。

网页接入使用用户自行部署、受信任的 TLS 中转；中转可见其处理的网页内容。Runner 通道后续采用端到端加密。macOS、Linux、Windows 按现有平台隔离整体设计，不把某一平台的测试当成三平台验收。

## 资源与所有权

- `modules/execution_plane/base.py` 定义 `ExecutionBackend`；`files.py`、`protocols.py` 定义显式子协议。禁止万能 `__getattr__` 代理隐藏协议缺项。
- `get_execution_backend(owner)` 返回已绑定后端；仅旧 owner 缺失后端时惰性创建 `LocalExecutionBackend(owner)` 并缓存。后端报错、能力缺失或返回拒绝时不得改用控制端资源。
- `MainTerminal` 默认绑定真实 `LocalExecutionBackend(self)`，Host 通过公共边界装配本机资源。
- Local 适配器只保存 owner，按需获取资源，构造时不创建终端或进程。owner 的资源可以在生命周期中更新。
- `create_local_resources(project_path=..., data_dir=...)` 可独立构造 FileManager、TerminalOperator、TerminalManager、BackgroundCommandManager，再交给 Local 适配器；无需 MainTerminal、Flask、APIClient 或模型循环。
- 此工厂复用既有执行实现，不是已经打包好的安装器。节点部署仍需提供 Python 依赖、配置启动隔离及平台沙箱助手；测试显式使用 `ASTRION_IGNORE_DOTENV=1`。

## 协议面

| 资源 | 入口与责任 |
| --- | --- |
| 命令 | `run_command` / `run_command_background`，显式 timeout、sandbox_write_access、network_permission；后台同时绑定 conversation_id |
| 文件 | `files`：文本／二进制读写、分段／搜索／抽取、目录与文件增删改、inspect_path、resolve_path |
| 持久终端 | `terminals`：打开、关闭、重置、列举、输入、快照及全部关闭 |
| 后台 | `background`：查询、等待、取消、状态协调、通知、认领与回滚通知；精简 owner 未提供时允许为 None |
| 环境 | `get_environment()`：JSON 可序列化的执行侧 workspace、OS、架构、模式、网络和能力 |
| 编辑备份 | `track_file_edit(...)`：从执行侧获取原内容，关联当前对话与工作段 |
| MCP | `execute_mcp_tool` / `list_mcp_servers`，按连接与发现结果提供可用工具 |

这些是 Python 内部接口，不是网络 RPC 公共协议。`working_dir` 仍保留在内部实现（供 Git 工作树、审核智能体等内部调用指定 cwd），但**不再作为模型可见工具参数**：模型侧命令默认在当前执行目录（工作区根或当前工作树）下运行。未来传输必须显式编码 bytes、校验请求身份、执行设备与路径归属，处理取消、超时、乱序和幂等；不得直接暴露任意 Python 属性／方法。

## 路径、元数据与内容

1. 目标路径属于执行端。工作区归属及路径授权通过执行侧 `resolve_path`／`inspect_path` 判断，控制端不得以本机 `Path.resolve/exists/stat` 代替。对话级工作树另存 `execution_root` 作为相对文件路径、新前台／后台命令及新终端的默认基准；workspace 身份、存储与固定写根不变，既有进程不搬迁。当前工作树明确只接受本地适配器，见 `git_worktree.md`。
2. `inspect_path` 成功且 `exists=False` 才表示合法的新路径；权限拒绝、不可达和后端错误不能当作文件不存在，尤其不能绕过覆盖前必须先读的守门。
3. 元数据返回 `success/path/relative_path/within_workspace/exists/is_file/is_dir/is_symlink/suffix/size/mtime`；拒绝时返回失败。元数据不代替实际内容访问时的安全检查。
4. Host 适配器复用 FileManager 的路径、授权和 scoped_io。指定的执行后端返回失败时，沿原调用链返回错误。
5. `read_binary` 返回 bytes；`write_binary` 精确写原始字节，不能隐式转 UTF-8。Host 二进制写在截断前检查 no-follow、普通文件和硬链接限制。

Rust Host 的普通文件附件引用宿主机的原件。Electron 从系统选择或拖放取得路径，浏览器通过经过认证的 Host 文件选择器查询宿主机目录。单条消息最多九个普通文件，可选择任意扩展名和大小的普通文件。消息只持久化路径及会话权限，原件继续留在原处。首次发送与消息一起提交权限，运行中引导在完整工具批次后的注入边界提交权限。导出、导入和复制保留消息中的路径，附件权限绑定原对话和工作区。

图片、视频继续通过 `POST /api/upload` 发布到已认证工作区的 `.astrion/user_upload/`，并沿用管理员策略、大小与媒体类型检查和媒体索引。旧 `/user_upload/` URL 绑定该工作区的上传目录，`/workspace/` URL 提供工作区内图片，历史路径继续按既有恢复映射解析。

Agent 的 `supports_gpt_video` 模型只收到用户视频路径。按需解码使用已验证的只读普通文件句柄，传给 `fd:`，不把模型提供的路径交给外部媒体程序。远程项目视频从目标工作区按既有分块校验流程读取后在控制端解码。解码结果按媒体引用保存，原件不发给模型。其他输入方式不变。

## 核心调用接线

- 工具执行：前台／后台命令、文件／目录、终端、后台 sleep、媒体检查、网页保存、项目记忆产物及对话回顾产物走所选后端。
- 读取：read/search/extract、技能文本、项目记忆与已读内容缓存走文件资源。已经读到全文时将 `content` 交给 ContextManager，避免隐式再从本机打开。
- 上下文：工作区 AGENTS/CLAUDE、mtime、目录结构与深树走执行端；仍按既有机制冻结历史。树读取失败不冻结为正常空树。
- 环境：执行侧未报告的平台、路径和配额明确未知；远端平台只使用执行端上报的数据。远端失败不回退控制端平台探测。
- 媒体：原始路径字节、图片转换、OCR 与上下文媒体读取使用后端文件；控制端已认证 MediaStore 内容寻址缓存仍属于控制端可信数据。
- 服务端：后台 REST、停止、活动判定与通知经 `backend.background`；审批预览和计划读取经 `backend.files`。

## 权限与取消

公共层不替代原有权限裁决。编排端传递已确定的只读、网络及执行模式；执行端仍须用实际 OS 沙箱强制约束，不能只相信调用方传入字符串。

单次完全访问只认可**精确 LocalExecutionBackend 类型且 backend.owner 就是当前 terminal**；Fake、远端声明 `is_local=True`、Local 子类或其他 owner 的适配器均不得获得当前终端的 grant。原有任务／工具指纹／单次领取校验保持。

前台取消必须回收所拥有的真实进程，不能仅取消等待；后台创建、登记与取消保持原锁握手。成功取消既要验证状态，也要验证 PID 消失。持久终端只关闭本实例持有的进程与管道。

本地子实例独立装配文件／进程／终端／后台资源，并使用 `LocalExecutionBackend(child)`；不能复用父的 owner 资源或清空后端。当前非本地父实例明确拒绝创建子执行上下文，未来需受限 `fork_child(scope)` 及持久化／恢复身份契约，不能悄悄在控制端启动子实例。

## 后台通知与版本内容

- 等待、列表、取消、认领和通知都属于同一个执行后端。
- 通知派发失败调用 `unmark_notified`，恢复后仍能重新获取待通知记录。
- 停止清理通过 `mark_all_notified(conversation_id)` 在 manager 锁下全量标记终态，不得因列表上限留下第 1001 条之后的幽灵通知；运行态记录不能提前标已通知。
- 浅版本通过注入 `filesystem` 获取执行侧当前字节、写回或删除；合法新文件记录 None，撤销创建时删除。备份本体、对话与检查点记录仍存控制端 data_dir，不要求把对话存储搬到节点。
- 完整 Git 备份仍未接入执行后端，见后续边界，不能宣称 full 备份已远程化。

## MCP

MCP 工具通过后端调用外置服务，沿用服务自己的 cwd、连接与权限语义。原生目录沙箱作用于内置工具的宿主执行。独立资源工厂按已配置的服务建立连接。

本地脚本形式的自定义工具已下线。旧工具目录和已有对话中的工具调用与结果由各自的存储保留。

## 早期 Remote 实验记录

以下是早期 Python 实验结束时记录的待办。当前交付范围与执行入口见 [Astrion Remote](astrion_remote.md)。

- 电脑间执行通道的端到端认证与加密、重连、租约、幂等及失联取消。正式 RemoteExecutionBackend 与 Runner 安装和升级仍待实现。
- 会话选择、执行绑定及断线处理。共享登记与目录查询已经接入 Rust Host。
- 非本地子实例的受限派生、恢复和独立 MCP 归属。
- create_skill/save_workflow 的源目录跨机归档：当前实现仍按控制端 Path 操作源，需安全传输归档内容后才可用于远端。
- 对话迁移的工具路径别名仍使用 `conversation_transfer.assets.tool_path` 的控制端 safe_file；媒体正文读取已有字符串映射，但工具别名路径需保留无链接约束地改为执行侧验证。
- 完整 Git baseline/checkpoint/restore，以及服务端文件浏览、上传／下载与预览等外围工作区访问仍含控制端本地假设，需逐入口接线或明确拒绝，不能回落宿主镜像。
- 远程预览端口转发、跨设备媒体导入／导出与资源复制。
- Linux 受限助手、Windows WSL2 与 macOS 的实机回归，三平台安装和生命周期验收。

当前 stdio 实验仅证明这套资源可以在独立进程驱动，且文件／命令产物落在执行侧；不验证生产公网协议、网络安全、跨机延迟或断线恢复。

## 私有工作区记忆（2026-11-07）

MEMORY.md 全文读取、目标元数据与普通写工具经已绑定后端文件接口，不回读服务端源码镜像。当前外置位置解析仅信任 Local 适配器；非本地执行器明确拒绝此能力，后续 Remote 必须另行定义其私有记忆存储与授权协议。Host 的数据目录绑定属于可信资源装配。不能因增加记忆功能而扩大子实例固定写根或 readonly/plan 能力。详见 `docs/workspace_memory.md`。
