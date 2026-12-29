part of '../tool_report.dart';

extension _Knowledge on _Report {
  bool knowledge() {
    switch (name) {
      case 'search_skills':
      case 'search_project_memory':
      case 'search_chat_memory':
      case 'conversation_search':
      case 'search_chat_history':
        param('关键词', 'Keywords', a['keywords'] ?? r['keywords']);
        param('查询', 'Query', a['query'] ?? r['query']);
        param('起始日期', 'From', a['start_date'] ?? r['start_date']);
        param('结束日期', 'To', a['end_date'] ?? r['end_date']);
        param('最多返回', 'Limit', a['max_results'] ?? a['limit']);
        final entries = rows(r['results']).toList();
        if (r['results'] is List) {
          stats([count(number(r['count'], entries.length))]);
        } else if (!failed) {
          text(r['content'] ?? r['summary']);
        }
        for (final item in entries) {
          heading(
            item['title'] ?? item['skill_id'] ?? item['name'] ?? item['file'],
          );
          final messages = item['total_messages'], tools = item['total_tools'];
          stats([
            show(item['updated_at']),
            if (messages is num) t('$messages 条消息', '$messages messages'),
            if (tools is num) t('$tools 次工具调用', '$tools calls'),
          ]);
          note(item['description']);
          text(item['first_user_message'] ?? item['snippet']);
          for (final hit in rows(item['snippets'])) {
            text(hit['text'], label: range(hit['line'], null));
          }
        }
      case 'read_skill':
      case 'read_chat_memory':
      case 'recall_project_memory':
        if (name == 'read_skill') {
          param('技能', 'Skill', a['skill_name'] ?? r['skill_name']);
        } else {
          param('专题', 'Topic', a['name'] ?? r['memory_name'] ?? r['name']);
        }
        param('路径', 'Path', r['path']);
        note(r['description']);
        markdown(r['content'] ?? r['text']);
      case 'create_skill':
        param('来源目录', 'Source', a['source_dir']);
        field('技能', 'Skill', r['skill_name'] ?? r['name']);
        field('保存位置', 'Saved to', r['path'] ?? r['target_path']);
        if (!failed) text(r['message'] ?? r['summary']);
      case 'update_project_memory':
      case 'update_chat_memory':
        param('专题', 'Topic', a['name'] ?? r['memory_name'] ?? r['name']);
        param('描述', 'Description', a['description']);
        if (success) {
          field('路径', 'Path', r['path']);
          markdown(a['content']);
        }
      case 'update_memory':
        final op = a['operation'] ?? r['operation'];
        param('操作', 'Action', switch (op) {
          'append' => t('新增', 'Append'),
          'replace' => t('替换', 'Replace'),
          'delete' => t('删除', 'Delete'),
          _ => op,
        });
        param('条目', 'Entry', a['index'] ?? r['index']);
        if (success) {
          field('当前条数', 'Total entries', r['count']);
          text(a['content'] ?? r['content']);
        }
      case 'conversation_review':
      case 'read_chat_history':
        param(
          '对话',
          'Conversation',
          a['conversation_id'] ?? r['conversation_id'],
        );
        param('操作', 'Action', a['mode'] ?? r['mode']);
        param('内容范围', 'Scope', a['content_mode'] ?? r['content_mode']);
        heading(r['title']);
        field('字符数', 'Characters', r['char_count']);
        field('保存位置', 'Saved to', r['path']);
        if (r['too_long'] == true) {
          note(t('内容较长，已保存至文件', 'Long conversation saved to file'));
        }
        text(r['content']);
        for (final m in rows(r['messages'])) {
          heading(m['role'] == 'user' ? t('你', 'You') : 'Astrion');
          text(m['content']);
        }
      case 'list_remote_workspaces':
        if (r['devices'] is List && rows(r['devices']).isEmpty) {
          note(t('没有配对设备', 'No paired devices'));
        }
        for (final d in rows(r['devices'])) {
          heading(d['device_name'] ?? d['name']);
          if (d['online'] is bool) {
            note(d['online'] == true ? t('在线', 'Online') : t('离线', 'Offline'));
          }
          final spaces = rows(d['workspaces']);
          if (d['online'] == true && spaces.isEmpty) {
            note(t('没有共享工作区', 'No shared workspaces'));
          }
          for (final w in spaces) {
            text(
              [
                show(w['name']),
                if (w['remembered'] == true)
                  t('已记住许可', 'Permission remembered'),
              ].join('   '),
            );
          }
        }
      case 'connect_remote_workspace':
        if (!success) return true;
        heading(
          r['disconnected'] == true
              ? t('已断开', 'Disconnected')
              : r['connection_state'] == 'resumed'
              ? t('已恢复连接', 'Reconnected')
              : t('已连接', 'Connected'),
        );
        text(
          [
            r['device_name'],
            r['workspace_name'],
          ].whereType<String>().join(' / '),
        );
        field('工作树', 'Worktree', r['worktree']);
        note(switch (r['previous_resources']) {
          'paused' => t('上个连接的资源已暂停', 'Previous resources paused'),
          'destroyed' => t('上个连接的资源已销毁', 'Previous resources destroyed'),
          'destroy_pending' => t(
            '上个连接的资源待销毁',
            'Previous resources pending removal',
          ),
          _ => null,
        });
      case 'enter_worktree':
      case 'exit_worktree':
        worktree(row(a['target']));
        final state = row(r['state']);
        field('当前分支', 'Current branch', state['branch']);
        field('当前目录', 'Current directory', state['directory']);
        field('保留目录', 'Retained directory', r['retained_directory']);
        if (!failed) text(r['message']);
      case 'load_tools':
        param('请求加载', 'Requested', a['tool_names']);
        field('本次加载', 'Loaded now', r['loaded_now']);
        field('已加载', 'Already loaded', r['already_loaded']);
        field('不可用', 'Unavailable', r['unavailable']);
        for (final tool in rows(r['tools'])) {
          final fn = row(tool['function']);
          heading(fn['name']);
          note(str(fn['description']).split('\n').first);
        }
      case 'manage_personalization':
        final update = (a['action'] ?? r['action']) == 'update';
        param('操作', 'Action', update ? t('更新', 'Update') : t('读取', 'Read'));
        final values = row(publicToolValue(r['data'] ?? r));
        final labels = <String, String>{
          'self_identify': t('身份', 'Identity'),
          'user_name': t('称呼', 'Name'),
          'profession': t('职业', 'Occupation'),
          'tone': t('语气', 'Tone'),
          'considerations': t('注意事项', 'Considerations'),
          'theme': t('主题', 'Theme'),
          'communication_style': t('交流风格', 'Communication style'),
          'conversation_continuity': t('对话连续性', 'Continuity'),
          'enabled': t('启用', 'Enabled'),
        };
        if (update) {
          final key = str(r['updated_field'] ?? r['field'] ?? a['field']);
          param('字段', 'Field', labels[key] ?? key);
          if (success && !privateToolKey(key)) {
            field(
              '更新值',
              'New value',
              r['updated_value'] ?? r['value'] ?? a['value'],
            );
          }
        } else {
          for (final e in values.entries) {
            if (!const {
              'status',
              'success',
              'error',
              'message',
              'action',
            }.contains(e.key)) {
              text(e.value, label: labels[e.key] ?? e.key);
            }
          }
        }
        text(r['validation_errors'], style: ToolStyle.error);
      default:
        return false;
    }
    return true;
  }
}
