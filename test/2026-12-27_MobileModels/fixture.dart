import 'dart:async';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

const oauth = 'account-1/atlas';
const simple = 'local/breeze';
const other = 'local/atlas';
const catalog = [
  {
    'model_key': oauth,
    'name': 'Atlas Pro',
    'provider_id': 'account-1',
    'provider_name': 'OpenAI',
    'supports_thinking': true,
    'thinking_only': true,
    'supports_reasoning_effort': true,
    'supported_reasoning_levels': [
      {'effort': 'max'},
      {'effort': 'low'},
      {'effort': 'xhigh'},
      {'effort': 'high'},
      {'effort': 'medium'},
      {'effort': 'minimal'},
    ],
    'is_chatgpt_model': true,
    'supports_chatgpt_fast_mode': true,
  },
  {
    'model_key': 'account-1/atlas-lite',
    'name': 'Atlas Mini',
    'provider_id': 'account-1',
    'provider_name': 'OpenAI',
    'supports_thinking': true,
    'thinking_only': true,
    'supports_reasoning_effort': true,
    'supported_reasoning_levels': [
      {'effort': 'low'},
      {'effort': 'high'},
    ],
    'is_chatgpt_model': true,
    'supports_chatgpt_fast_mode': false,
  },
  {
    'model_key': other,
    'name': 'Summit R1',
    'provider_id': 'local',
    'provider_name': 'Ollama',
    'supports_thinking': true,
    'supported_reasoning_levels': ['xhigh', 'low', 'high', 'low'],
  },
  {
    'model_key': simple,
    'name': 'Breeze',
    'provider_id': 'local',
    'provider_name': 'Ollama',
    'supports_thinking': true,
    'supports_reasoning_effort': false,
  },
  {
    'model_key': 'local/lite',
    'name': 'Breeze Mini',
    'provider_id': 'local',
    'provider_name': 'Ollama',
    'fast_only': true,
  },
  {'model_key': 'custom', 'name': 'Local Vision'},
  {'model_key': 'private', 'name': 'Unavailable', 'visible': false},
];

typedef Write = ({String method, String path, String? workspace, Row data});

class ModelHost implements Remote {
  static int _serial = 0;
  @override
  final String scope = 'model-fixture-${++_serial}';
  bool running = false, failNext = false;
  String defaultModel = oauth;
  String? defaultEffort;
  final meta = <String, dynamic>{
    'model_key': oauth,
    'run_mode': 'thinking',
    'thinking_mode': true,
    'chatgpt_fast_mode': false,
    'ultra_selected': false,
    'reasoning_effort': 'high',
  };
  final hidden = <String>[];
  final writes = <Write>[];
  final reads = <String>[];
  Completer<void>? delay;
  String astaModel = simple;
  String? astaId = 'conv_asta';

  Row get _display => {
    'next_event_idx': 0,
    'task': {'task_id': 'run-1', 'status': running ? 'running' : 'completed'},
    'state': <String, dynamic>{},
  };
  Row get _prefs => {
    'hidden_models': hidden,
    'compact_message_display': 'hide_all',
  };

  @override
  Future<Row> get(String path, {String? workspace}) async {
    reads.add(path);
    if (path == '/api/v1/models') return {'success': true, 'items': catalog};
    if (path == '/api/personalization') return {'data': _prefs};
    if (path == '/api/chat/settings')
      return {
        'data': {
          'personalization': _prefs,
          'settings': {
            'chat_default_model': defaultModel,
            'chat_default_thinking_mode': true,
            'chat_default_reasoning_effort': defaultEffort,
          },
          'models': [
            for (final m in catalog)
              if (m['visible'] != false && !hidden.contains(m['model_key']))
                {'key': m['model_key'], 'name': m['name']},
          ],
        },
      };
    if (path == '/api/host/workspaces')
      return {
        'data': {
          'workspaces': [
            {'workspace_id': 'one'},
            {'workspace_id': 'two'},
          ],
        },
      };
    if (path.startsWith('/api/workspace-view'))
      return {
        'data': {
          'workspace': {'workspace_id': workspace ?? 'one'},
        },
      };
    if (path == '/api/asta')
      return {
        'conversation_id': astaId,
        'settings': {'model': astaModel, 'enabled': true},
      };
    if (path.startsWith('/api/asta/messages')) return {'messages': []};
    if (path.startsWith('/api/conversations?'))
      return {
        'data': {'conversations': []},
      };
    if (path == '/api/chat/conversations' ||
        path == '/api/conversation-tabs/activity')
      return {'data': []};
    final route = Uri.parse(path).path;
    if (route.endsWith('/bootstrap'))
      return {
        'data': {
          'conversation_id': 'conv_a',
          'workspace_id': workspace,
          'meta': {...meta},
          'messages': [],
          'display': _display,
        },
      };
    if (route == '/api/chat/conversations/conv_a')
      return {
        'data': {
          'document': {
            'id': 'conv_a',
            'metadata': {...meta},
            'messages': [],
          },
          'display': _display,
        },
      };
    throw StateError('Unexpected GET $path');
  }

  @override
  Future<Row> post(String path, Row data, {String? workspace}) =>
      request('POST', path, data: data, workspace: workspace);

  @override
  Future<Row> request(
    String method,
    String path, {
    Row? data,
    String? workspace,
  }) async {
    final body = data ?? const <String, dynamic>{};
    writes.add((method: method, path: path, data: body, workspace: workspace));
    if (path == '/api/new-conversation/settings')
      return {
        'data': {
          'settings': {
            'model_key': defaultModel,
            'reasoning_effort': defaultEffort,
            'run_mode': 'thinking',
            'thinking_mode': true,
            'work_mode': 'execute',
            'chatgpt_fast_mode':
                body['previous_conversation_id'] == 'conv_a' &&
                meta['chatgpt_fast_mode'] == true,
          },
        },
      };
    await delay?.future;
    if (failNext) {
      failNext = false;
      return {'success': false, 'error': 'model update rejected'};
    }
    switch (path) {
      case '/api/asta':
        astaModel = body['model'] as String;
      case '/api/chat/conversations/conv_a/settings':
        meta.addAll(body);
      case '/api/model':
        meta['model_key'] = body['model_key'];
      case '/api/thinking-mode':
        meta['thinking_mode'] = body['thinking_mode'];
        meta['run_mode'] = body['thinking_mode'] == true ? 'thinking' : 'fast';
      case '/api/reasoning-effort':
        meta['reasoning_effort'] = body['effort'];
      case '/api/chatgpt-fast-mode':
        meta['chatgpt_fast_mode'] = body['enabled'];
      case '/api/conversations/conv_a/ultra':
        meta['ultra_selected'] = body['ultra_selected'];
      case '/api/tasks/run-1/runtime_guidance':
        return {'success': true};
      case '/api/tasks':
      case '/api/chat/tasks':
        // Stop at the serialized request. No task, workspace or real profile is used.
        throw const RemoteError(0, 'request captured');
      default:
        throw StateError('Unexpected $method $path');
    }
    return {'success': true};
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<Conversations> controller(
  ModelHost host,
  Lane lane, {
  bool existing = false,
}) async {
  FlutterSecureStorage.setMockInitialValues({});
  final result = Conversations(host)..setActive(false);
  addTearDown(result.dispose);
  await result.start();
  if (existing) {
    await result.open(
      ThreadInfo(
        id: 'conv_a',
        title: 'Example',
        lane: lane,
        workspaceId: lane == Lane.agent ? 'one' : null,
      ),
    );
  } else {
    await result.switchLane(lane);
  }
  expect(result.lane, lane);
  expect(result.error, isNull);
  return result;
}
