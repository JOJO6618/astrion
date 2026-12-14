# 主子智能体版本管理

实现入口为 `backend-rust/src/versioning/`、`runtime/versioning.rs` 和 `sub_agents/history.rs`。前端通过对话输入区打开版本管理。个人设置中的默认开关只影响新建 Agent 对话，既有对话用自己的开关。深备份已退役，旧深备份文件保留在磁盘，旧深备份版本点从可回溯列表和详情中排除。旧浅备份版本点保留原有回溯语义。

## 版本点与文件归属

- 版本点归属于同一工作区、对话和执行者。主智能体的执行者 ID 固定为 `main`，子智能体使用真实实例 ID。名称用于显示，恢复请求使用实例 ID。编号 `seq` 在各执行者的历史内解析。
- 新版记录以 `boundary: "before"` 标记。回溯会恢复到选中指令执行前的状态。子智能体回溯恢复该实例的上下文和锚点记录，主智能体回溯使用主对话记录。
- 运行中发来的用户引导在实际消费时建档。同一批的每条引导都有自己的版本点，随后开始的写入归最后一条已消费的指令。系统通知沿用上一条用户指令，后台命令继续使用启动时的版本点。
- 文件工具和声明修改路径的 `run_command` 以执行当时的根和相对路径标识文件。`modified_files` 的路径相对命令初始工作目录，即使命令内切换目录也沿用这个基准。声明普通文件路径，涵盖可能创建、修改和删除的文件。后台命令完成时继续归到它启动时的执行者、指令和根。没有记录的文件改动超出版本恢复覆盖范围。
- 文件根可以跨同一对话历史中的主目录和工作树。同名相对路径在不同根上分别预检。恢复重新校验根身份、归属和当前路径授权。工作树绑定及运行期跟随见 [Git worktree 契约](git_worktree.md)。

## 提交与冲突

- 两种回溯范围为 `conversation_only` 和 `workspace_and_conversation`。两者均可用于主、子智能体。主智能体支持 `overwrite` 与 `copy`，子智能体仅支持 `overwrite`。主智能体选 `copy` 时创建分叉对话，若同时选择工作区范围，文件恢复仍作用于实际记录的根。
- 后端负责空闲门闸。GET 返回当前对话活动的预判，POST 按请求范围重新检查主任务、子智能体、前后台命令和待处理的后台通知。主智能体恢复工作区文件时还检查整个工作区的主任务。状态在 GET 和 POST 之间可变，以 POST 结果为准。
- 持久终端可以在两种范围的回溯和中断恢复期间继续运行，包括终端内启动的服务。回溯不关闭或重置终端，终端内的程序仍可能读写工作区文件。
- 文件范围的回溯在写入之前比较当前文件与记录的预期状态。外部改动、执行根变化或其它冲突导致事务拒绝时，保留当前文件和对话状态，并返回逐文件预检结果。恢复日志用于处理提交中的中断。恢复报告以工作区根为基准保存在 `.astrion/rewind/<conversation_id>/<id>.json`。

## HTTP 与前端

以下路径以前缀 `/api/conversations/{conversation_id}/versioning` 为基准。版本状态、详情和修改通过对应工作区的 Host Web 会话访问，修改使用 CSRF。检查点列表也接受 Host Bearer 凭据。

| 请求 | 契约 |
| --- | --- |
| `GET` | `data.enabled`、`data.actors`（每项至少含 `id`、`name`）、`data.restore_available`。 |
| `GET /checkpoints?actor_id=…` | 对象在 `data.items` 中的版本点列表。 |
| `GET /checkpoints/{seq}?actor_id=…` | 该对象的单条版本点及文件变更详情。新版逐文件 `root` 标识实际执行根，`worktree_root` 为历史工作树目录或 `null`。 |
| `POST /restore` | 发送 `actor_id`、`seq`、`mode`、`tracking_mode`。成功时从 `data` 读取 `files`、`report_path`，主智能体复制时还读取新 `conversation_id`。失败时读取顶层 `error`，以及存在时的顶层 `files`、`report_path`。 |

`files` 每项含 `path`、`status`，可含 `root` 和 `reason`。界面显示 `restored`、`unchanged`、`conflict`、`failed`、`pending` 对应文案，其他状态显示服务端原值。`reason` 和 `report_path` 可为 `null`。例如只回溯对话时，后端返回空文件列表与 `null` 报告路径。预检结合提交执行，由后端一次处理。

前端打开弹窗时默认选中主智能体并加载其版本点。切换对象时清空上一个对象的版本点和详情，按视图和请求身份丢弃迟到结果。详情文件行只显示 `worktree_root` 提供的工作树目录。任务结束后可刷新恢复可用状态。回溯结果弹窗保留文件和报告信息，复制的新对话在结果关闭后打开。

## 验证

- 真实 HTTP 用例使用 `test/2026-11-30_Actor版本恢复/actor_versioning.test.mjs`。测试启动独立的 Rust Web 进程，临时工作区与数据目录使用回环端口和本地模型桩。旧浅备份兼容用例为 `test/2026-11-24_Rust后端/versioning_e2e.test.mjs`。
- 前端协议及并发响应回归使用 `node --test 'test/2026-11-30_版本撤回前端/frontend.cjs'`。弹窗布局、三主题和控件焦点的最终视觉效果由实机验收。
