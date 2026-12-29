import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/thread_store.dart';
import 'package:astrion_mobile/data/wire.dart' as wire;
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/summary_motion.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;

typedef Json = wire.Row;
const tick = Duration(milliseconds: 180);

Json poll(
  int from, [
  List<Json> events = const [],
  List<Json> blocks = const [],
]) => {
  'data': {
    'workspace_id': 'one',
    'conversation_id': 'conv_a',
    'task_id': 'run-1',
    'status': 'running',
    'next_offset': from + events.length,
    'window_start': 0,
    'committed_event_offset': 34,
    'events': [
      for (final (i, e) in events.indexed) {'idx': from + i, ...e},
    ],
    'content_blocks': blocks,
  },
};

Json toolEvent(String type, [String intent = 'Read']) => {
  'type': type,
  'data': {
    'name': 'read_file',
    'id': 'call',
    'response_message_id': 'r',
    'block_order': 1,
    'intent': intent,
    'intent_complete': true,
    'arguments': {'intent': intent, 'path': 'a'},
  },
};

Json activeView({int cursor = 37, bool delta = false, String label = 'First'}) {
  final response = fixture.agent(running: true, cursor: cursor);
  final body = response['data'] as Json;
  final count = (body['messages'] as List).length;
  body['mobile_history'] = {
    'version': 'a' * 43,
    'count': count,
    'hashes': delta ? [] : List.filled(count, 'b' * 43),
    if (delta) ...{
      'base': 'a' * 43,
      'runs': [
        [0, count],
      ],
    },
  };
  if (delta) body['messages'] = [];
  body['display']['messages'] = [
    {
      'id': 'live',
      'actions': [
        {
          'id': 'action',
          'type': 'tool',
          'start_idx': 36,
          'blockOrder': 1,
          'responseMessageId': 'r',
          'tool': {
            'preparingId': 'call',
            'id': 'call',
            'name': 'read_file',
            'intent_complete': true,
            'intent_full': label,
            'intent_rendered': label,
            'status': 'preparing',
            'arguments': {},
          },
        },
      ],
    },
  ];
  return response;
}

class PhoneHost extends fixture.Host {
  PhoneHost(super.scope);
  @override
  String get deviceId => 'test';
  @override
  String get deviceName => 'Simulator';
  @override
  String get origin => 'https://example.invalid';
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets(
    'unchanged polls stay silent, tool and text deltas rebuild only affected lines',
    (tester) async {
      final host = PhoneHost('ui-live');
      final c = Conversations(host);
      final prefs = Appearance();
      final offsets = <int>[];
      host.snapshot = () => activeView();
      var action = '';
      var text = '';
      host.poll = (path) async {
        final from = int.parse(Uri.parse(path).queryParameters['from']!);
        offsets.add(from);
        return poll(
          from,
          [
            if (action != '') toolEvent('tool_intent', action),
            if (text != '')
              {
                'type': 'text_chunk',
                'data': {'content': text},
              },
          ],
          [
            if (text != '')
              {
                'type': 'text',
                'response_message_id': 'r',
                'block_id': 'tail',
                'block_order': 2,
                'content': text,
                'streaming': true,
              },
          ],
        );
      };
      final previous = debugOnRebuildDirtyWidget;
      const paths = MethodChannel('plugins.flutter.io/path_provider');
      final platform =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      // Keep this widget test on the fake clock. The file-backed case below
      // exercises the real filesystem and isolate queue with a wall clock.
      platform.setMockMethodCallHandler(
        paths,
        (call) async => throw MissingPluginException(),
      );
      try {
        await tester.pumpWidget(
          MaterialApp(
            theme: phoneTheme(Brightness.light),
            home: PhoneHome(
              remote: host,
              conversations: c,
              preferences: prefs,
              disconnect: () {},
            ),
          ),
        );
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 5));
        unawaited(c.open(fixture.first));
        await tester.pump();
        await tester.pump();
        expect(c.running, isTrue, reason: '${c.error} ${host.reads}');
        expect(find.byType(Composer), findsOneWidget);
        expect(find.byType(SummaryMotion), findsOneWidget);
        expect(find.text('host answer'), findsOneWidget);
        final original = c.messages.first;
        var notifications = 0,
            shell = 0,
            transcript = 0,
            history = 0,
            summaries = 0;
        c.addListener(() => notifications++);
        debugOnRebuildDirtyWidget = (element, old) {
          final w = element.widget;
          if (w is Composer || w is PhoneHome) shell++;
          if (w is Transcript) transcript++;
          if (w is RichReply && w.text == 'host answer') history++;
          if (w is SummaryMotion) summaries++;
        };
        for (var i = 0; i < 3; i++) {
          await tester.pump(tick);
        }
        expect(offsets, [37, 37, 37]);
        expect(notifications, 0);
        action = 'Updated';
        await tester.pump(tick);
        await tester.pump();
        expect(c.messages.last.label, 'Updated');
        expect(c.messages.first, same(original));
        expect(notifications, 1);
        expect(summaries, 1);
        expect([shell, transcript, history], [0, 0, 0]);
        await tester.pump(tick);
        expect(
          notifications,
          1,
          reason: 'same tool input at a new event offset',
        );
        action = '';
        text = 'New';
        await tester.pump(tick);
        await tester.pump();
        expect(c.messages.last.text, 'New');
        expect(shell, 0);
        transcript = history = summaries = 0;
        text = 'New text';
        await tester.pump(tick);
        await tester.pump();
        expect(c.messages.last.text, 'New text');
        expect(find.text('New text', findRichText: true), findsWidgets);
        expect([shell, transcript, history, summaries], [0, 0, 0, 0]);
        expect(offsets, [37, 37, 37, 37, 38, 39, 40]);
        expect(host.reads.where((p) => p.contains('/bootstrap')), hasLength(1));
      } finally {
        debugOnRebuildDirtyWidget = previous;
        platform.setMockMethodCallHandler(paths, null);
        await tester.pumpWidget(const SizedBox.shrink());
        c.dispose();
        prefs.dispose();
      }
    },
  );

  test(
    'checkpoints, approval and gaps still request authoritative v2 snapshots',
    () async {
      final host = fixture.Host('rebase');
      final c = fixture.controller(host, active: true);
      var count = 0;
      final starts = <int>[];
      host.bootstrap = (path, ws) async {
        count++;
        if (count == 1) return activeView();
        final response = activeView(
          cursor: count * 40,
          delta: true,
          label: 'snap$count',
        );
        if (count == 4)
          response['data']['display']['state'] = fixture.pending();
        return response;
      };
      host.poll = (path) async {
        final from = int.parse(Uri.parse(path).queryParameters['from']!);
        starts.add(from);
        final response = poll(from, [
          toolEvent('tool_intent', 'must not leak'),
        ]);
        if (starts.length == 1)
          response['data']['committed_event_offset'] = from + 1;
        if (starts.length == 2) response['data']['events'][0]['idx'] = from + 2;
        if (starts.length == 3)
          response['data']['events'][0]['type'] = 'tool_approval_required';
        return response;
      };
      await c.start();
      await c.open(fixture.first);
      final first = c.messages.first;
      await fixture.waitUntil(() => c.pending.isNotEmpty);
      c.setActive(false);
      expect(c.error, isNull);
      expect(starts, [37, 80, 120]);
      expect(c.messages.first, same(first));
      expect(c.messages.last.label, 'snap4');
      expect(c.pending.single.id, 'approve');
      expect(
        host.reads.where((p) => p.contains('mobile_sync=v2.${'a' * 43}.3')),
        hasLength(3),
      );
    },
  );

  test(
    'unchanged old Host snapshots do not rewrite history or live tail, final flush retains changes',
    () async {
      final tmp = await Directory.systemTemp.createTemp('astrion-live-cache-');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      const paths = MethodChannel('plugins.flutter.io/path_provider');
      const cipher = MethodChannel('com.cyjai.astrion.mobile/history');
      final writes = <String>[];
      var rejectNextLive = false;
      messenger.setMockMethodCallHandler(paths, (call) async => tmp.path);
      // Synthetic test records only. Observe calls to the platform codec.
      messenger.setMockMethodCallHandler(cipher, (call) async {
        final args = call.arguments as Map;
        if (call.method == 'seal') {
          final name = (args['scope'] as String).split('.').last;
          writes.add(name);
          if (rejectNextLive && name == 'live') {
            rejectNextLive = false;
            throw PlatformException(code: 'temporarily-locked');
          }
        }
        return args['data'];
      });
      final host = fixture.Host('cache-poll');
      final c = Conversations(host);
      final reader = ThreadStore(host.scope);
      const scope = 'agent:one:conv_a';
      Future<Json?> saved() => reader.read(scope, DateTime.now());
      var count = 0;
      var intent = 'First';
      host.snapshot = () {
        count++;
        final view = activeView(cursor: 37 + count, label: intent);
        view['data'].remove('mobile_history');
        return jsonDecode(jsonEncode(view)) as Json;
      };
      host.poll = (path) async => poll(37 + count, [
        {'type': 'update_action'},
      ]);
      try {
        await c.start();
        await c.open(fixture.first);
        final first = c.messages.first;
        expect((await saved())?['messages'], hasLength(3));
        expect(writes, ['history', 'live']);
        await fixture.waitUntil(() => count >= 8);
        expect(c.messages.first, same(first));
        await saved();
        expect(writes, ['history', 'live']);
        rejectNextLive = true;
        intent = 'Changed';
        await fixture.waitUntil(() => c.messages.last.label == 'Changed');
        final prior = await saved();
        expect(rejectNextLive, isFalse);
        expect(
          prior?['live']['display']['messages'][0]['actions'][0]['tool']['intent_full'],
          'First',
        );
        c.setActive(false);
        final latest = await saved();
        expect(
          latest?['live']['display']['messages'][0]['actions'][0]['tool']['intent_full'],
          'Changed',
        );
        expect(writes, ['history', 'live', 'live', 'live']);
      } finally {
        c.dispose();
        await reader.clear();
        messenger.setMockMethodCallHandler(cipher, null);
        messenger.setMockMethodCallHandler(paths, null);
        await tmp.delete(recursive: true);
      }
    },
  );
}
