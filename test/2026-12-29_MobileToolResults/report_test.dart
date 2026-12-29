import 'dart:convert';

import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/data/tool_parts.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversationDisplay/projection_test.dart' show tool;

ChatItem step(
  String name,
  Row args,
  Object? result, {
  Lane lane = Lane.agent,
  bool live = false,
}) {
  if (live) {
    return liveItems(
      {
        'messages': [
          {
            'id': 'row',
            'actions': [
              {
                'type': 'tool',
                'tool': {
                  'id': 'c',
                  'name': name,
                  'arguments': args,
                  'result': result,
                },
              },
            ],
          },
        ],
      },
      lane,
      'ws',
    ).single;
  }
  return historyItems(
    history: tool('c', name, args: jsonEncode(args), result: result),
    lane: lane,
    aliases: {},
    workspace: 'ws',
  ).single;
}

String display(ToolReport report) => [...report.parameters, ...report.results]
    .map(
      (p) => switch (p) {
        ToolText() => '${p.label} ${p.text}',
        ToolStats() => p.values.join(' '),
        ToolTask() => '${p.done} ${p.title}',
        ToolLine() => '${p.number}${p.marker}${p.text}',
        ToolCopy() => p.text,
        ToolJson() => jsonEncode(p.value),
        ToolLink() => '${p.title} ${p.snippet} ${p.url} ${p.date}',
      },
    )
    .join('\n');
ToolReport report(String name, Row args, Row result) =>
    step(name, args, result).tool!.format!(true);

void main() {
  test(
    'file JSON is text, including arrays, indentation, blanks and terminal newline',
    () {
      const source = '[\n  {"theme":"dark","gap":8},\n\n  {"gap":4}\n]\n';
      final parsed = report(
        'read_file',
        {'path': 'a.json', 'type': 'read'},
        {
          'success': true,
          'line_start': 4,
          'line_end': 8,
          'total_lines': 26,
          'content': source,
        },
      );
      expect(parsed.results.whereType<ToolCopy>().single.text, source);
      expect(parsed.results.whereType<ToolLine>().map((e) => e.number), [
        4,
        5,
        6,
        7,
        8,
      ]);
      expect(parsed.results.whereType<ToolLine>().elementAt(2).text, '');
      expect(display(parsed), contains('共 26 行'));
    },
  );
  test(
    'read modes keep query, matched lines, segment names and empty results',
    () {
      final match = report(
        'read_file',
        {'path': 'lib/menu.dart', 'type': 'search', 'query': 'height'},
        {
          'success': true,
          'matches': [
            {
              'line_start': 3,
              'line_end': 4,
              'hits': [4],
              'snippet': 'menu\n  height: 44,',
            },
          ],
          'truncated': true,
        },
      );
      expect(match.results.whereType<ToolLine>().map((e) => e.hit), [
        false,
        true,
      ]);
      expect(display(match), contains('输出已截断'));
      expect(display(match), contains('搜索 height'));
      expect(
        display(
          report(
            'read_file',
            {'type': 'search'},
            {'success': true, 'matches': []},
          ),
        ),
        contains('没有匹配内容'),
      );
      final segments = report(
        'read_file',
        {'type': 'extract'},
        {
          'segments': [
            {
              'label': '入口',
              'line_start': 8,
              'line_end': 12,
              'content': 'main()',
            },
          ],
        },
      );
      expect(segments.results.whereType<ToolCopy>().single.label, '入口  L8–12');
    },
  );
  test('write append never shows the old file or repeats the path', () {
    final parsed = report(
      'write_file',
      {'file_path': 'lib/a', 'append': true, 'content': 'B\n'},
      {'success': true, 'path': 'lib/a', 'size': 2, 'new_file': 'A\nB\n'},
    );
    expect(parsed.results.whereType<ToolCopy>().single.text, 'B\n');
    expect(display(parsed), contains('追加'));
    expect('lib/a'.allMatches(display(parsed)), hasLength(1));
  });
  test(
    'multiple edits retain real contexts, changed lines and hunk offsets',
    () {
      final parsed = report(
        'edit_file',
        {'file_path': 'lib/a'},
        {
          'success': true,
          'replacement_groups': 1,
          'found_matches': 2,
          'replacements': 2,
          'details': [
            {
              'status': 'success',
              'old_string': 'x\nold\ny',
              'new_string': 'x\nnew\nnext\ny',
              'contexts': [
                {
                  'old_start_line': 2,
                  'before_lines': [
                    {'line': 1, 'text': 'begin'},
                  ],
                  'after_lines': [
                    {'line': 5, 'text': 'end'},
                  ],
                },
                {'old_start_line': 11},
              ],
            },
          ],
        },
      );
      final lines = parsed.results.whereType<ToolLine>().toList();
      expect(lines.where((e) => e.marker == '-').map((e) => e.number), [3, 12]);
      expect(lines.where((e) => e.marker == '+').map((e) => e.number), [
        3,
        4,
        13,
        14,
      ]);
      expect(lines.singleWhere((e) => e.text == 'end').number, 6);
      expect(
        parsed.results.whereType<ToolCopy>().single.text,
        contains(' x\n-old\n+new\n+next\n y'),
      );
      expect(display(parsed), contains('已替换 2 处'));
    },
  );
  test(
    'failed edits and remote edits never invent applied lines from arguments',
    () {
      final args = {
        'file_path': 'lib/x',
        'replacements': [
          {'new_string': 'proposed'},
        ],
      };
      final rejected = report('edit_file', args, {
        'success': false,
        'error': 'missing',
        'write_performed': false,
        'details': [
          {'status': 'success', 'new_string': 'proposed'},
        ],
      });
      expect(display(rejected), contains('未写入文件'));
      expect(display(rejected), isNot(contains('proposed')));
      expect(rejected.results.first, isA<ToolText>());
      expect((rejected.results.first as ToolText).style, ToolStyle.error);
      expect((rejected.results.first as ToolText).text, 'missing');
      final remote = report('edit_file', args, {
        'success': true,
        'remote_source': {
          'device': 'Mac',
          'workspace': 'app',
          'binding': 'PRIVATE',
        },
        'replacements': 2,
      });
      expect(display(remote), contains('Mac / app'));
      expect(display(remote), isNot(contains(RegExp(r'proposed|PRIVATE'))));
      expect(remote.results.whereType<ToolLine>(), isEmpty);
    },
  );
  test(
    'all three process exit code spellings, original output and explicit zero',
    () {
      for (final key in ['return_code', 'exit_code', 'returncode']) {
        final args = {
          'command': 'dart analyze',
          'modified_files': ['lib/a', 'lib/b'],
          'timeout': 60,
        };
        final error = step('run_command', args, {
          key: 2,
          'output': '  failed\n',
          'stderr': 'test',
          'elapsed_ms': 1834,
        });
        expect(error.failed, isTrue);
        final parsed = error.tool!.format!(true);
        for (final word in [
          '退出码 2',
          '1.83 秒',
          'lib/a\nlib/b',
          '  failed\n',
          'test',
        ]) {
          expect(display(parsed), contains(word));
        }
        expect(
          display(report('run_command', args, {key: 0, 'success': true})),
          contains('退出码 0'),
        );
      }
    },
  );
  test(
    'background receipt, wait completion and terminal collection timeout differ',
    () {
      final background = display(
        report(
          'run_command',
          {'command': 'build', 'run_in_background': true},
          {
            'success': true,
            'status': 'running_background',
            'command_id': 'bg42',
          },
        ),
      );
      expect(background, contains('正在后台运行'));
      expect(background, contains('bg42'));
      expect(background, isNot(contains('退出码')));
      final wait = report(
        'sleep',
        {'wait_runcommand_id': 'bg42'},
        {
          'success': true,
          'result': {'return_code': 0, 'output': 'built', 'truncated': true},
        },
      );
      expect(display(wait), contains('built'));
      expect(display(wait), contains('输出已截断'));
      expect(
        display(
          report(
            'terminal_input',
            {'session_name': 'dev'},
            {'success': true, 'status': 'timeout'},
          ),
        ),
        contains('可能仍在运行'),
      );
      expect(
        display(
          report(
            'terminal_session',
            {'action': 'list'},
            {
              'sessions': [
                {
                  'session_name': 'dev',
                  'working_dir': 'src',
                  'is_running': true,
                },
              ],
            },
          ),
        ),
        contains('src'),
      );
    },
  );
  test(
    'search uses individual sources even with a summary, rejecting unsafe URLs',
    () {
      final search = report(
        'web_search',
        {'query': 'dart'},
        {
          'success': true,
          'summary': 'duplicate source list',
          'filters': {'provider': 'exa'},
          'results': [
            {
              'url': 'https://docs.example/path?q=42',
              'title': 'Docs',
              'content': 'One\n two',
              'published_date': '2026-12-29',
            },
            {'url': 'javascript:void(0)', 'title': 'No link'},
            {'url': 'https://u:PRIVATE@example.com/path', 'title': 'User info'},
            {'url': 'https://example.org/?token=PRIVATE', 'title': 'Secret'},
          ],
        },
      );
      final hit = search.results.whereType<ToolLink>().single;
      expect(hit.url.host, 'docs.example');
      expect(hit.snippet, 'One two');
      expect(hit.date, '2026-12-29');
      expect(
        display(search),
        isNot(contains(RegExp('PRIVATE|duplicate source list'))),
      );
    },
  );
  test(
    'browser and computer actions keep distinct statuses and mask secret fields',
    () {
      final browser = report(
        'browser_use',
        {
          'action': 'fill_form',
          'arguments': {
            'fields': [
              {'element': 'password', 'value': 'PRIVATE'},
            ],
          },
        },
        {
          'tab': {'title': 'Docs', 'url': 'https://example.org'},
          'snapshot': {'kind': 'diff', 'text': 'changed'},
          'requests': [
            {'method': 'GET', 'status': 204, 'url': 'https://example.org'},
          ],
        },
      );
      for (final expected in ['Docs', 'changed', 'GET 204']) {
        expect(display(browser), contains(expected));
      }
      expect(display(browser), isNot(contains('PRIVATE')));
      final tabs = report(
        'browser_tabs',
        {'action': 'list'},
        {
          'tabs': [
            {'title': 'Current', 'current': true},
          ],
        },
      );
      expect(display(tabs), contains('Current'));
      final computer = report(
        'computer_use',
        {
          'action': 'click',
          'arguments': {'target': 'Close'},
        },
        {
          'dispatch': 'dispatched_unverified',
          'delivery': 'background',
          'steps': [
            {
              'action': 'click',
              'dispatch': 'not_dispatched',
              'error': 'target missing',
            },
          ],
        },
      );
      expect(display(computer), contains('尚未验证'));
      expect(display(computer), contains('未投递'));
      expect(display(computer), contains('target missing'));
    },
  );
  test(
    'video metadata, actual sample range, audio and pagination survive without image data',
    () {
      final video = report(
        'view_video',
        {'path': 'recording.mp4'},
        {
          'success': true,
          'duration_seconds': 8.2,
          'width': 1080,
          'height': 1920,
          'source_fps': 30,
          'has_audio': true,
          'page_seconds': [2, 4],
          'frame_count': 4,
          'audio_status': 'present',
          'next_cursor': 'PRIVATE',
        },
      );
      for (final s in [
        '8.2 秒',
        '1080 × 1920',
        '30 fps',
        '有音轨',
        '2 秒 – 4 秒',
        '采样帧数 4',
        '还有后续内容',
      ]) {
        expect(display(video), contains(s));
      }
      expect(display(video), isNot(contains('PRIVATE')));
    },
  );
  test('to-do snapshots and subagent status keep per-item meaning', () {
    final todo = report(
      'todo_update_task',
      {'task_index': 1},
      {
        'todo_list': {
          'overview': '菜单',
          'tasks': [
            {'title': '修改', 'status': 'done'},
            {'title': '验证', 'status': 'pending'},
          ],
        },
      },
    );
    expect(todo.results.whereType<ToolTask>().map((t) => t.done), [
      true,
      false,
    ]);
    expect(display(todo), contains('1 / 2'));
    final agents = report('get_sub_agent_status', {}, {
      'success': true,
      'results': [
        {
          'name': 'review',
          'summary': 'check',
          'status': 'running',
          'task_id': 'PRIVATE',
        },
        {'name': 'test', 'status': 'idle', 'final_result': 'passed'},
      ],
    });
    for (final s in ['review', '运行中', '空闲', 'passed']) {
      expect(display(agents), contains(s));
    }
    expect(display(agents), isNot(contains('PRIVATE')));
  });
  test(
    'MCP preserves readable parts plus structured residual data without credentials or envelopes',
    () {
      final payload = {
        'success': true,
        'content': [
          {'type': 'text', 'text': '{"answer":"hello","api_key":"PRIVATE"}'},
          {'type': 'image', 'data': 'PRIVATE'},
        ],
        'structuredContent': {
          'cities': [
            {'city': 'Rome', 'temperature': 24, 'accessToken': 'PRIVATE'},
          ],
          'headers': {'X': 'PRIVATE'},
          'cookies': 'PRIVATE',
        },
        'request': {'body': 'PRIVATE'},
        'metadata': {'note': 'PRIVATE'},
      };
      final before = jsonEncode(payload);
      final parsed = report('mcp__weather__list', {
        'city': 'Rome',
        'authorization': 'PRIVATE',
      }, payload);
      expect(display(parsed), contains('hello'));
      expect(display(parsed), isNot(contains('PRIVATE')));
      final json = parsed.results.whereType<ToolJson>().single.value as Map;
      expect(json['structuredContent']['cities'].single['temperature'], 24);
      expect(jsonEncode(payload), before);
    },
  );
  test(
    'Host MCP mirrors and truncated previews never enter the rendered or copied data',
    () {
      final received = report('mcp__server__read', {}, {
        'server_name': 'Warehouse',
        'tool_name': 'products',
        'elapsed_ms': 120,
        'success': true,
        'message': 'PRIVATE',
        'preview': 'PRIVATE',
        'raw_result': {'answer': 'PRIVATE'},
        'server_id': 'PRIVATE',
        'content': [
          {'type': 'text', 'text': 'products available'},
        ],
        'structured_content': {'stock': 12, 'password': 'PRIVATE'},
      });
      final text = display(received);
      expect(text, contains('Warehouse / products'));
      expect(text, contains('products available'));
      expect(text, contains('stock'));
      expect(text, isNot(contains('PRIVATE')));
    },
  );
  test(
    'Electron batch completion and download counters retain their actual units',
    () {
      final downloads = report('browser_downloads', {}, {
        'downloads': [
          {
            'name': 'demo.zip',
            'received': 1024,
            'total': 4096,
            'state': 'progressing',
            'bytesPerSecond': 512,
          },
        ],
      });
      expect(display(downloads), contains('1.0 KB / 4.0 KB'));
      expect(display(downloads), contains('512 B/s'));
      final batch = report(
        'computer_use',
        {'action': 'run_steps'},
        {
          'success': false,
          'completed': [
            {'action': 'click', 'dispatch': 'verified'},
          ],
          'remaining': 2,
          'error': 'target missing',
        },
      );
      expect(display(batch), contains('已验证'));
      expect(display(batch), contains('未执行步数 2'));
      expect((batch.results.first as ToolText).text, 'target missing');
    },
  );
  test(
    'sensitive JSON values are masked without losing ordinary file fields',
    () {
      final parsed = report(
        'read_file',
        {'path': 'test.json'},
        {'success': true, 'content': '{"password":"PRIVATE","font":12}'},
      );
      final safe = jsonDecode(parsed.results.whereType<ToolCopy>().single.text);
      expect(safe['font'], 12);
      expect(safe['password'], '•••');
      expect(display(parsed), isNot(contains('PRIVATE')));
    },
  );
  test(
    'a tool has identical detail in Agent, Chat, a live snapshot and restored history',
    () {
      final outputs = <String>{};
      for (final lane in [Lane.agent, Lane.chat]) {
        for (final live in [false, true]) {
          final item = step(
            'read_file',
            {'path': 'demo', 'type': 'read'},
            {
              'success': true,
              'content': 'hello',
              'line_start': 7,
              'line_end': 7,
            },
            lane: lane,
            live: live,
          );
          outputs.add(display(item.tool!.format!(true)));
          expect(display(item.tool!.format!(false)), contains('Path demo'));
        }
      }
      expect(outputs, hasLength(1));
    },
  );
  test(
    'skills, workflow, schedule, worktree, plan and Git use the actual result',
    () {
      final samples = <(String, Row, Row, String)>[
        (
          'search_skills',
          {},
          {
            'summary': 'summary',
            'results': [
              {
                'skill_id': 'test',
                'snippets': [
                  {'line': 7, 'text': 'specific'},
                ],
              },
            ],
          },
          'specific',
        ),
        (
          'activate_workflow',
          {'name': 'setup'},
          {'success': true, 'message': 'begin setup'},
          'begin setup',
        ),
        (
          'query_schedules',
          {},
          {
            'success': true,
            'plans': [
              {
                'definition': {
                  'name': 'nightly',
                  'enabled': true,
                  'schedule': {
                    'type': 'weekly',
                    'days': [0, 1],
                    'times': ['08:30'],
                  },
                },
                'last_run': {'state': 'failed', 'reason': 'offline'},
              },
            ],
          },
          '周日 周一 08:30',
        ),
        (
          'enter_worktree',
          {
            'target': {'action': 'create', 'branch_name': 'topic'},
          },
          {
            'state': {'branch': 'topic', 'directory': 'repo/tree'},
          },
          'repo/tree',
        ),
        (
          'submit_plan',
          {},
          {'status': 'rejected', 'success': false, 'comment': 'revise plan'},
          'revise plan',
        ),
        (
          'ask_user',
          {'question': 'choose'},
          {'status': 'answered', 'answer_text': 'selected B'},
          'selected B',
        ),
        (
          'git_review_diff',
          {'path': 'file'},
          {
            'lines': [
              {'kind': 'add', 'text': 'line', 'new_line': 9},
            ],
          },
          '9+line',
        ),
        (
          'load_tools',
          {
            'tool_names': ['run'],
          },
          {
            'success': true,
            'loaded_now': ['run'],
            'unavailable': ['wait'],
          },
          '不可用 wait',
        ),
        (
          'conversation_search',
          {},
          {
            'results': [
              {'title': 'match', 'first_user_message': 'opening text'},
            ],
          },
          'opening text',
        ),
        (
          'read_chat_history',
          {},
          {
            'messages': [
              {'role': 'user', 'content': 'my question'},
            ],
          },
          'my question',
        ),
        (
          'update_project_memory',
          {'content': 'new memory'},
          {'success': true},
          'new memory',
        ),
        (
          'list_remote_workspaces',
          {},
          {
            'devices': [
              {'online': false, 'device_name': 'PC'},
            ],
          },
          '离线',
        ),
      ];
      for (final (name, args, result, needle) in samples) {
        expect(
          display(report(name, args, result)),
          contains(needle),
          reason: name,
        );
      }
    },
  );
}
