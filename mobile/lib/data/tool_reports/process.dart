part of '../tool_report.dart';

extension _Process on _Report {
  bool process() {
    switch (name) {
      case 'run_command':
        param('命令', 'Command', a['command'] ?? r['command'], code: true);
        final files = strings(a['modified_files']);
        if (files.isNotEmpty) {
          param('声明可能修改的文件', 'Declared file changes', files.join('\n'));
        }
        param('超时', 'Timeout', seconds(a['timeout'] ?? r['timeout']));
        if (a['run_in_background'] == true || r['run_in_background'] == true) {
          param('执行方式', 'Mode', t('后台', 'Background'));
        }
        if (a['request_full_access'] == true) {
          param(
            '申请单次完全访问',
            'One-time full access',
            a['full_access_reason'] ?? true,
          );
        }
        if (r['full_access_granted'] == true) {
          note(t('已获单次完全访问', 'One-time full access granted'));
        }
        if (r['full_access_already_active'] == true) {
          note(t('已在完全访问环境运行', 'Full access already active'));
        }
        commandResult(r);
      case 'terminal_session':
      case 'terminal_snapshot':
      case 'terminal_input':
        final action = a['action'] ?? r['action'];
        param('操作', 'Action', switch (action) {
          'open' => t('打开', 'Open'),
          'close' => t('关闭', 'Close'),
          'reset' => t('重置', 'Reset'),
          'list' => t('列出终端', 'List sessions'),
          _ => action,
        });
        param(
          '终端',
          'Terminal',
          a['session_name'] ?? r['session'] ?? r['session_name'],
        );
        param('工作目录', 'Directory', a['working_dir'] ?? r['working_dir']);
        param(
          '命令',
          'Command',
          a['command'] ?? a['input'] ?? r['command'],
          code: true,
        );
        param('等待时间', 'Wait', seconds(a['output_wait']));
        param('行数', 'Lines', a['lines']);
        param('字符上限', 'Character limit', a['max_chars']);
        if (r['sessions'] is List) {
          final sessions = rows(r['sessions']).toList();
          if (sessions.isEmpty) note(t('没有打开的终端', 'No open sessions'));
          for (final s in sessions) {
            heading(s['session_name'] ?? s['name']);
            stats([
              if (s['is_active'] == true) t('当前终端', 'Active'),
              if (s['is_running'] is bool)
                s['is_running'] == true
                    ? t('运行中', 'Running')
                    : t('已停止', 'Stopped'),
              str(s['shell']),
            ]);
            field('目录', 'Directory', s['working_dir']);
            code(s['last_command'], t('最近命令', 'Last command'));
          }
        }
        field('当前终端', 'Active session', r['new_active']);
        field('Shell', 'Shell', r['shell']);
        if (r['status'] == 'timeout' && r['success'] == true) {
          note(
            t(
              '等待输出超时，命令可能仍在运行',
              'Output wait ended. The command may still be running.',
            ),
          );
        } else if (r['is_running'] == true || r['status'] == 'running') {
          note(t('仍在运行', 'Still running'));
        }
        if (name == 'terminal_snapshot') {
          code(r['last_command'], t('最近命令', 'Last command'));
        }
        field('返回行数', 'Lines returned', r['lines_returned']);
        code(r['output'] ?? r['content'] ?? r['result'], t('输出', 'Output'));
      case 'sleep':
        final id = a['wait_runcommand_id'] ?? r['command_id'];
        param('等待时间', 'Wait', seconds(a['seconds']));
        param('原因', 'Reason', a['reason']);
        if (id != null || r['mode'] == 'wait_runcommand_id') {
          param('后台命令 ID', 'Background ID', id);
          final nested = row(r['result']);
          code(nested['command'], t('命令', 'Command'));
          commandResult(nested, nested: true);
        }
      default:
        return false;
    }
    return true;
  }

  void commandResult(Row value, {bool nested = false}) {
    final exit = commandExitCode(value);
    final elapsed = value['elapsed_ms'];
    final running =
        const {'running', 'running_background'}.contains(value['status']) ||
        value['background_task_created'] == true && exit == null;
    if (running) note(t('正在后台运行', 'Running in background'));
    if (!nested) field('后台命令 ID', 'Background ID', value['command_id']);
    final duration = elapsed is num
        ? (elapsed < 1000
              ? '$elapsed ms'
              : '${(elapsed / 1000).toStringAsFixed(2)}${t(' 秒', ' s')}')
        : '';
    stats([
      if (exit != null) t('退出码 $exit', 'Exit code $exit'),
      if (duration.isNotEmpty)
        running
            ? t('已运行 $duration', 'Elapsed $duration')
            : t('耗时 $duration', 'Duration $duration'),
    ]);
    final out = value['output'] ?? value['stdout'];
    code(out, t('输出', 'Output'));
    if (value['stderr'] != out) {
      code(value['stderr'], t('错误输出', 'Standard error'));
    }
    if (nested && value['truncated'] == true) {
      note(t('输出已截断', 'Output truncated'));
    }
    if (!running &&
        value['success'] == true &&
        str(out).isEmpty &&
        str(value['stderr']).isEmpty) {
      note(t('无输出', 'No output'));
    }
    if (nested && (value['success'] == false || exit != null && exit != 0)) {
      text(
        value['error'] ??
            value['message'] ??
            t('后台命令失败', 'Background command failed'),
        style: ToolStyle.error,
      );
    }
  }
}
