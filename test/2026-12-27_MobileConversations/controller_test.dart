import 'dart:async';
import 'dart:io' show Directory;
import 'dart:typed_data';

import 'package:flutter/services.dart' show MethodChannel;
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/data/session.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

const first = ThreadInfo(
  id: 'conv_a',
  title: 'A',
  lane: Lane.agent,
  workspaceId: 'one',
);
const second = ThreadInfo(
  id: 'conv_a',
  title: 'B',
  lane: Lane.agent,
  workspaceId: 'two',
);

Row agent({
  String workspace = 'one',
  String id = 'conv_a',
  String answer = 'host answer',
  int cursor = 37,
  bool running = false,
  Row state = const {},
}) => {
  'data': {
    'workspace_id': workspace,
    'conversation_id': id,
    'meta': {'title': 'Reply from $workspace', 'model_key': 'm'},
    'messages': [
      {
        'role': 'user',
        'message_id': 'ignored',
        'content': 'hidden',
        'metadata': {'message_source': 'initial_context'},
      },
      {'role': 'user', 'message_id': 'u', 'content': 'hello'},
      if (answer.isNotEmpty)
        {'role': 'assistant', 'message_id': 'a', 'content': answer},
    ],
    'display': {
      'task': {'task_id': 'run-1', 'status': running ? 'running' : 'completed'},
      'next_event_idx': cursor,
      'state': state,
    },
  },
};

Row pending({String proof = 'initial'}) => {
  'pending_tool_approvals': [
    {
      'task_id': 'run-1',
      'approval_id': 'approve',
      'workspace_id': 'one',
      'tool_name': 'test tool',
      'arguments': {'path': 'test1'},
      'evidence': proof,
      'human_approval_required': true,
      'status': 'pending',
    },
    {'task_id': 'foreign', 'approval_id': 'out-of-scope'},
    {
      'task_id': 'run-1',
      'workspace_id': 'two',
      'approval_id': 'other-workspace',
    },
  ],
};

class Host implements Remote {
  Host([this.scope = 'fixture']);
  @override
  final String scope;
  Future<void>? wait;
  bool offline = false;
  final reads = <String>[];
  final posts = <(String, Row)>[];
  int uploads = 0;
  Future<void>? uploadGate;
  Future<Row> Function(String path, String? ws)? bootstrap;
  Future<Row> Function(String path)? poll;
  Future<Row> Function(Row body)? submit;
  Row Function()? snapshot;
  List<Row> tasks = const [];

  @override
  Future<Row> get(String path, {String? workspace}) async {
    reads.add(path);
    if (wait != null) await wait;
    if (offline) throw RemoteError(0, 'disconnected');
    if (path == '/api/host/workspaces')
      return {
        'data': {
          'workspaces': [
            {'workspace_id': 'one', 'label': 'One'},
            {'workspace_id': 'two', 'label': 'Two'},
          ],
        },
      };
    if (path.startsWith('/api/workspace-view')) {
      return {
        'data': {
          'workspace': {'workspace_id': workspace ?? 'one'},
        },
      };
    }
    if (path == '/api/v1/models')
      return {
        'items': [
          {
            'model_key': 'm',
            'name': 'Phone',
            'supports_thinking': true,
            'supported_reasoning_levels': ['low', 'high'],
          },
        ],
      };
    if (path == '/api/chat/settings')
      return {
        'data': {
          'settings': {'chat_default_model': 'm'},
        },
      };
    if (path == '/api/chat/conversations') return {'data': []};
    if (path == '/api/conversation-tabs/activity') return {'data': tasks};
    if (path.startsWith('/api/conversations?'))
      return {
        'data': {
          'conversations': [
            {'id': 'conv_a', 'title': 'List $workspace'},
          ],
        },
      };
    if (Uri.parse(path).path.endsWith('/bootstrap')) {
      if (bootstrap != null) return bootstrap!(path, workspace);
      return snapshot?.call() ?? agent(workspace: workspace!);
    }
    if (path.startsWith('/api/tasks/')) {
      if (poll != null) return poll!(path);
      return {
        'data': {
          'workspace_id': workspace,
          'task_id': 'run-1',
          'conversation_id': 'conv_a',
          'events': [
            {
              'type': 'user_message',
              'data': {'is_task_input': true, 'message_id': 'u'},
            },
          ],
        },
      };
    }
    throw StateError('Unexpected GET $path');
  }

  @override
  Future<Row> post(String path, Row data, {String? workspace}) async {
    posts.add((path, data));
    if (path == '/api/new-conversation/settings')
      return {
        'data': {
          'settings': {'model_key': 'm'},
        },
      };
    if (path == '/api/tasks') {
      if (submit != null) return submit!(data);
      return {
        'data': {
          'workspace_id': workspace,
          'task_id': 'run-1',
          'conversation_id': 'conv_a',
        },
      };
    }
    if (path.endsWith('/decision') || path.endsWith('/runtime_guidance'))
      return {'success': true};
    throw StateError('Unexpected POST $path');
  }

  @override
  Future<Row> upload(
    String path,
    String name,
    Uint8List bytes,
    String mime, {
    String? workspace,
    String field = 'file',
    Map<String, String>? fields,
  }) async {
    uploads++;
    if (uploadGate != null) await uploadGate;
    return {'path': '.astrion/user_upload/$name'};
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Conversations controller(Host host, {bool active = false}) {
  final c = Conversations(host)..setActive(active);
  addTearDown(c.dispose);
  return c;
}

Future<void> waitUntil(bool Function() ready) async {
  for (var i = 0; i < 400; i++) {
    if (ready()) return;
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
  fail('Condition did not settle');
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'an early tab change coalesces workspace reads and keeps the selected model',
    () async {
      final gate = Completer<void>();
      final host = Host()..wait = gate.future;
      final c = controller(host);
      final started = c.start();
      await waitUntil(() => host.reads.contains('/api/host/workspaces'));
      final changed = c.switchLane(Lane.agent);
      gate.complete();
      await Future.wait([started, changed]);
      expect(
        host.reads.where((path) => path == '/api/host/workspaces'),
        hasLength(1),
      );
      expect(c.lane, Lane.agent);
      expect(c.workspaceId, 'one');
      expect(c.error, isNull);
      expect(c.canSend, isTrue);
      await c.setModel('m', effort: 'high');
      c.setActive(true);
      await waitUntil(() => !c.refreshing);
      expect(c.effort, 'high');
    },
  );

  test('logout invalidates pending cache and delayed journal writes', () async {
    final c = controller(Host());
    await c.start();
    await c.open(first);
    c.setDraft('before logout');
    await stopLocalWrites();
    await deviceStorage.deleteAll();
    c.setDraft('after logout');
    await c.refreshHistory();
    c.setActive(true);
    c.setActive(false);
    await Future<void>.delayed(const Duration(milliseconds: 420));
    expect(await deviceStorage.readAll(), isEmpty);
    final newSession = controller(Host());
    await newSession.start();
    expect(newSession.messages, isEmpty);
    expect(newSession.draft, isEmpty);
    await Future<void>.delayed(const Duration(milliseconds: 15));
    expect(await deviceStorage.readAll(), isNotEmpty);
  });

  test(
    'late A → B → A bootstrap never claims a reopened conversation',
    () async {
      final host = Host();
      final c = controller(host);
      await c.start();
      final old = Completer<Row>();
      var count = 0;
      host.bootstrap = (path, ws) async {
        count++;
        if (count == 1) return old.future;
        return agent(workspace: ws!, answer: 'revision $count');
      };
      final loading = c.open(first);
      await waitUntil(() => count == 1);
      await c.open(second);
      expect(c.title, 'Reply from two');
      await c.open(first);
      expect(c.messages.last.text, 'revision 3');
      old.complete(agent(answer: 'stale', running: true, state: pending()));
      await loading;
      expect(c.messages.last.text, 'revision 3');
      expect(c.messages.first.text, 'hello');
      expect(c.workspaceId, 'one');
      expect(c.running, isFalse);
      expect(c.pending, isEmpty);
    },
  );

  test(
    'approvals survive equivalent refresh but reject changed evidence or owner',
    () async {
      final host = Host();
      final c = controller(host);
      await c.start();
      var proof = 'initial';
      host.snapshot = () => agent(running: true, state: pending(proof: proof));
      await c.open(first);
      final firstAction = c.pending.single;
      await c.refresh();
      expect(identical(c.pending.single, firstAction), isFalse);
      await c.respond(firstAction, allow: true);
      expect(host.posts.single.$1, '/api/tool-approvals/approve/decision');
      expect(host.posts.single.$2, {'decision': 'approved'});
      final earlier = c.pending.single;
      proof = 'different';
      await c.refresh();
      expect(c.pending.single.detail, earlier.detail);
      await c.respond(earlier, allow: true);
      expect(c.error, isNotNull);
      expect(host.posts, hasLength(1));
      final old = c.pending.single;
      await c.open(first);
      await c.respond(old, allow: true);
      expect(host.posts, hasLength(1));
    },
  );

  test('first Agent retries keep one identity and one upload', () async {
    final host = Host();
    final c = controller(host);
    await c.start();
    await c.switchLane(Lane.agent);
    await c.setModel('m', thinking: true, effort: 'high');
    var attempts = 0;
    host.submit = (data) async {
      if (++attempts == 1) throw RemoteError(0, 'lost receipt');
      return {
        'data': {
          'workspace_id': 'one',
          'task_id': 'run-1',
          'conversation_id': 'conv_a',
        },
      };
    };
    final bytes = Uint8List.fromList([1, 2, 3]);
    final send = c.send(
      'hello',
      files: [PickedFile(name: 'a.png', mime: 'image/png', bytes: bytes)],
    );
    final key = c.messages.single.id;
    expect(c.messages.single.optimistic, isTrue);
    await send;
    expect(c.canRetry, isTrue);
    expect(c.messages.single.failed, isTrue);
    expect(c.messages.single.files.single.bytes, bytes);
    await c.retry();
    final attemptsSent = host.posts.where((p) => p.$1 == '/api/tasks').toList();
    expect(attemptsSent, hasLength(2));
    final body = attemptsSent.first.$2;
    expect(body['first_submission_id'], isNotEmpty);
    expect(body['images'], ['.astrion/user_upload/a.png']);
    expect(row(body['conversation_settings'])['reasoning_effort'], 'high');
    expect(body, attemptsSent.last.$2);
    expect(host.uploads, 1);
    expect(c.conversationId, 'conv_a');
    expect(c.messages.first.id, key);
    expect(c.messages.first.optimistic, isFalse);
    expect(c.messages.where((m) => m.role == 'user'), hasLength(1));
  });

  test('lost non-idempotent continuation never posts again on retry', () async {
    final host = Host()
      ..submit = (data) async => throw RemoteError(0, 'lost receipt');
    final c = controller(host);
    await c.start();
    await c.open(first);
    await c.send('follow-up');
    expect(c.failedSubmission, isTrue);
    expect(c.canRetry, isFalse);
    await c.retry();
    expect(host.posts.where((p) => p.$1 == '/api/tasks'), hasLength(1));
    c.discardFailed();
    expect(c.draft, 'follow-up');
  });

  test('leaving during upload cannot redirect or cancel the send', () async {
    final gate = Completer<void>();
    final host = Host()..uploadGate = gate.future;
    final c = controller(host);
    await c.start();
    await c.switchLane(Lane.agent);
    final sending = c.send(
      'hello',
      files: [
        PickedFile(name: 'a.png', mime: 'image/png', bytes: Uint8List(4)),
      ],
    );
    await waitUntil(() => host.uploads == 1);
    await c.open(second);
    expect(c.workspaceId, 'two');
    gate.complete();
    await sending;
    expect(c.workspaceId, 'two');
    expect(c.title, 'Reply from two');
    expect(c.sending, isFalse);
    expect(c.messages.last.text, 'host answer');
    final request = host.posts.singleWhere((p) => p.$1 == '/api/tasks');
    expect(request.$2['workspace_id'], 'one');
    expect(request.$2['images'], ['.astrion/user_upload/a.png']);
    await c.switchWorkspace('one');
    expect(c.failedSubmission, isFalse);
    expect(c.messages, isEmpty);
  });

  test('a reopened scope shares its one in-flight delivery', () async {
    final gate = Completer<Row>();
    final host = Host()..submit = (body) => gate.future;
    final c = controller(host);
    await c.start();
    await c.open(first);
    final sending = c.send('follow-up');
    await waitUntil(() => host.posts.isNotEmpty);
    await c.open(second);
    await c.open(first);
    expect(c.sending, isTrue);
    expect(c.canRetry, isFalse);
    await c.retry();
    await c.send('duplicate');
    gate.complete({
      'data': {
        'workspace_id': 'one',
        'task_id': 'run-1',
        'conversation_id': 'conv_a',
      },
    });
    await sending;
    await waitUntil(() => !c.refreshing);
    expect(c.failedSubmission, isFalse);
    expect(c.sending, isFalse);
    expect(host.posts.where((p) => p.$1 == '/api/tasks'), hasLength(1));
  });

  test(
    'accepted receipt followed by disconnected bootstrap only reattaches',
    () async {
      final host = Host();
      final c = controller(host);
      await c.start();
      await c.switchLane(Lane.agent);
      host.bootstrap = (path, ws) async => throw RemoteError(0, 'disconnected');
      await c.send('hello');
      expect(c.recovering, isTrue);
      host.bootstrap = null;
      await c.refresh();
      expect(c.recovering, isFalse);
      expect(c.failedSubmission, isFalse);
      expect(c.messages.where((m) => m.role == 'user'), hasLength(1));
      expect(host.posts.where((p) => p.$1 == '/api/tasks'), hasLength(1));
    },
  );

  test(
    'local preview is immediate and inert, isolated by Host and workspace',
    () async {
      final host = Host()
        ..snapshot = () =>
            agent(answer: 'local', running: true, state: pending());
      final c = controller(host);
      await c.start();
      await c.open(first);
      await c.refreshHistory();
      c.setDraft('private text');
      c.setActive(true);
      c.setActive(false);
      await Future<void>.delayed(const Duration(milliseconds: 50));
      final values = await deviceStorage.readAll();
      expect(values, isNotEmpty);
      expect(values.values.join(), isNot(contains('run-1')));
      expect(values.values.join(), isNot(contains('approve')));
      expect(values.values.join(), isNot(contains('test1')));
      final gate = Completer<void>();
      final remote = Host()..wait = gate.future;
      final resume = controller(remote);
      final starting = resume.start();
      await waitUntil(() => resume.cached && resume.historyCached);
      expect(resume.messages.last.text, 'local');
      expect(resume.messages.first.messageId, isNull);
      expect(resume.draft, 'private text');
      expect(resume.pending, isEmpty);
      expect(resume.running, isFalse);
      expect(resume.history.single.running, isFalse);
      expect(resume.canSend, isFalse);
      expect(resume.loading, isFalse);
      expect(resume.refreshing, isTrue);
      expect(resume.offline, isFalse);
      await resume.send('blocked');
      expect(remote.posts, isEmpty);
      final other = controller(Host('different'));
      await other.start();
      expect(other.messages, isEmpty);
      expect(other.history, isEmpty);
      expect(other.draft, isEmpty);
      gate.complete();
      await starting;
      expect(resume.messages.last.text, 'host answer');
      expect(resume.cached, isFalse);
      expect(resume.historyCached, isFalse);
      expect(resume.canSend, isTrue);
      final secondGate = Completer<void>();
      remote.wait = secondGate.future;
      final opening = resume.open(second);
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(resume.messages, isEmpty);
      expect(resume.history, isEmpty);
      expect(resume.draft, isEmpty);
      secondGate.complete();
      await opening;
      expect(resume.title, 'Reply from two');
      // File-backed logout needs a real, isolated cache root on the test host.
      final tmp = await Directory.systemTemp.createTemp(
        'astrion-history-test-',
      );
      const channel = MethodChannel('plugins.flutter.io/path_provider');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'getApplicationCacheDirectory');
        return tmp.path;
      });
      try {
        await resume.clearLocalData();
      } finally {
        messenger.setMockMethodCallHandler(channel, null);
        await tmp.delete(recursive: true);
      }
      expect(
        (await deviceStorage.readAll()).keys.where(
          (k) => k.contains('fixture'),
        ),
        isEmpty,
      );
    },
  );

  test(
    'cold offline Host leaves local messages until retry replaces them',
    () async {
      final host = Host()..snapshot = () => agent(answer: 'saved');
      final source = controller(host);
      await source.start();
      await source.open(first);
      await Future<void>.delayed(const Duration(milliseconds: 30));
      final target = Host()..offline = true;
      final c = controller(target);
      await c.start();
      await waitUntil(() => c.cached && c.historyCached);
      expect(c.offline, isTrue);
      expect(c.messages.last.text, 'saved');
      expect((await c.search('List')).single.title, 'List one');
      expect(c.refreshing, isFalse);
      expect(c.canSend, isFalse);
      target.offline = false;
      await c.refresh();
      expect(c.cached, isFalse);
      expect(c.historyCached, isFalse);
      expect(c.offline, isFalse);
      expect(c.messages.last.text, 'host answer');
    },
  );

  test(
    'running Agent sends guidance to its exact task instead of creating a run',
    () async {
      final host = Host()..snapshot = () => agent(running: true);
      final c = controller(host);
      await c.start();
      await c.open(first);
      expect(c.running, isTrue);
      await c.send('hello again');
      expect(host.posts.single.$1, '/api/tasks/run-1/runtime_guidance');
      expect(host.posts.single.$2['conversation_id'], 'conv_a');
      expect(host.posts.single.$2['message'], 'hello again');
      expect(c.failedSubmission, isFalse);
      final bubble = c.messages.last;
      expect(bubble.source, 'guidance');
      expect(bubble.optimistic, isFalse);
      expect(bubble.text, 'hello again');
      await c.refresh();
      expect(c.messages.last.id, bubble.id);
      await c.send('hello again');
      final secondId = c.messages.last.id;
      expect(secondId, isNot(bubble.id));
      Row snapshot(int count) {
        final snapshot = agent(running: true);
        final history = snapshot['data']['messages'] as List;
        for (int i = 0; i < count; i++) {
          history.add({
            'role': 'user',
            'message_id': 'g$i',
            'content': 'hello again',
            'metadata': {'message_source': 'guidance', 'starts_work': false},
          });
        }
        if (count == 2)
          history.add({
            'role': 'assistant',
            'message_id': 'next',
            'content': 'next step',
          });
        return snapshot;
      }

      for (final count in [1, 1, 2, 2]) {
        host.snapshot = () => snapshot(count);
        await c.refresh();
        final followUps = c.messages.where((m) => m.source == 'guidance');
        expect(followUps.map((m) => m.id), [bubble.id, secondId]);
        expect(followUps.first.messageId, 'g0');
      }
      expect(c.messages.last.text, 'next step');
      expect(host.posts, hasLength(2));
    },
  );

  test(
    'unconsumed guidance belongs to its own workspace and task only',
    () async {
      final host = Host()..snapshot = () => agent(running: true);
      final c = controller(host);
      await c.start();
      await c.open(first);
      await c.send('for workspace one');
      final id = c.messages.last.id;
      host.snapshot = () => agent(workspace: 'two', running: true);
      await c.open(second);
      expect(c.messages.any((m) => m.id == id), isFalse);
      host.snapshot = () => agent(running: true);
      await c.open(first);
      expect(c.messages.last.id, id);
      host.snapshot = () => agent();
      await c.refresh();
      expect(c.messages.any((m) => m.id == id), isFalse);
    },
  );

  test('provider block order is preserved around live tool actions', () {
    final tools = <Row>[
      {
        'type': 'tool',
        'start_idx': 50,
        'blockOrder': 1,
        'responseMessageId': 'r',
        'tool': {
          'id': 'call',
          'name': 'lookup',
          'status': 'running',
          'arguments': {'q': 'x'},
        },
      },
    ];
    final content = contentItems({
      'content_blocks': [
        {
          'block_id': 'a',
          'type': 'thinking',
          'block_order': 0,
          'start_idx': 20,
          'content': 'first',
        },
        {
          'block_id': 'b',
          'type': 'text',
          'block_order': 2,
          'start_idx': 30,
          'content': 'last',
        },
      ],
    }, tools: tools);
    expect(content.map((m) => m.role), ['thinking', 'tool', 'assistant']);
    expect(content[1].tool?.name, 'lookup');
    expect(content[1].label, local('正在执行工具', 'Running tool...'));
    expect(content[1].streaming, isTrue);
    expect(content[1].id, 'tool:call');
  });

  test(
    'pending actions reject stale conversation, task or non-actionable status',
    () {
      final state = <String, dynamic>{
        'pending_tool_approvals': [
          {
            'approval_id': 'a',
            'task_id': 't',
            'conversation_id': 'conv_a',
            'status': 'pending',
          },
          {
            'approval_id': 'b',
            'task_id': 't',
            'conversation_id': 'conv_b',
            'status': 'pending',
          },
          {
            'approval_id': 'c',
            'task_id': 't',
            'conversation_id': 'conv_a',
            'human_approval_required': false,
          },
          {
            'approval_id': 'd',
            'task_id': 't',
            'conversation_id': 'conv_a',
            'status': 'approved',
          },
        ],
      };
      expect(
        parseActions(state, 'one', 't', conversation: 'conv_a').single.id,
        'a',
      );
      expect(parseActions(state, 'one', null, conversation: 'conv_a'), isEmpty);
      expect(parseActions(state, 'one', 't2', conversation: 'conv_a'), isEmpty);
      final actions = <PendingAction>[];
      final card = {
        'type': 'ask_user',
        'question': 'Choice?',
        'options': ['A', 'B'],
      };
      astaItems(
        [
          {
            'id': 'question',
            'role': 'assistant',
            'status': 'sent',
            'task_id': 'own',
            'card': card,
          },
          {
            'id': 'answered',
            'role': 'assistant',
            'status': 'sent',
            'answer': 1,
            'card': card,
          },
          {
            'id': 'expired',
            'role': 'assistant',
            'status': 'sent',
            'expired': true,
            'card': card,
          },
          {
            'id': 'interrupted',
            'role': 'assistant',
            'status': 'interrupted',
            'card': card,
          },
        ],
        actions,
        'latest',
      );
      expect(actions.single.id, 'question');
      expect(actions.single.taskId, 'own');
    },
  );

  test(
    'cursor advances by absolute offsets, gap reloads snapshot, tasks remain live',
    () async {
      final host = Host();
      final c = controller(host, active: true);
      await c.start();
      int bootstraps = 0;
      host.snapshot = () => ++bootstraps == 1
          ? agent(answer: '', running: true)
          : agent(answer: 'rebased', cursor: 88);
      final calls = <String>[];
      host.poll = (path) async {
        calls.add(path);
        return {
          'data': {
            'conversation_id': 'conv_a',
            'workspace_id': 'one',
            'task_id': 'run-1',
            'status': 'running',
            'next_offset': calls.length == 1 ? 39 : 80,
            'window_start': calls.length == 1 ? 20 : 64,
            'events': [
              {'type': 'text_delta'},
            ],
            'content_blocks': [
              {'block_id': 't', 'type': 'thinking', 'content': 'plan'},
              {
                'block_id': 's',
                'type': 'text',
                'content': 'answer',
                'streaming': true,
              },
            ],
          },
        };
      };
      await c.open(first);
      await waitUntil(() => c.messages.length == 3);
      expect(c.messages.map((m) => m.role), ['user', 'thinking', 'assistant']);
      expect(c.messages.last.streaming, isTrue);
      await waitUntil(() => !c.running);
      expect(c.messages.last.text, 'rebased');
      expect(calls, ['/api/tasks/run-1?from=37', '/api/tasks/run-1?from=39']);
      expect(bootstraps, 2);
    },
  );

  test(
    'activity exposes exact pending ids and a continuing background run',
    () {
      final t = parseTask({
        'conversation_id': 'a',
        'workspace_id': 'one',
        'run_id': 'r',
        'run_status': 'completed',
        'running': true,
        'pending': {
          'approval': ['a1', 'a2'],
          'question': ['q1'],
        },
      });
      expect(t.running, isTrue);
      expect(t.waiting, isTrue);
      expect(t.approvals, ['a1', 'a2']);
      expect(t.questions, ['q1']);
    },
  );

  test(
    'duplicate live block ids collapse, hidden synthetic inputs never render',
    () {
      final past = historyItems(
        history: [
          {
            'role': 'user',
            'id': 'h',
            'content': 'hidden',
            'metadata': {'message_source': 'initial_context'},
          },
          {'role': 'user', 'id': 'm', 'content': 'visible'},
          {
            'role': 'assistant',
            'id': 'a',
            'display_blocks': [
              {'id': 'block01', 'type': 'text', 'content': 'finished'},
            ],
          },
        ],
        lane: Lane.agent,
        aliases: {},
      );
      final live = contentItems({
        'content_blocks': [
          {
            'block_id': 'block01',
            'type': 'text',
            'content': 'partial',
            'streaming': true,
          },
          {'block_id': 'block02', 'type': 'thinking', 'content': 'additional'},
        ],
      });
      expect(joinItems(past, live).map((m) => m.text), [
        'visible',
        'finished',
        'additional',
      ]);
    },
  );
}
