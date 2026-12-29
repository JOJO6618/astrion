import 'dart:async';
import 'package:astrion_mobile/alerts/activity.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/pending_activity.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;

class LocalHost extends fixture.Host {
  static const modes = {
    'work_mode': 'ask',
    'permission_mode': 'approval',
    'execution_mode': 'sandbox',
    'network_permission': 'restricted',
  };
  static const capabilities = {
    'execution_mode_enabled': true,
    'network_permission_enabled': true,
  };
  int lookups = 0;
  @override
  Future<Row> get(String path, {String? workspace}) async {
    if (path.endsWith('/pending')) {
      lookups++;
      final question = path.startsWith('/api/user-questions/');
      return {
        'success': true,
        'items': [
          for (final (task, id, ws) in [
            ('run-a', 'conv_a', workspace),
            ('alien', 'conv_a', workspace),
            ('run-a', 'conv_b', workspace),
            ('run-a', 'conv_a', 'wrong'),
          ])
            {
              'status': 'pending',
              'workspace_id': ws,
              'task_id': task,
              'conversation_id': id,
              if (question)
                'question_id': 'q$task$id$ws'
              else
                'approval_id': 'p$task$id$ws',
              'plan_content': 'private text',
            },
        ],
      };
    }
    final reply = await super.get(path, workspace: workspace);
    if (path == '/api/v1/models') {
      reply['items'][0]['context_window'] = 48000;
      reply['items'][0]['max_input_tokens'] = 24000;
    }
    return reply;
  }

  @override
  Future<Row> post(String path, Row data, {String? workspace}) async {
    if (path == '/api/new-conversation/settings')
      return {
        'data': {
          ...capabilities,
          'settings': {...modes, 'model_key': 'm', 'restore_modes': {}},
        },
      };
    if (path.endsWith('/answer') || path.endsWith('-mode')) {
      posts.add((path, data));
      return {'success': true, 'conversation_id': 'conv_a'};
    }
    return super.post(path, data, workspace: workspace);
  }
}

Row agent({bool running = false, Row state = const {}, Row meta = const {}}) {
  final base = row(fixture.agent(running: running, state: state)['data']);
  return {
    'data': <String, dynamic>{
      ...base,
      'meta': <String, dynamic>{
        ...row(base['meta']),
        ...LocalHost.modes,
        ...LocalHost.capabilities,
        ...meta,
      },
      'current_context_tokens': 6000,
      'context_baseline_tokens': 2000,
      'compress_limit_tokens': 10000,
    },
  };
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  test(
    'draft permissions survive refresh, plan and readonly restore their own environments',
    () async {
      final host = LocalHost();
      final c = fixture.controller(host);
      await c.start();
      await c.switchLane(Lane.agent);
      await c.setMode(ConversationMode.execution, 'direct');
      await c.setMode(ConversationMode.permission, 'readonly');
      expect(c.modeValue(ConversationMode.execution), 'sandbox');
      await c.setMode(ConversationMode.work, 'plan');
      await c.setMode(ConversationMode.execution, 'direct');
      await c.setMode(ConversationMode.permission, 'unrestricted');
      await c.setMode(ConversationMode.network, 'none');
      await c.refresh();
      expect(c.modeValue(ConversationMode.execution), 'sandbox');
      expect(c.modeValue(ConversationMode.permission), 'readonly');
      expect(c.modeValue(ConversationMode.network), 'none');
      await c.setMode(ConversationMode.work, 'execute');
      expect(c.modeValue(ConversationMode.execution), 'sandbox');
      await c.setMode(ConversationMode.permission, 'auto_approval');
      expect(c.modeValue(ConversationMode.execution), 'direct');
      expect(host.posts, isEmpty);
      await c.send('first');
      final body = host.posts.first.$2['conversation_settings'];
      expect(body['work_mode'], 'execute');
      expect(body['network_permission'], 'none');
      expect(body['permission_mode'], 'auto_approval');
      expect(body['execution_mode'], 'direct');
      expect(body.containsKey('execution_mode_enabled'), isFalse);
    },
  );
  test(
    'adaptive context uses per-conversation threshold and auto-off uses input capacity',
    () async {
      final host = LocalHost()..snapshot = () => agent();
      final c = fixture.controller(host);
      await c.start();
      await c.open(fixture.first);
      expect(c.contextRatio, .6);
      c.setDisplayPreferences({
        'adaptive_compress_enabled': true,
        'deep_compress_trigger_tokens': 23000,
      });
      expect(c.contextRatio, .5);
      c.setDisplayPreferences({'auto_deep_compress_enabled': false});
      expect(c.contextRatio, .25);
      await c.setContextThreshold(999);
      await c.setContextThreshold(2000001);
      expect(host.posts, isEmpty);
      await c.newThread();
      expect(c.contextUsed, isNull);
      expect(c.canCompress, isFalse);
    },
  );
  test(
    'running task locks work mode, preserves actual mode beside queued and blocks duplicate compression',
    () async {
      final host = LocalHost()
        ..snapshot = () => agent(
          running: true,
          state: {
            'compression': {'in_progress': true},
          },
          meta: {
            'pending_runtime_modes': {'permission_mode': 'readonly'},
          },
        );
      final c = fixture.controller(host);
      await c.start();
      await c.open(fixture.first);
      expect(c.modeValue(ConversationMode.permission), 'approval');
      expect(c.queuedMode(ConversationMode.permission), 'readonly');
      expect(c.sandboxLocked, isTrue);
      expect(c.canSetThreshold, isFalse);
      await c.setMode(ConversationMode.work, 'plan');
      await c.setMode(ConversationMode.execution, 'direct');
      await c.compressConversation();
      expect(host.posts, isEmpty);
    },
  );
  test(
    'active workspaces only, matching request ids, no content in alerts or duplicates',
    () async {
      final host = LocalHost();
      // The activity API returns the latest run per workspace / conversation.
      final source = [
        for (final task in ['run-a', 'run-b', 'idle'])
          {
            'run_id': task,
            'conversation_id': task == 'run-b' ? 'conv_b' : 'conv_a',
            'workspace_id': task == 'idle' ? 'two' : 'one',
            'run_status': task == 'idle' ? 'succeeded' : 'running',
          },
      ];
      final baseline = scanActivity('test', source.map(parseTask).toList());
      final tasks = await taskActivity(host, source);
      expect(host.lookups, 2);
      expect(tasks.first.questions, ['qrun-aconv_aone']);
      expect(tasks.first.plans, ['prun-aconv_aone']);
      expect(tasks.skip(1).every((t) => !t.waiting), isTrue);
      final scan = scanActivity('test', tasks, previous: baseline.checkpoint);
      expect(
        scan.notices.map((n) => n.kind),
        unorderedEquals(['question', 'plan']),
      );
      expect(scan.checkpoint, isNot(contains('private text')));
      expect(
        scanActivity('test', tasks, previous: scan.checkpoint).notices,
        isEmpty,
      );
      await taskActivity(host, [source.first], visibleTask: 'run-a');
      expect(host.lookups, 2);
    },
  );
  test(
    'only contiguous compression deltas skip the full history and retry rebases',
    () async {
      final host = LocalHost();
      var snapshots = 0;
      host.snapshot = () {
        snapshots++;
        return agent(
          running: true,
          state: {
            'compression': {
              'in_progress': true,
              'stream': {
                'summary_id': 's',
                'text': snapshots == 1 ? 'one' : 'rebased',
              },
            },
          },
        );
      };
      final wait = Completer<Row>();
      var polls = 0;
      host.poll = (path) async {
        polls++;
        if (polls > 1) return wait.future;
        return {
          'data': {
            'task_id': 'run-1',
            'conversation_id': 'conv_a',
            'workspace_id': 'one',
            'status': 'running',
            'next_offset': 38,
            'events': [
              {
                'idx': 37,
                'type': 'compression_delta',
                'data': {'summary_id': 's', 'text': ' two'},
              },
            ],
          },
        };
      };
      final c = fixture.controller(host, active: true);
      await c.start();
      await c.open(fixture.first);
      await fixture.waitUntil(() => c.messages.lastOrNull?.text == 'one two');
      expect(snapshots, 1);
      wait.complete({
        'data': {
          'task_id': 'run-1',
          'conversation_id': 'conv_a',
          'workspace_id': 'one',
          'status': 'running',
          'next_offset': 39,
          'events': [
            {
              'idx': 38,
              'type': 'compression_delta',
              'data': {'summary_id': 'different', 'text': 'stale'},
            },
          ],
        },
      });
      await fixture.waitUntil(() => c.messages.lastOrNull?.text == 'rebased');
      expect(snapshots, 2);
    },
  );
  test(
    'questions and plan submissions send the right scoped decision and note',
    () async {
      final host = LocalHost()
        ..snapshot = () => agent(
          running: true,
          state: {
            'pending_plan_approvals': [
              {
                'approval_id': 'p',
                'summary': 'Review',
                'plan_file': '.astrion/plan/p.md',
                'plan_content': 'test',
                'plan_content_truncated': true,
              },
            ],
            'pending_user_questions': [
              {
                'question_id': 'q',
                'question': 'Choose',
                'options': [
                  {'label': 'A', 'id': 'a'},
                ],
              },
            ],
          },
        );
      final c = fixture.controller(host);
      await c.start();
      await c.open(fixture.first);
      expect(c.pending.first.planPath, '.astrion/plan/p.md');
      await c.respond(c.pending.first, allow: false, answer: 'edit');
      await c.respond(c.pending.first, allow: true, answer: 'ok');
      await c.respond(c.pending.last, allow: true, answer: 'A');
      await c.respond(c.pending.last, allow: true, answer: 'B');
      await c.respond(c.pending.last, allow: false);
      expect(host.posts.map((p) => p.$2), [
        {'approved': false, 'comment': 'edit'},
        {'approved': true, 'comment': 'ok'},
        {'selected_option_id': 'a', 'text': '', 'dismissed': false},
        {'text': 'B', 'dismissed': false},
        {'text': '', 'dismissed': true},
      ]);
    },
  );
}
