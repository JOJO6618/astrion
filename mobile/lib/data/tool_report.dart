import 'dart:convert';

import 'tool_parts.dart';
import 'tool_privacy.dart';
import 'web_tool_status.g.dart' show webComputerActions;
import 'wire.dart';

part 'tool_reports/files.dart';
part 'tool_reports/process.dart';
part 'tool_reports/web.dart';
part 'tool_reports/work.dart';
part 'tool_reports/knowledge.dart';

int? commandExitCode(Row result) {
  final code =
      result['return_code'] ?? result['exit_code'] ?? result['returncode'];
  return code is int ? code : int.tryParse('$code');
}

// Keep references to the original snapshot only. The view owns the formatted
// report for as long as the user keeps this step expanded.
ToolFormatter toolFormatter(
  String name,
  Object? args,
  Object? result,
  String status,
  bool failed,
) =>
    (zh) => _Report(
      name,
      row(toolValue(args)),
      toolValue(result),
      status,
      failed,
      zh,
    ).build();

class _Report {
  _Report(this.name, this.a, this.raw, this.status, this.failed, this.zh)
    : r = row(raw);
  final String name, status;
  final Row a, r;
  final Object? raw;
  final bool failed, zh;
  final report = ToolReport();
  List<ToolPart> get body => report.results;
  String t(String cn, String en) => zh ? cn : en;
  String show(Object? v) {
    if (v == null) return '';
    if (v is bool) return v ? t('是', 'Yes') : t('否', 'No');
    if (v is List) {
      return v.map(show).where((s) => s.isNotEmpty).join(zh ? '、' : ', ');
    }
    if (v is Map) {
      final clean = publicToolValue(v);
      return clean == null
          ? ''
          : const JsonEncoder.withIndent('  ').convert(clean);
    }
    return redactToolText(v.toString());
  }

  void param(String cn, String en, Object? value, {bool code = false}) {
    final s = show(value);
    if (s.trim().isEmpty) return;
    report.parameters.add(
      ToolText(
        s,
        label: t(cn, en),
        style: code ? ToolStyle.code : ToolStyle.secondary,
      ),
    );
  }

  void field(String cn, String en, Object? value) =>
      text(value, label: t(cn, en));
  void text(
    Object? value, {
    String label = '',
    ToolStyle style = ToolStyle.plain,
  }) {
    final s = show(value);
    if (s.trim().isEmpty) return;
    body.add(ToolText(s, label: label, style: style));
  }

  void heading(Object? value) => text(value, style: ToolStyle.heading);
  void note(Object? value) => text(value, style: ToolStyle.secondary);
  void stats(Iterable<String> parts) {
    final values = parts
        .where((e) => e.isNotEmpty)
        .map(redactToolText)
        .toList();
    if (values.isNotEmpty) body.add(ToolStats(values));
  }

  void code(Object? value, [String label = '']) =>
      text(value, label: label, style: ToolStyle.code);
  void markdown(Object? value) => text(value, style: ToolStyle.markdown);
  String bytes(Object? v) {
    if (v is! num || v < 0) return '';
    if (v < 1024) return '$v B';
    if (v < 1048576) return '${(v / 1024).toStringAsFixed(1)} KB';
    return '${(v / 1048576).toStringAsFixed(1)} MB';
  }

  String seconds(Object? n) => n is num ? '$n${t(' 秒', ' s')}' : '';
  String range(Object? start, Object? end) {
    if (start is! num) return '';
    return end is num && end != start ? 'L$start–$end' : 'L$start';
  }

  String count(int n) => t('$n 条结果', '$n results');
  String get path => str(a['file_path'] ?? a['path'] ?? r['path']);
  bool get success => r['success'] == true;

  ToolReport build() {
    final remote = row(r['remote_source']);
    if (remote.isNotEmpty) {
      param(
        '执行位置',
        'Location',
        [remote['device'], remote['workspace']].whereType<String>().join(' / '),
      );
    }
    if (!files() && !process() && !web() && !work() && !knowledge()) custom();
    final special = switch (status) {
      'pending' ||
      'pending_approval' ||
      'awaiting_approval' ||
      'awaiting_plan_approval' => t('待审批', 'Awaiting approval'),
      'awaiting_user_answer' => t('等待回答', 'Awaiting answer'),
      'rejected' || 'denied' => t('已拒绝', 'Rejected'),
      'cancelled' || 'canceled' => t('已取消', 'Cancelled'),
      'interrupted' || 'stopped' => t('已中断', 'Interrupted'),
      'expired' => t('已过期', 'Expired'),
      _ => '',
    };
    if (special.isNotEmpty) note(special);
    if (raw is String && body.isEmpty) text(raw);
    if (body.isEmpty &&
        !failed &&
        r['message'] != null &&
        !name.startsWith('mcp__')) {
      text(r['message']);
    }
    if (r['truncated'] == true) note(t('输出已截断', 'Output truncated'));
    final warnings = <String>{
      for (final k in [
        'warning',
        'warnings',
        'versioning_error',
        'history_error',
        'image_error',
        'media_storage_error',
        'recovery',
      ])
        show(r[k]),
    }..remove('');
    for (final warning in warnings) {
      note(warning);
    }
    if (failed || r['error'] != null || r['error_message'] != null) {
      final error =
          r['error'] ??
          r['error_message'] ??
          r['reason'] ??
          (name.startsWith('mcp__') ? null : r['message']);
      final message = show(row(error)['message'] ?? error);
      if (message.isNotEmpty &&
          !body.whereType<ToolText>().any((e) => e.text == message)) {
        body.insert(0, ToolText(message, style: ToolStyle.error));
      } else if (message.isEmpty &&
          special.isEmpty &&
          !body.whereType<ToolText>().any((e) => e.style == ToolStyle.error)) {
        body.insert(
          0,
          ToolText(
            t('未能完成这项操作', 'The operation failed'),
            style: ToolStyle.error,
          ),
        );
      }
    }
    if (body.isEmpty &&
        report.parameters.isEmpty &&
        raw != null &&
        r['media_ref'] == null &&
        r['media_refs'] == null) {
      note(t('没有可显示的结果', 'No displayable result'));
    }
    return report;
  }

  // Separate readable output from additional business data. Neither the full
  // response envelope nor the raw arguments are offered as a JSON fallback.
  void custom() {
    final mcp = name.startsWith('mcp__');
    if (mcp) {
      final location = [
        r['server_name'],
        r['tool_name'],
      ].whereType<String>().where((s) => s.isNotEmpty).join(' / ');
      param('工具', 'Tool', location.isEmpty ? name : location);
    }
    final args = row(publicToolValue(a));
    for (final e in args.entries) {
      if (e.key == 'intent') continue;
      final key = switch (e.key) {
        'path' || 'file_path' => t('路径', 'Path'),
        'name' => t('名称', 'Name'),
        'question' => t('问题', 'Question'),
        'query' => t('查询', 'Query'),
        'url' => t('网址', 'URL'),
        _ => e.key,
      };
      param(key, key, e.value, code: e.value is Map);
    }
    if (raw == null) return;
    // The Host keeps an MCP raw_result and a short message/preview next to
    // content. Do not traverse the duplicate payload or reveal transport data.
    Object? source = raw;
    if (mcp && r.isNotEmpty) {
      final hasBody =
          rows(r['content']).isNotEmpty ||
          str(r['content']).isNotEmpty ||
          r['structured_content'] != null ||
          r['structuredContent'] != null;
      source = {...r}
        ..removeWhere(
          (key, value) =>
              const {
                'preview',
                'raw_result',
                'server_id',
                'server_name',
                'tool_alias',
                'tool_name',
                'is_error',
                'elapsed_ms',
                'media_storage_error',
              }.contains(key) ||
              key == 'message' && hasBody,
        );
      final elapsed = r['elapsed_ms'];
      if (elapsed is num) note(t('耗时 $elapsed ms', 'Duration $elapsed ms'));
    }
    final clean = publicToolValue(source);
    final visible = <String>{};
    Object? remaining(Object? item, {bool root = false}) {
      if (item is List) {
        final values = item
            .map((v) => remaining(v))
            .whereType<Object>()
            .toList();
        return values.isEmpty ? null : values;
      }
      if (item is Map) {
        final other = <String, dynamic>{};
        for (final e in item.entries) {
          final k = e.key.toString();
          if (root &&
              (const {
                    'success',
                    'error',
                    'error_message',
                    'truncated',
                    'warning',
                    'warnings',
                  }.contains(k) ||
                  args[k] == e.value)) {
            continue;
          }
          if (k == 'type' && e.value == 'text') continue;
          final v =
              const {
                'text',
                'title',
                'message',
                'answer',
                'output',
                'content',
                'summary',
                'description',
                'snippet',
                'result',
                'structuredContent',
                'structured_content',
                'data',
                'results',
                'items',
                'records',
              }.contains(k)
              ? remaining(e.value)
              : e.value;
          if (v != null) other[k] = v;
        }
        return other.isEmpty ? null : other;
      }
      if (item is String) {
        if (visible.add(item)) text(item);
        return null;
      }
      return item;
    }

    final extra = remaining(clean, root: true);
    if (extra != null) {
      body.add(ToolJson(extra));
    } else if (body.isEmpty &&
        !failed &&
        !r.containsKey('media_ref') &&
        !r.containsKey('media_refs')) {
      note(t('没有可显示的结果', 'No displayable result'));
    }
  }
}
