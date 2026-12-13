---
name: scheduled-tasks
description: 创建、查询和管理 Astrion 工作区定时任务，以及 Asta 给自己安排的提醒、后续检查和推荐计划。涵盖单次、周期和 cron 规则、执行者选择、启停与运行记录。
---

# 定时 Agent 任务

计划由 Astrion 后端按时间触发。桌面关闭窗口仍驻留，显式退出应用或关机后停止，重启按漏跑策略处理。工作区计划的目标只能是新建或已有的 Agent 对话。Asta 给自己安排后续工作时，使用下节的自用计划格式。

## Asta 给自己写定时任务

**仅 Asta 本体给自己写计划时使用本节。如果你不是 Asta，必须跳过本节全部说明和示例，直接按下方「工作区计划的流程」操作。** Asta 派出的子智能体和工作区 Agent 也遵守这条跳过规则。Asta 本体给普通工作区创建计划时，同样使用工作区流程。

在提供 `for_asta` 参数的 Asta 对话中，用 `run_command` 把计划写成 YAML。两种执行者都需要 `schedule` 和 `message`。时间按下方「时间规则」填写，指令应写明检查范围、交付内容和提醒条件。再写 `description`，用 1–20 个字说明这项计划的用途，卡片正文显示这句话；不要在这里重复指令，也不要把指令抄进来。

**完成后通知。** 每次运行结束都要提醒时，在 YAML 顶层写 `notify_on_completion: true`。省略时默认关闭。任务开始时保持静默。宿主在定时任务指令或子智能体的执行报告中提醒 Asta，汇报结果时在 `send_message_to_user` 中传 `notify: true`。桌面通知受 Asta 的「系统通知」总开关控制。如果用户只想在有变化或有异常时收到提醒，关闭这项配置并把条件写进 `message`，条件满足时才给结果消息加 `notify: true`。

**交给子智能体的检查。** `executor` 默认取 `sub_agent`。在 `sub_agent` 下填写三个执行条件，省略 `executor` 时同样填写。`workspace_id` 取已登记工作区的实际 ID，`access_level` 取 `workspace_readonly` 或 `workspace_write`，`browser_enabled` 表示这次执行是否可用共享浏览器。权限仍以执行时该工作区的有效授权为限。子智能体将指令与结果交回 Asta，由 Asta 向用户汇报。

**子智能体策略。** 需要跟踪历次变化时使用 `sub_agent.reuse_policy: reuse`（默认）。需要每次独立检查时用 `new`。复用按计划 ID 识别，修改时间、指令或暂停后启用会保留上下文。原实例不可恢复、工作区或权限变化时新建。两种策略都保留完成的实例供追问。宿主会在每次定时指令前附上本地时间，无须把今天的日期固定写进循环任务。

例如，用户要求每个工作日检查官网工作区里新增的评审请求。将下面的占位值换成实际工作区 ID，再保存为 `plans/asta-review.yaml`。

```yaml
schedule:
  type: weekly
  timezone: Asia/Shanghai
  days: [1, 2, 3, 4, 5]
  times: ['09:00']
name: 官网评审提醒
description: 工作日上午检查官网新增评审，有新请求才提醒
message: 检查官网工作区自上次检查以来新增的评审请求，将标题和位置交回 Asta。只有发现新请求时才提醒用户。
executor: sub_agent
sub_agent:
  workspace_id: '<官网工作区实际 ID>'
  access_level: workspace_readonly
  browser_enabled: false
  reuse_policy: reuse
notify_on_completion: false
enabled: true
```

调用 `submit_schedule` 时使用以下参数。`for_asta` 放在工具调用里。保存后，用实际计划 ID 查询 `query_schedules`，核对指令、执行者、工作区与权限、完成通知、启用状态和下次执行时间，再向用户确认。

```json
{"intent":"保存评审提醒","file_path":"plans/asta-review.yaml","for_asta":true}
```

**需要 Asta 结合最近对话判断的事。** 在 YAML 中写 `executor: asta`，到点时，空闲的 Asta 由这条指令唤醒；Asta 正在运行时，指令带定时来源作为引导插入本轮。此类计划省略整个 `sub_agent` 配置。下面是一项由 Asta 主动推荐的每日回顾，先用 `enabled: false` 保存。示例时区为 `Asia/Shanghai`，实际计划按用户的本地时区填写。拿到真实计划 ID 后，分别发送推荐理由和定时任务卡，由用户点击卡片开启。用户明确安排的任务，或为履行现有委托所需的后续检查，可以直接写 `enabled: true`。

```yaml
schedule:
  type: daily
  timezone: Asia/Shanghai
  times: ['10:00']
name: 每日回顾
description: 每天早上10点整理待跟进事项
message: 回顾最近与用户的对话，列出你已答应跟进、目前仍在等结果的事项，并告诉用户最新进展。
executor: asta
notify_on_completion: true
enabled: false
```

向用户交付上例的计划时，先用一句话介绍用途，例如“开启后，我可以每天早上 10 点把还在等结果的事整理给你。”再用 `send_message_to_user` 发独立的定时任务卡。将占位符替换为刚保存并核对过的计划 ID。

```json
{"intent":"发送每日回顾卡","type":"card","card":{"type":"schedule","schedule_id":"<计划 ID>"}}
```

宿主在卡上显示实际时间和当前状态，正文用计划里的 `description`。待启用时由用户点“开启”，保存成功后显示“已开启”和下次执行时间。已经启用的受托计划直接呈现当前状态。

更新自用计划时，先查询已保存的配置，把 `id`、最新 `revision` 和需要保留的 `notify_on_completion` 写回 YAML，再以 `for_asta: true`、`overwrite: true` 提交。没有触发时间的长期约定写入 Asta 的记忆。

## 工作区计划的流程

1. 从用户的话确定指令、时间、时区、目标工作区和新建/已有对话。缺少时区时使用当前用户明确的本地时区；无法确定的关键时间不能猜。
2. 普通 Agent 用 `write_file` 写 YAML，Asta 用 `run_command`。调用 `submit_schedule(file_path, overwrite=false)` 验证保存。工作区计划省略 `for_asta`。文件只是提交材料，数据库中的配置为权威；改文件不会自动改计划。
3. 用 `query_schedules` 核对 ID、revision、next_dates 和已保存配置，然后报告实际状态。保存成功不等于任务已经执行成功。
4. 更新时先查询，保留明确 `id` 和最新 `revision`，提交 `overwrite=true`。验证或版本冲突失败不会修改旧计划。更新只影响后续运行，已受理运行保留快照。

用户可从对话列表更多菜单复制对话 ID，从工作区管理复制工作区 ID。ID 是定位标识，不是授权凭据。省略 `target.workspace_id` 时，目标固定为提交工具所在的工作区。Asta 给其他工作区创建计划时，在 YAML 的 `target.workspace_id` 填入工作区列表中的实际 ID。模型可以沿用已有配置。

```yaml
schema_version: 1
name: 每日巡检
message: 检查项目测试结果，汇报失败原因与需要我处理的事项。
enabled: true
schedule:
  type: daily
  timezone: Asia/Shanghai
  times: ['09:00']
target:
  conversation:
    mode: new
configuration:
  mode: inherit
goal:
  mode: off
policies:
  busy: skip
  missed: skip
  approval_timeout_seconds: 3600
notifications:
  enabled: true
```

## 时间规则

每个规则都填写 IANA `timezone`，例如 `Asia/Shanghai`、`America/New_York`。

- 单次：`type: once`、`date: '2026-12-01'`、`times: ['09:00']`。
- 固定间隔：`type: interval`、`every: 30`、`unit: minutes`（或 hours）。UTC `anchor` 可省略，保存时固定；首个触发是 anchor + interval，不随每次执行漂移。
- 每天：`type: daily`、`times: ['09:00','18:00']`。
- 每周：`type: weekly`、`days: [1,3,5]`（周日为 0，周一为 1）、`times: ['09:00']`。
- 每月：`type: monthly`、`day: last`（也可 1–31）、`times: ['09:00']`。31 日跳过没有该日的月份。
- Cron：`type: cron`、`expression: '0 9 * * 1-5'`。标准五字段，支持数字、星号、列表、范围和步长；日期和星期同时限制时按 OR 匹配。

夏令时不存在的当地时间跳过，重复时间仅执行第一次。所有 `times` 使用 HH:MM，最多 24 个。不要混入不属于该频率的字段。

## 工作区计划的对话与配置

已有对话：`target.conversation: {mode: existing, id: conv_...}`。默认沿用执行时该对话的配置。新对话的默认设置在保存时固定，之后不随用户默认值漂移。

自定义配置可填：

```yaml
configuration:
  mode: custom
  # model_key: 已知的模型标识
  thinking: true
  reasoning_effort: high
  work_mode: execute
  permission_mode: auto_approval
  execution_mode: sandbox
  # network_enabled: true  # 仅宿主管理员可显式设网络权限
  worktree: main           # 或 {branch_name: 已注册工作树分支}
```

已有对话的自定义设置会保存到该对话。plan 必须 readonly + sandbox；readonly 必须 sandbox。已有对话使用工作树需要已启用该功能；不能通过计划改写老对话冻结的工具/系统提示词。完全访问或更高权限不能由低权限对话借计划升级，请用户在定时任务页面设置。

## 目标与策略

`goal.mode`：off 普通任务；start 启动目标；continue 继续已有目标（仅 existing）。可选正整数 `max_turns`、`max_tokens`。目标运行复用既有执行/自动审核规则，无法等待人工决策时明确失败/阻塞，不扩大权限。

`policies.busy`：skip 跳过；merge 只保留最近一次，空闲后运行。`policies.missed`：skip 跳过漏跑；latest 只补最近一次。审批或问答等待上限 1–86400 秒，默认 3600。

## 管理与结果

- `query_schedules(schedule_id?, workspace_id?, enabled?, include_runs?, fields?)`：用户级全局列表、配置或运行记录。fields 可选 definition/next_at/next_dates/created_at/updated_at/last_run/active_run/runs。
- `manage_schedule(schedule_id, action, revision?, run_id?, request_id?)`：enable/pause/delete/run/stop。立即运行使用稳定 request_id 可防重复受理；stop 必须 run_id。
- 暂停和删除不会取消正在运行的任务；停止本轮是独立操作。
- 运行 queued/starting/running/waiting/stopping 与 success/failed/skipped/stopped/interrupted 分开。主回复结束可能仍有后台工作，不能自行宣称成功。
- notification_status 是单独的投递状态，available 不代表已送达。实际成功/失败以运行记录为准。
