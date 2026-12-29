part of '../tool_report.dart';

extension _Web on _Report {
  bool web() {
    switch (name) {
      case 'web_search':
        searchWeb();
      case 'extract_webpage':
      case 'save_webpage':
        param('网址', 'URL', a['url'] ?? r['url']);
        param('保存位置', 'Destination', a['target_path'] ?? r['path']);
        param('提取深度', 'Depth', a['extract_depth']);
        final chars = r['char_count'];
        stats([
          str(r['method'] ?? r['extract_method']),
          if (chars is num) t('$chars 个字符', '$chars characters'),
          bytes(r['byte_size']),
        ]);
        if (name == 'save_webpage') {
          text(r['message']);
        } else {
          text(r['content'] ?? r['text']);
        }
      case 'computer_use':
        computer();
      default:
        if (!name.startsWith('browser_')) return false;
        browser();
    }
    return true;
  }

  void searchWeb() {
    final filters = {...a, ...row(r['filters'])};
    param('查询词', 'Query', a['query'] ?? r['query']);
    param('搜索服务', 'Provider', filters['provider']);
    param('主题', 'Topic', filters['topic']);
    param('时间范围', 'Time range', filters['time_range']);
    param('最近天数', 'Days', filters['days']);
    param('起始日期', 'Start date', filters['start_date']);
    param('结束日期', 'End date', filters['end_date']);
    param('地区', 'Country', filters['country']);
    param('限定域名', 'Domains', filters['include_domains']);
    param('排除域名', 'Excluded domains', filters['exclude_domains']);
    param('最多返回', 'Limit', a['max_results']);
    field('服务商未采用', 'Ignored filters', filters['provider_dropped']);
    if (failed) return;
    final list = rows(r['results'] ?? r['citations']).toList();
    if (list.isEmpty) {
      if (str(r['answer']).isNotEmpty ||
          str(r['summary']).isNotEmpty && r['results'] == null) {
        text(optional(r['answer']) ?? r['summary']);
      } else if (success) {
        note(t('没有搜索结果', 'No search results'));
      }
      return;
    }
    stats([count(number(r['total_results'], list.length))]);
    for (final hit in list) {
      final address = str(hit['url']);
      final uri = Uri.tryParse(address);
      final title = show(hit['title']).trim();
      final snippet = show(
        optional(hit['snippet']) ?? hit['content'] ?? hit['description'],
      ).replaceAll(RegExp(r'\s+'), ' ').trim();
      final date = show(hit['published_date'] ?? hit['date']);
      // A redacted URL is no longer the original destination. Do not make it
      // clickable or keep a separate unredacted value for long-press copy.
      if (uri == null ||
          !const {'http', 'https'}.contains(uri.scheme) ||
          uri.host.isEmpty ||
          uri.userInfo.isNotEmpty ||
          show(address) != address) {
        heading(title);
        note(address);
        note(snippet);
        continue;
      }
      body.add(ToolLink(uri, title.isEmpty ? uri.host : title, snippet, date));
    }
  }

  void browser() {
    final args = name == 'browser_use' ? row(a['arguments']) : a;
    final action = name == 'browser_use'
        ? a['action']
        : name.substring('browser_'.length);
    final verb = switch (action) {
      'tabs' => t('管理标签页', 'Tabs'),
      'navigate' => t('打开网页', 'Navigate'),
      'snapshot' => t('读取页面', 'Snapshot'),
      'find' => t('查找元素', 'Find'),
      'click' => t('点击', 'Click'),
      'type' => t('输入', 'Type'),
      'fill_form' => t('填写表单', 'Fill form'),
      'select_option' => t('选择选项', 'Select option'),
      'hover' => t('悬停', 'Hover'),
      'drag' => t('拖动', 'Drag'),
      'press_key' => t('按键', 'Press key'),
      'scroll' => t('滚动', 'Scroll'),
      'wait_for' => t('等待', 'Wait'),
      'take_screenshot' => t('截图', 'Screenshot'),
      'handle_dialog' => t('处理对话框', 'Handle dialog'),
      'file_upload' => t('上传文件', 'Upload files'),
      'drop' => t('拖放文件', 'Drop files'),
      'evaluate' => t('执行脚本', 'Evaluate'),
      'fill_saved_login' => t('填入保存的登录信息', 'Fill saved login'),
      'console_messages' => t('控制台日志', 'Console messages'),
      'network_requests' => t('网络请求', 'Network requests'),
      'network_request' => t('请求详情', 'Request details'),
      'downloads' => t('下载记录', 'Downloads'),
      'emulate_media' => t('模拟媒体环境', 'Emulate media'),
      _ => action,
    };
    param('操作', 'Action', verb);
    param('标签操作', 'Tab action', args['action']);
    param('网址', 'URL', args['url']);
    param('标签页', 'Tab', args['tab_id']);
    param('元素', 'Element', args['element'] ?? args['start_element']);
    param('目标', 'Target', args['target'] ?? args['start_target']);
    param('结束位置', 'Destination', args['end_element'] ?? args['end_target']);
    final sensitive =
        privateToolKey('${args['element']} ${args['target']}') ||
        action == 'fill_saved_login';
    if (!sensitive) {
      param('文本', 'Text', args['text'] ?? args['regex'] ?? args['text_gone']);
    }
    param('按键', 'Key', args['key']);
    param('方向', 'Direction', args['direction']);
    param('级别', 'Level', args['level']);
    param('超时', 'Timeout', seconds(args['timeout']));
    param('等待时间', 'Wait', seconds(args['time']));
    param('滚动距离', 'Distance', args['amount'] ?? args['pixels']);
    param('整页截图', 'Full page', args['full_page']);
    param('包含静态资源', 'Static resources', args['include_static']);
    param('接受对话框', 'Accept dialog', args['accept']);
    param('颜色模式', 'Color scheme', args['color_scheme']);
    param('文件', 'Files', args['paths']);
    param('下载 ID', 'Download ID', args['download_id']);
    param('请求 ID', 'Request ID', args['request_id']);
    param('选项', 'Options', args['values']);
    param('脚本', 'Script', args['function'], code: true);
    for (final item in rows(args['fields'])) {
      final key = show(item['element'] ?? item['target']);
      final hidden =
          privateToolKey('$key ${item['type']}') || key.contains('密码');
      param(
        key.isEmpty ? '字段' : key,
        key.isEmpty ? 'Field' : key,
        hidden ? '•••' : item['value'],
      );
    }
    void tab(Row item) {
      heading(item['title']);
      if (item['url'] != args['url']) note(item['url']);
      if (item['current'] == true) note(t('当前标签页', 'Current tab'));
    }

    if (r['tabs'] is List) {
      final tabs = rows(r['tabs']).toList();
      stats([t('${tabs.length} 个标签页', '${tabs.length} tabs')]);
      for (final item in tabs) {
        tab(item);
      }
    } else if (r['tab'] is Map) {
      tab(row(r['tab']));
    }
    if (!failed) text(r['message']);
    text(r['notes']);
    field('对话框', 'Dialog', row(r['dialog'])['message']);
    if (r['matches'] is List) {
      final matches = rows(r['matches']).toList();
      stats([count(matches.length)]);
      for (final m in matches) {
        text(m['line'] ?? m['text'] ?? m['name']);
      }
    }
    for (final m in rows(r['messages'])) {
      text(m['message'], label: str(m['level']));
    }
    for (final request in [
      ...rows(r['requests']),
      if (r['request'] is Map) row(r['request']),
    ]) {
      stats([
        str(request['method']),
        show(request['status'] ?? request['failed']),
        str(request['type']),
      ]);
      text(request['url']);
    }
    if (r['downloads'] is List && (r['downloads'] as List).isEmpty) {
      note(t('没有下载记录', 'No downloads'));
    }
    for (final d in rows(r['downloads'])) {
      heading(d['filename'] ?? d['fileName'] ?? d['name']);
      note(d['path'] ?? d['url']);
      final received = bytes(
        d['received'] ?? d['received_bytes'] ?? d['receivedBytes'],
      );
      final total = bytes(
        d['total'] ?? d['total_bytes'] ?? d['totalBytes'] ?? d['size'],
      );
      final speed = bytes(d['bytesPerSecond']);
      stats([
        switch (d['state'] ?? d['status']) {
          'progressing' => t('下载中', 'Downloading'),
          'completed' => t('已完成', 'Completed'),
          'interrupted' => t('中断', 'Interrupted'),
          'cancelled' => t('取消', 'Cancelled'),
          _ => str(d['state'] ?? d['status']),
        },
        [received, total].where((v) => v.isNotEmpty).join(' / '),
        if (speed.isNotEmpty) '$speed/s',
      ]);
      text(d['error'], style: ToolStyle.error);
    }
    if (action == 'evaluate' && r.containsKey('result')) {
      code(publicToolValue(r['result']), t('返回值', 'Return value'));
    }
    field('截图', 'Screenshot', r['screenshot_path']);
    final snap = row(r['snapshot']);
    if (snap['kind'] == 'none') {
      note(t('页面无变化', 'Page unchanged'));
    } else {
      code(
        snap['text'] ?? (r['snapshot'] is String ? r['snapshot'] : null),
        snap['kind'] == 'diff'
            ? t('页面变化', 'Page changes')
            : t('页面快照', 'Page snapshot'),
      );
    }
  }

  void computer() {
    final action = str(a['action'] ?? r['action']);
    final label = webComputerActions[action];
    param('操作', 'Action', label == null ? action : t(label.$1, label.$2));
    final delivery = a['delivery'] ?? r['delivery'];
    if (delivery != null) {
      param(
        '投递方式',
        'Delivery',
        delivery == 'foreground'
            ? t('前台', 'Foreground')
            : t('后台', 'Background'),
      );
    }
    final args = row(publicToolValue(a['arguments']));
    final sensitive =
        privateToolKey('${args['target']} ${args['element']}') ||
        '${args['target']}'.contains('密码');
    for (final e in args.entries) {
      final key = switch (e.key) {
        'window' || 'window_ref' => t('窗口', 'Window'),
        'app' || 'app_name' => t('应用', 'App'),
        'target' || 'element' || 'element_ref' => t('目标', 'Target'),
        'text' => t('文本', 'Text'),
        'steps' => t('操作步骤', 'Steps'),
        'script' => t('脚本', 'Script'),
        _ => e.key,
      };
      param(
        key,
        key,
        sensitive && {'text', 'value'}.contains(e.key) ? '•••' : e.value,
        code: e.key == 'script',
      );
    }
    String dispatch(Object? value) => switch (value) {
      'verified' => t('已验证', 'Verified'),
      'dispatched_unverified' => t('已投递，尚未验证', 'Sent, not verified'),
      'not_dispatched' => t('未投递', 'Not sent'),
      _ => '',
    };
    heading(dispatch(r['dispatch']));
    final steps = r['completed'] ?? r['steps'] ?? r['results'];
    if (steps is List) {
      for (final (i, s) in rows(steps).indexed) {
        final action = show(s['action'] ?? s['name']);
        final title = webComputerActions[action];
        heading('${i + 1}. ${title == null ? action : t(title.$1, title.$2)}');
        stats([dispatch(s['dispatch']), str(s['condition'])]);
        if (s['error'] != null) {
          text(s['error'], style: ToolStyle.error);
        } else {
          text(s['message'] ?? s['result'] ?? s['output']);
        }
      }
    }
    if (r['remaining'] != null) {
      field('未执行步数', 'Steps remaining', r['remaining']);
    }
    final rest = {...r}
      ..removeWhere(
        (k, v) => const {
          'completed',
          'remaining',
          'action',
          'delivery',
          'success',
          'dispatch',
          'error',
          'error_message',
          'status',
          'steps',
          'results',
          'truncated',
          'warning',
          'warnings',
          'message',
          'image_attached',
          'image_error',
        }.contains(k),
      );
    if (!failed) text(r['message']);
    final clean = row(publicToolValue(rest));
    for (final entry in clean.entries) {
      if (entry.value is String) {
        text(entry.value, label: entry.key);
      } else {
        code(
          const JsonEncoder.withIndent('  ').convert(entry.value),
          entry.key,
        );
      }
    }
  }
}
