import 'dart:convert';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:astrion_mobile/network/remote.dart';

typedef Json = Map<String, dynamic>;

class Scenario {
  const Scenario(this.mode, this.turns, this.tools, {this.v2 = true});
  final String mode;
  final int turns, tools;
  final bool v2;
  bool get active => mode != 'idle';
  bool get changes => mode == 'intent' || mode == 'snapshot';
  String get key => '$mode-$turns-$tools-${v2 ? 'v2' : 'legacy'}';
}

// Serialize before sampling. Decode with the same cutoff as network/http.dart.
Future<Json> _decode(Uint8List input) async => input.length > 128 * 1024
    ? await Isolate.run(() => jsonDecode(utf8.decode(input)) as Json)
    : jsonDecode(utf8.decode(input)) as Json;

class ProbeHost implements Remote {
  @override
  final String scope = 'open-test-${DateTime.now().microsecondsSinceEpoch}';
  @override
  String get deviceName => 'Simulator';
  @override
  String get deviceId => 'sim';
  @override
  String get origin => 'https://example.invalid';

  final _clock = Stopwatch()..start();
  int get now => _clock.elapsedMicroseconds;
  int polls = 0, snapshots = 0, received = 0, responseTime = 0;
  String id = '';
  late List<Uint8List> _views, _deltas;

  void prepare(Scenario scene, String name) {
    id = name;
    polls = snapshots = received = responseTime = 0;
    const line =
        'lib/example_第一个文件.dart:41:  final value = current.value; // 这一行在对比中应当保留原文。\n';
    const paragraph = '先检查文件是否存在，再看当前进度。解析本次请求时保留已有的结果。';
    final result = jsonEncode({'success': true, 'content': line * 90});
    final history = <Json>[
      for (var i = 0; i < scene.turns - 1; i++) ...[
        {'role': 'user', 'message_id': 'u$i', 'content': '这是第 $i 轮'},
        {
          'role': 'assistant',
          'message_id': 'a$i',
          'content': '## 测试正文\n\n**上次**的进度\n\n- 第一项\n- 第二项\n\n$paragraph',
        },
      ],
      {'role': 'user', 'message_id': 'last', 'content': '请核对进展。'},
      for (var i = 0; i < scene.tools; i++) ...[
        {
          'role': 'assistant',
          'message_id': 'c$i',
          'content': '',
          'tool_calls': [
            {
              'id': 't$i',
              'function': {
                'name': 'read_file',
                'arguments': '{"path":"lib/data.dart"}',
              },
            },
          ],
        },
        {
          'role': 'tool',
          'message_id': 'r$i',
          'tool_call_id': 't$i',
          'content': result,
        },
      ],
      {'role': 'assistant', 'message_id': 'reply', 'content': paragraph},
    ];
    final task = {
      'task_id': 'task-$id',
      'conversation_id': id,
      'workspace_id': 'ws',
      'status': 'running',
    };
    Uint8List encode(Json body) => utf8.encode(jsonEncode({'data': body}));
    Json tool(int n) => {
      'id': 'call',
      'name': 'read_file',
      'intent': '核对项目 $n',
      'intent_complete': true,
      'response_message_id': 'live',
      'block_order': 1,
    };
    _views = [
      for (var n = 0; n <= 16; n++)
        encode({
          'conversation_id': id,
          'workspace_id': 'ws',
          'meta': {'model_key': 'm', 'title': '合成会话'},
          'messages': scene.v2 && n > 0 ? [] : history,
          if (scene.v2)
            'mobile_history': {
              'version': 'a' * 43,
              'count': history.length,
              'hashes': n > 0 ? [] : List.filled(history.length, 'b' * 43),
              if (n > 0) ...{
                'base': 'a' * 43,
                'runs': [
                  [0, history.length],
                ],
              },
            },
          'display': {
            'task': scene.active ? task : null,
            'state': {},
            'next_event_idx': 300 + n,
            'messages': [
              if (scene.changes)
                {
                  'id': 'live',
                  'actions': [
                    {
                      'type': 'tool',
                      'id': 'active',
                      'responseMessageId': 'live',
                      'start_idx': 299,
                      'blockOrder': 1,
                      'tool': {
                        'id': 'call',
                        'preparingId': 'call',
                        'name': 'read_file',
                        'status': 'preparing',
                        'arguments': {},
                        'intent_complete': true,
                        'intent_full': '核对项目 $n',
                        'intent_rendered': '核对项目 $n',
                      },
                    },
                  ],
                },
            ],
          },
        }),
    ];
    _deltas = [
      for (var n = 1; n <= 16; n++)
        encode({
          ...task, 'window_start': 0,
          'events': [
            if (scene.changes)
              {'idx': 299 + n, 'type': 'tool_intent', 'data': tool(n)},
          ],
          'next_offset': scene.changes ? 300 + n : 300,
          // A committed checkpoint requires a new, authoritative snapshot.
          'committed_event_offset': scene.mode == 'snapshot' ? 300 + n : 298,
          'content_blocks': [],
        }),
    ];
  }

  @override
  Future<Json> get(String path, {String? workspace}) async {
    final url = Uri.parse(path).path;
    if (url == '/api/host/workspaces')
      return {
        'data': {
          'workspaces': [
            {'workspace_id': 'ws', 'label': 'Sim'},
          ],
        },
      };
    if (url == '/api/chat/settings')
      return {
        'data': {
          'settings': {'chat_default_model': 'm'},
        },
      };
    if (url == '/api/chat/conversations' ||
        url == '/api/conversation-tabs/activity')
      return {'data': []};
    if (url == '/api/v1/models')
      return {
        'items': [
          {'model_key': 'm', 'name': 'Sim'},
        ],
      };
    if (url == '/api/workspace-view')
      return {
        'data': {
          'workspace': {'workspace_id': 'ws'},
        },
      };
    if (url == '/api/conversations')
      return {
        'data': {'conversations': []},
      };
    if (url == '/api/personalization') return {'data': {}};
    final opened = url.endsWith('/bootstrap');
    if (!opened && !url.startsWith('/api/tasks/'))
      throw StateError('Unexpected $url');
    final owner = id;
    final encoded = opened ? _views[snapshots++] : _deltas[polls++];
    await Future<void>.delayed(const Duration(milliseconds: 30));
    final response = await _decode(encoded);
    if (owner == id) {
      responseTime = now;
      received += encoded.length;
    }
    return response;
  }

  @override
  Future<Json> post(String path, Json data, {String? workspace}) async {
    if (path == '/api/new-conversation/settings')
      return {
        'data': {
          'settings': {'model_key': 'm'},
        },
      };
    throw StateError('Unexpected $path');
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
