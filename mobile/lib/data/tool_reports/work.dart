part of '../tool_report.dart';

extension _Work on _Report {
  bool work() {
    switch (name) {
      case 'todo_create':
      case 'todo_update_task':
        final list = row(r['todo_list']);
        param(
          '任务',
          'Task',
          a['overview'] ?? list['overview'] ?? list['title'] ?? a['title'],
        );
        if (name == 'todo_update_task') {
          final indices = a['task_indices'] ?? a['task_index'];
          if (a['completed'] == false) {
            param('取消勾选', 'Uncheck', indices);
          } else {
            param('勾选', 'Check', indices);
          }
        }
        final tasks =
            list['tasks'] ??
            r['tasks'] ??
            (name == 'todo_create' && !failed ? a['tasks'] : null);
        if (tasks is List) {
          final items = <ToolTask>[];
          for (final v in tasks) {
            final task = row(v);
            final title = show(
              v is String
                  ? v
                  : task['text'] ?? task['title'] ?? task['content'],
            );
            if (title.isEmpty) continue;
            items.add(
              ToolTask(
                title,
                task['status'] == 'done' ||
                    task['completed'] == true ||
                    task['done'] == true ||
                    task['checked'] == true,
              ),
            );
          }
          if (items.isNotEmpty) {
            final done = items.where((e) => e.done).length;
            note(
              t(
                '已完成 $done / ${items.length}',
                '$done / ${items.length} completed',
              ),
            );
            body.addAll(items);
          }
          if (list['forced_finish'] == true) note(list['forced_reason']);
        }
      case 'ask_user':
        param('问题', 'Question', a['question'] ?? r['question']);
        param('背景', 'Context', a['context'] ?? r['context']);
        final options = a['options'];
        if (options is List) {
          for (final (i, v) in options.indexed) {
            final item = row(v);
            final detail = show(item['description']);
            final title = show(v is String ? v : item['label'] ?? item['id']);
            param(
              '${i + 1}.',
              '${i + 1}.',
              detail.isEmpty ? title : '$title\n$detail',
            );
          }
        }
        text(
          optional(r['answer_text']) ??
              r['answer'] ??
              (status == 'answered' ? r['message'] : null),
        );
      case 'submit_plan':
        param('计划', 'Plan', a['summary']);
        param('文件', 'File', a['plan_file'] ?? r['plan_file']);
        if (status == 'approved') heading(t('计划已批准', 'Plan approved'));
        field('反馈', 'Feedback', r['comment'] ?? r['feedback']);
        markdown(r['plan_content']);
      case 'get_sub_agent_status':
        final agents = rows(r['results'] ?? r['agents']).toList();
        param('查询范围', 'Agents', a['names']);
        if (agents.isEmpty && success) note(t('没有子智能体', 'No agents'));
        if (agents.isNotEmpty) {
          note(t('${agents.length} 个子智能体', '${agents.length} agents'));
        }
        for (final agent in agents) {
          final label = agent['found'] == false
              ? t('未找到', 'Not found')
              : statusLabel(agent['status']);
          heading(
            [show(agent['name']), label].where((e) => e.isNotEmpty).join('   '),
          );
          text(agent['summary']);
          field('工作目录', 'Directory', agent['working_dir']);
          final dir = row(agent['worktree'])['directory'];
          if (dir != agent['working_dir']) field('工作树', 'Worktree', dir);
          if (agent['error'] != null) {
            text(agent['error'], style: ToolStyle.error);
          } else {
            text(agent['final_result']);
          }
        }
      case 'create_sub_agent':
      case 'send_message_to_sub_agent':
      case 'stop_sub_agent':
      case 'terminate_sub_agent':
      case 'answer_sub_agent_question':
      case 'ask_master':
      case 'ask_other_agent':
      case 'answer_other_agent':
        param('子智能体', 'Agent', a['name'] ?? r['name']);
        param('摘要', 'Summary', a['summary']);
        param('模型档位', 'Model level', a['intelligence'] ?? r['intelligence']);
        param('权限', 'Access', switch (a['access_level'] ?? r['access_level']) {
          'working_dir_write' => t('工作目录可写', 'Working directory write'),
          'workspace_write' => t('工作区可写', 'Workspace write'),
          'sandbox_write' => t('沙箱可写', 'Sandbox write'),
          'full_access' => t('完全访问', 'Full access'),
          _ => a['access_level'] ?? r['access_level'],
        });
        param('工作目录', 'Directory', a['working_dir'] ?? r['working_dir']);
        worktree(row(a['worktree']));
        param('超时', 'Timeout', seconds(a['timeout_seconds']));
        param('任务', 'Task', a['task']);
        param('消息', 'Message', a['message']);
        param(
          '问题',
          'Question',
          a['question'] ?? r['question'] ?? a['question_id'],
        );
        param('回答', 'Answer', a['answer']);
        if (!failed) {
          text(r['message'] ?? r['answer'] ?? statusLabel(r['status']));
          field('工作树', 'Worktree', row(r['worktree'])['directory']);
          text(r['final_result']);
        }
      case 'list_workflows':
      case 'save_workflow':
      case 'activate_workflow':
      case 'get_workflow_status':
      case 'report_workflow_stage':
      case 'choose_workflow_branch':
      case 'deactivate_workflow':
        param('工作流', 'Workflow', a['name'] ?? r['workflow_name']);
        param('阶段汇报', 'Stage report', a['summary']);
        param('目标节点', 'Target node', a['target_node_id']);
        param('原因', 'Reason', a['reason']);
        if (r['workflows'] is List) note(count(rows(r['workflows']).length));
        for (final item in rows(r['workflows'])) {
          heading(item['name']);
          text(item['description']);
          final n = item['nodeCount'];
          stats([str(item['source']), if (n != null) t('$n 个节点', '$n nodes')]);
        }
        final snap = row(r['snapshot']);
        heading(snap['name']);
        field(
          '当前阶段',
          'Stage',
          row(snap['current'])['name'] ?? r['current_node'],
        );
        for (final entry in rows(snap['history'] ?? r['history'])) {
          heading(entry['name']);
          field('审核', 'Review', entry['decision']);
          text(entry['summary'] ?? entry['message']);
        }
        field('可选分支', 'Branches', snap['branches'] ?? r['branches']);
        if (!failed) markdown(r['message'] ?? r['content']);
      case 'query_schedules':
      case 'manage_schedule':
      case 'submit_schedule':
        schedule();
      default:
        return false;
    }
    return true;
  }

  String statusLabel(Object? state) => switch (state) {
    'idle' => t('空闲', 'Idle'),
    'running' => t('运行中', 'Running'),
    'terminated' => t('已终结', 'Terminated'),
    'failed' => t('失败', 'Failed'),
    'success' || 'completed' => t('已完成', 'Completed'),
    'skipped' => t('已跳过', 'Skipped'),
    'interrupted' => t('已中断', 'Interrupted'),
    'queued' => t('排队中', 'Queued'),
    'starting' => t('启动中', 'Starting'),
    'stopping' => t('停止中', 'Stopping'),
    'stopped' => t('已停止', 'Stopped'),
    _ => show(state),
  };

  void worktree(Row target) {
    param('工作树操作', 'Worktree', switch (target['action'] ?? target['mode']) {
      'create' => t('新建', 'Create'),
      'enter' => t('进入', 'Enter'),
      'follow' => t('跟随主智能体', 'Follow parent'),
      _ => target['action'] ?? target['mode'],
    });
    param('分支', 'Branch', target['branch_name']);
    param('目录', 'Directory', target['directory']);
    param('起始版本', 'Start revision', target['start_ref']);
    param(
      '包含未提交修改',
      'Include uncommitted changes',
      target['include_uncommitted'],
    );
  }

  void schedule() {
    final action = a['action'];
    param('文件', 'File', a['file_path']);
    param('覆盖', 'Overwrite', a['overwrite']);
    param('计划 ID', 'Schedule ID', a['schedule_id']);
    param('工作区', 'Workspace', a['workspace_id']);
    param('启用', 'Enabled', a['enabled']);
    param('包含运行记录', 'Include runs', a['include_runs']);
    param('字段', 'Fields', a['fields']);
    param('操作', 'Action', switch (action) {
      'enable' => t('开启', 'Enable'),
      'pause' => t('暂停', 'Pause'),
      'delete' => t('删除', 'Delete'),
      'run' => t('立即运行', 'Run now'),
      'stop' => t('停止', 'Stop'),
      _ => action,
    });
    param('版本', 'Revision', a['revision']);
    param('运行 ID', 'Run ID', a['run_id']);
    if (!success) return;
    final result = row(r['result']);
    if (action == 'delete') {
      note(t('已删除', 'Deleted'));
      return;
    }
    void run(Row run, String title) {
      if (run.isEmpty) return;
      field(title, title, statusLabel(run['state'] ?? run['status']));
      note(run['scheduled_for'] ?? run['created_at']);
      text(run['summary'] ?? run['reason'] ?? run['error']);
    }

    if (action == 'run' || action == 'stop') run(result, t('运行记录', 'Run'));
    final plans = [
      ...rows(r['plans']),
      if (r['plan'] is Map) row(r['plan']),
      if (result['definition'] is Map) result,
    ];
    if (r['plans'] is List) note(count(plans.length));
    for (final plan in plans) {
      final def = row(plan['definition']);
      final rule = row(def['schedule']);
      heading(def['name'] ?? plan['name']);
      if (def['enabled'] is bool) {
        note(def['enabled'] == true ? t('已启用', 'Enabled') : t('已暂停', 'Paused'));
      }
      if (def['id'] != a['schedule_id']) {
        field('计划 ID', 'Schedule ID', def['id']);
      }
      final times = show(rule['times']);
      final days = rule['days'];
      final weekdays = zh
          ? ['周日', '周一', '周二', '周三', '周四', '周五', '周六']
          : ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
      final names = days is List
          ? days
                .whereType<int>()
                .where((v) => v >= 0 && v < 7)
                .map((v) => weekdays[v])
                .join(' ')
          : '';
      final unit = rule['unit'] == 'hours'
          ? t('小时', 'hours')
          : t('分钟', 'minutes');
      final every = rule['every'];
      final day = rule['day'];
      final description = switch (rule['type']) {
        'daily' => t('每天', 'Daily'),
        'once' => show(rule['date']),
        'weekly' => names,
        'monthly' =>
          day == 'last'
              ? t('每月最后一天', 'Last day of month')
              : t('每月 $day 日', 'Day $day of month'),
        'interval' => t('每 $every $unit', 'Every $every $unit'),
        'cron' => show(rule['expression']),
        _ => show(rule['type']),
      };
      field('执行规则', 'Schedule', '$description $times'.trim());
      field('时区', 'Time zone', rule['timezone']);
      field('工作区', 'Workspace', row(def['target'])['workspace_id']);
      field('下次执行', 'Next run', plan['next_at']);
      field('任务', 'Task', def['message']);
      run(row(plan['active_run']), t('当前运行', 'Current run'));
      run(row(plan['last_run']), t('最近运行', 'Last run'));
      for (final entry in rows(plan['runs'])) {
        run(entry, t('运行记录', 'Run'));
      }
    }
  }
}
