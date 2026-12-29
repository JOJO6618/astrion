part of '../tool_report.dart';

extension _Files on _Report {
  bool files() {
    switch (name) {
      case 'read_file':
        readFile();
      case 'write_file':
        param('路径', 'Path', path);
        final append = a['append'] == true || r['mode'] == 'a';
        param(
          '写入方式',
          'Mode',
          append ? t('追加', 'Append') : t('覆盖', 'Overwrite'),
        );
        if (!success) return true;
        final n = r['size'];
        stats([
          if (n is num) t('写入 $n 个字符', '$n characters written'),
          bytes(r['file_size']),
        ]);
        if (r['remote_source'] == null) {
          final written = str(
            append ? a['content'] : r['new_file'] ?? a['content'],
          );
          numbered(
            written,
            1,
            label: append
                ? t('追加内容', 'Appended text')
                : t('写入内容', 'Written text'),
            marker: '+',
          );
        }
      case 'edit_file':
        param('路径', 'Path', path);
        if (failed || r['write_performed'] == false) {
          if (r['write_performed'] == false) note(t('未写入文件', 'File unchanged'));
          return true;
        }
        final details = rows(
          r['details'],
        ).where((v) => v['status'] == 'success').toList();
        final groups =
            r['replacement_groups'] ??
            (details.isEmpty ? null : details.length);
        final found = r['found_matches'], replaced = r['replacements'];
        stats([
          if (groups is num) t('$groups 组替换', '$groups groups'),
          if (found is num) t('匹配 $found 处', '$found matches'),
          if (replaced is num) t('已替换 $replaced 处', '$replaced replaced'),
        ]);
        if (r['remote_source'] == null && success && details.isNotEmpty) {
          patch(_editLines(details));
        } else if (r['diff'] is String) {
          code(r['diff'], 'Diff');
        } else if (raw == null) {
          final changes = rows(a['replacements']);
          if (changes.isNotEmpty) {
            param('拟替换组数', 'Proposed groups', changes.length);
          }
        }
      case 'rename_file':
        param('原路径', 'From', a['old_path'] ?? a['source'] ?? r['old_path']);
        param('新路径', 'To', a['new_path'] ?? a['destination'] ?? r['new_path']);
      case 'create_folder':
      case 'create_file':
      case 'delete_file':
        param('路径', 'Path', path.isEmpty ? a['directory'] : path);
      case 'git_review_changes':
      case 'git_review_diff':
      case 'git_review_read':
        git();
      case 'view_image':
      case 'view_video':
      case 'vlm_analyze':
      case 'ocr_image':
        param(
          '路径',
          'Path',
          a['image_path'] ??
              (path.isEmpty ? row(r['media_ref'])['source_path'] : path),
        );
        param('问题', 'Question', a['prompt'] ?? a['question']);
        final modalities = strings(a['modalities']);
        param('读取内容', 'Read', [
          for (final m in modalities)
            switch (m) {
              'frames' => t('画面', 'Frames'),
              'audio' => t('音频', 'Audio'),
              _ => m,
            },
        ]);
        param('起始时间', 'Start', seconds(a['start']));
        param('结束时间', 'End', seconds(a['end']));
        param('采样帧率', 'Sampling fps', a['fps']);
        final resolution = row(a['resolution']);
        param(
          '采样分辨率',
          'Sampling resolution',
          resolution['width'] is num && resolution['height'] is num
              ? "${resolution['width']} × ${resolution['height']}"
              : a['resolution'],
        );
        final duration = r['duration_seconds'];
        final w = r['width'], h = r['height'], fps = r['source_fps'];
        stats([
          bytes(r['file_size'] ?? r['size'] ?? row(r['media_ref'])['size']),
          if (duration is num) seconds(duration),
          if (w is num && h is num) '$w × $h',
          if (fps is num) '$fps fps',
          if (r['has_audio'] is bool)
            r['has_audio'] == true
                ? t('有音轨', 'Audio track')
                : t('无音轨', 'No audio track'),
        ]);
        final page = r['page_seconds'];
        if (page is List && page.length == 2) {
          field(
            '采样区间',
            'Sample range',
            '${seconds(page.first)} – ${seconds(page.last)}',
          );
        }
        field('采样帧数', 'Frames', r['frame_count']);
        field('音频读取', 'Audio', switch (r['audio_status']) {
          'present' => t('已读取', 'Included'),
          'absent' => t('无音频', 'No audio'),
          'not_requested' => null,
          _ => r['audio_status'],
        });
        if (r['next_cursor'] != null) {
          note(t('还有后续内容', 'More samples available'));
        }
        text(r['ocr_text'] ?? r['analysis'] ?? r['text'] ?? r['content']);
      default:
        return false;
    }
    return true;
  }

  void readFile() {
    final mode =
        r['type'] ??
        a['type'] ??
        (r['matches'] is List
            ? 'search'
            : r['segments'] is List
            ? 'extract'
            : 'read');
    param('路径', 'Path', path);
    if (mode == 'search') {
      param('搜索', 'Search', a['query'] ?? r['query']);
      param('区分大小写', 'Case sensitive', a['case_sensitive']);
      param('最多返回', 'Limit', a['max_matches']);
      param('上文行数', 'Lines before', a['context_before']);
      param('下文行数', 'Lines after', a['context_after']);
    } else if (mode == 'read' &&
        (a['start_line'] != null || a['end_line'] != null)) {
      param(
        '指定范围',
        'Requested range',
        a['end_line'] == null
            ? 'L${a['start_line']}–'
            : range(a['start_line'] ?? 1, a['end_line']),
      );
    }
    param('字符上限', 'Character limit', a['max_chars']);
    if (failed || raw == null) return;
    final size = bytes(r['file_size'] ?? r['size']);
    if (mode == 'search' || mode == 'extract') {
      final search = mode == 'search';
      final list = rows(r[search ? 'matches' : 'segments']).toList();
      if (list.isEmpty) {
        if (success) {
          note(
            search
                ? t('没有匹配内容', 'No matches')
                : t('没有提取到内容', 'No extracted text'),
          );
        }
        return;
      }
      stats([
        if (search)
          t('返回 ${list.length} 个匹配片段', '${list.length} matching excerpts')
        else
          t('${list.length} 个片段', '${list.length} excerpts'),
        size,
      ]);
      for (final part in list) {
        final start = part['line_start'] ?? part['start_line'];
        final end = part['line_end'] ?? part['end_line'];
        final hits = part['hits'];
        numbered(
          str(part['snippet'] ?? part['content'] ?? part['text']),
          start,
          label: [
            str(part['label']),
            range(start, end),
          ].where((s) => s.isNotEmpty).join('  '),
          hits: hits is List ? hits.whereType<int>().toSet() : const {},
        );
      }
    } else {
      final start = r['line_start'] ?? r['start_line'] ?? a['start_line'];
      final total = r['total_lines'];
      stats([size, if (total is num) t('共 $total 行', '$total lines')]);
      final content = str(r['content'] ?? r['text']);
      if (content.isEmpty && success) note(t('文件为空', 'Empty file'));
      numbered(
        content,
        start,
        label: range(start, r['line_end'] ?? r['end_line']),
      );
    }
  }

  void numbered(
    String source,
    Object? start, {
    String label = '',
    String marker = '',
    Set<int> hits = const {},
  }) {
    if (source.isEmpty) return;
    final safe = redactToolText(source);
    body.add(
      ToolCopy(
        redactToolText(label.isEmpty ? t('内容', 'Content') : label),
        safe,
      ),
    );
    var index = 0;
    for (final line in const LineSplitter().convert(safe)) {
      final n = start is int && start > 0 ? start + index : null;
      body.add(ToolLine(n, marker, line, hit: hits.contains(n)));
      index++;
    }
  }

  void patch(List<ToolLine> lines) {
    if (lines.isEmpty) return;
    body.add(
      ToolCopy('Diff', lines.map((l) => '${l.marker}${l.text}').join('\n')),
    );
    body.addAll(lines);
  }

  void git() {
    param('文件', 'File', path);
    param('版本', 'Revision', a['revision']);
    param('偏移量', 'Offset', a['offset']);
    param('上下文行数', 'Context lines', a['context']);
    param('起始行', 'Start line', a['start_line']);
    param('上限', 'Limit', a['limit']);
    field('提交', 'Commit', r['sha'] ?? r['commit']);
    field('基准', 'Base', r['base_sha']);
    field('目标', 'Head', r['head_sha']);
    if (r['binary'] == true) note(t('二进制文件', 'Binary file'));
    if (r['files'] is List) {
      field('变更文件数', 'Files changed', r['total_files']);
      for (final f in rows(r['files'])) {
        final old = str(f['old_path']);
        final current = str(f['path']);
        heading(old.isNotEmpty && old != current ? '$old → $current' : current);
        stats([
          str(f['status']),
          if (f['additions'] != null) '+${f['additions']}',
          if (f['deletions'] != null) '−${f['deletions']}',
        ]);
      }
    }
    if (name == 'git_review_read') {
      numbered(
        strings(r['lines']).join('\n'),
        r['start_line'] ?? a['start_line'],
      );
    } else if (r['lines'] is List) {
      final lines = <ToolLine>[];
      for (final l in rows(r['lines'])) {
        final marker = switch (l['kind']) {
          'add' => '+',
          'delete' => '-',
          'context' => ' ',
          _ => '',
        };
        final n = l['new_line'] ?? l['old_line'];
        lines.add(ToolLine(n is int ? n : null, marker, show(l['text'])));
      }
      patch(lines);
    } else {
      code(r['diff'] ?? r['patch'], 'Diff');
    }
    if (r['has_more'] == true || r['next_start_line'] is num) {
      note(t('还有后续内容', 'More available'));
    }
  }
}

List<ToolLine> _editLines(List<Row> details) {
  final lines = <ToolLine>[];
  for (final detail in details) {
    List<String> source(String side) {
      final value = detail['${side}_string'];
      if (value is String) {
        return const LineSplitter().convert(redactToolText(value));
      }
      return strings(detail['${side}_lines']).map(redactToolText).toList();
    }

    final old = source('old'), next = source('new');
    final contexts = rows(detail['contexts']).toList();
    final matches = detail['matched_lines'];
    final matched = matches is List
        ? matches.whereType<int>().toList()
        : <int>[];
    if (contexts.isEmpty) {
      for (final start in matched.take(
        number(
          detail['replacements'],
          detail['replace_all'] == true ? matched.length : 1,
        ).clamp(0, matched.length),
      )) {
        contexts.add({'old_start_line': start});
      }
      if (contexts.isEmpty) contexts.add({});
    }
    // Keep unchanged edges of a multi-line replacement as context once.
    var prefix = 0, suffix = 0;
    while (prefix < old.length &&
        prefix < next.length &&
        old[prefix] == next[prefix]) {
      prefix++;
    }
    while (suffix + prefix < old.length &&
        suffix + prefix < next.length &&
        old[old.length - suffix - 1] == next[next.length - suffix - 1]) {
      suffix++;
    }
    var offset = 0;
    for (final (i, c) in contexts.indexed) {
      if (lines.isNotEmpty) lines.add(const ToolLine(null, '', '⋯'));
      final start =
          c['old_start_line'] ?? (i < matched.length ? matched[i] : null);
      int? at(int delta) => start is int ? start + delta : null;
      void contextLines(String key, int shift) {
        for (final l in rows(c[key])) {
          final n = l['line'];
          lines.add(
            ToolLine(
              n is int ? n + shift : null,
              ' ',
              redactToolText(str(l['text'])),
            ),
          );
        }
      }

      contextLines('before_lines', offset);
      for (var j = 0; j < prefix; j++) {
        lines.add(ToolLine(at(j + offset), ' ', old[j]));
      }
      for (var j = prefix; j < old.length - suffix; j++) {
        lines.add(ToolLine(at(j), '-', old[j]));
      }
      for (var j = prefix; j < next.length; j++) {
        lines.add(
          ToolLine(
            at(j + offset),
            j < next.length - suffix ? '+' : ' ',
            next[j],
          ),
        );
      }
      offset += next.length - old.length;
      contextLines('after_lines', offset);
    }
  }
  return lines;
}
