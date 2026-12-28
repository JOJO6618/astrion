import 'dart:convert';
import 'dart:typed_data';

import 'package:astrion_mobile/alerts/activity.dart';
import 'package:astrion_mobile/alerts/alerts.dart';
import 'package:astrion_mobile/connect/session_store.dart';
import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/data/session.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

const channel = MethodChannel('com.cyjai.astrion.mobile/alerts');
final scope = '1' * 64;

class Device implements Remote {
  Device(this.scope);
  @override
  final String scope;
  @override
  dynamic noSuchMethod(Invocation i) =>
      throw StateError(i.memberName.toString());
}

TaskInfo activity(
  String state, {
  bool running = false,
  String workspace = 'ws-secret',
  String run = 'run-secret',
  List<String> approvals = const [],
  List<String> questions = const [],
}) => parseTask({
  'run_id': run,
  'run_status': state,
  'running': running,
  'conversation_id': 'chat-secret',
  'workspace_id': workspace,
  'conversation_kind': workspace.isEmpty ? 'chat' : 'agent',
  'title': 'private title',
  'pending': {'approval': approvals, 'question': questions},
});

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  test(
    'only a real conversation title can become the notification heading',
    () {
      for (final (raw, expected) in [
        ({'title': '  手机端\n动画优化  '}, '手机端 动画优化'),
        ({'conversation_title': 'Review v2'}, 'Review v2'),
        ({'title': '  ', 'conversation_title': '备用标题'}, '备用标题'),
        ({'title': ''}, 'Astrion Remote'),
        ({'title': ' \n\t'}, 'Astrion Remote'),
        (<String, String>{}, 'Astrion Remote'),
      ]) {
        final thread = parseTask({...raw, 'message': 'private message'}).thread;
        for (final kind in [
          'succeeded',
          'failed',
          'approval',
          'plan',
          'question',
        ]) {
          final event = ActivityNotice('route', 'event', kind, thread);
          for (final zh in [true, false]) {
            expect(event.toPayload(zh), {
              'title': expected,
              'body': event.body(zh),
              'route': 'route',
              'id': 'event',
            });
          }
        }
      }
    },
  );

  test('cold background launch never reports preexisting history', () {
    final tasks = [activity('succeeded'), activity('failed', workspace: '')];
    for (final seed in [null, '', '{}']) {
      final scan = scanActivity(scope, tasks, previous: seed);
      expect(scan.notices, isEmpty);
      expect(scan.confirming, isFalse);
      final still = scanActivity(scope, tasks, previous: scan.checkpoint);
      expect(still.notices, isEmpty);
      expect(still.checkpoint, scan.checkpoint);
    }
  });

  test('terminal states require stable idle, ignore handoff and retries', () {
    for (final state in ['succeeded', 'failed']) {
      var scan = scanActivity(scope, [activity('running')]);
      scan = scanActivity(scope, [
        activity(state, running: true),
      ], previous: scan.checkpoint);
      expect(scan.running, isTrue);
      expect(scan.notices, isEmpty);
      scan = scanActivity(scope, [activity(state)], previous: scan.checkpoint);
      expect(scan.confirming, isTrue);
      expect(scan.notices, isEmpty);
      scan = scanActivity(scope, [
        activity('pending'),
      ], previous: scan.checkpoint);
      expect(scan.confirming, isFalse);
      final terminal = activity(state);
      scan = scanActivity(scope, [terminal], previous: scan.checkpoint);
      expect(scan.notices, isEmpty);
      scan = scanActivity(scope, [terminal], previous: scan.checkpoint);
      final event = scan.notices.single;
      expect(event.kind, state);
      expect(event.route, alertRoute(scope, terminal.thread));
      expect(event.route, isNot(alertRoute('2' * 64, terminal.thread)));
      expect(
        event.route,
        isNot(alertRoute(scope, activity(state, workspace: '').thread)),
      );
      expect(event.toPayload(true)['title'], 'private title');
      expect(event.body(true), isNot(contains('title')));
      expect(event.body(false), isNot(contains('secret')));
      scan = scanActivity(scope, [terminal], previous: scan.checkpoint);
      expect(scan.notices, isEmpty);
      scan = scanActivity(scope, [
        activity('cancelled', run: 'second'),
      ], previous: scan.checkpoint);
      expect(scan.notices, isEmpty);
    }
  });

  test(
    'manual prompts coalesce by kind, deduplicate IDs, and hide content',
    () {
      var scan = scanActivity(scope, [activity('running')]);
      final pending = activity(
        'running',
        approvals: ['ask-1', 'ask-1', 'ask-2'],
        questions: ['answer'],
      );
      scan = scanActivity(scope, [pending], previous: scan.checkpoint);
      expect(scan.notices.map((event) => event.kind), ['approval', 'question']);
      expect(scan.notices.map((e) => e.id).toSet(), hasLength(2));
      expect(
        scan.notices.map((e) => e.toPayload(false)['title']),
        everyElement('private title'),
      );
      for (final raw in [
        'chat-secret',
        'ws-secret',
        'title',
        'run-secret',
        'ask-',
        'answer',
      ]) {
        expect(scan.checkpoint, isNot(contains(raw)));
      }
      scan = scanActivity(scope, [
        activity('running'),
      ], previous: scan.checkpoint);
      scan = scanActivity(scope, [pending], previous: scan.checkpoint);
      expect(scan.notices, isEmpty);
      scan = scanActivity(scope, [
        activity('running', questions: ['answer', 'new']),
      ], previous: scan.checkpoint);
      expect(scan.notices.single.kind, 'question');
      scan = scanActivity(scope, [
        activity('running', run: 'other', approvals: ['ask-1']),
      ], previous: scan.checkpoint);
      expect(scan.notices.single.kind, 'approval');
    },
  );

  testWidgets(
    'opt-in, batch changes, and resolve cold or warm taps only on the right device',
    (tester) async {
      final task = activity('running');
      final route = alertRoute(scope, task.thread);
      final calls = <MethodCall>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        if (call.method == 'start') return {'enabled': true, 'route': route};
        if (call.method == 'enable') return (call.arguments as Map)['enabled'];
        return null;
      });
      final alerts = Alerts();
      addTearDown(alerts.dispose);
      final opened = <ThreadInfo>[];
      expect(await alerts.start(Device(scope), opened.add), isTrue);
      alerts.update([]);
      await tester.pump(const Duration(milliseconds: 200));
      expect(calls.map((e) => e.method), ['start']);
      alerts.update([activity('pending')]);
      alerts.update([task]);
      await tester.pump(const Duration(milliseconds: 200));
      expect(opened.single.id, task.conversationId);
      expect(calls.map((e) => e.method), ['start', 'baseline']);
      expect(jsonEncode(calls.last.arguments), isNot(contains('secret')));
      alerts.update([task]);
      await tester.pump(const Duration(milliseconds: 200));
      expect(calls, hasLength(2));
      Future<void> tap(String id) async {
        final ByteData bytes = channel.codec.encodeMethodCall(
          MethodCall('tap', id),
        );
        await messenger.handlePlatformMessage(channel.name, bytes, (_) {});
        await tester.pump();
      }

      await tap(alertRoute('2' * 64, task.thread));
      expect(opened, hasLength(1));
      await tap(route);
      expect(opened, hasLength(2));
      expect(await alerts.enable(false), isFalse);
      await tap(route);
      expect(opened, hasLength(2));
      expect(await alerts.enable(true), isTrue);
      expect(calls.where((e) => e.method == 'enable'), hasLength(2));
      alerts.dispose();
      await tap(route);
      expect(opened, hasLength(2));
    },
  );

  testWidgets(
    'sign-out clears all devices, stops delayed writes and retains appearance',
    (tester) async {
      FlutterSecureStorage.setMockInitialValues({
        'astrion.mobile.session.v1': 'session',
        'astrion.mobile.v1.old': 'other data',
        'mobile.appearance.v1': 'appearance',
      });
      final calls = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return null;
      });
      final journal = RecoveryJournal('example');
      journal.visit('chat', 'draft', 'id', null);
      journal.setDraft('draft', 'private draft');
      // Logout now clears the filesystem-backed history as well as preferences.
      await tester.runAsync(clearSavedSessions);
      await tester.pump(const Duration(milliseconds: 500));
      await journal.flush();
      expect(await readSession(), isNull);
      expect(await deviceStorage.readAll(), {
        'mobile.appearance.v1': 'appearance',
      });
      expect(calls, ['clear']);
    },
  );
  testWidgets('iOS headless wake does not start an interactive sign-in', (
    tester,
  ) async {
    FlutterSecureStorage.setMockInitialValues({});
    final worker = const MethodChannel(
      'com.cyjai.astrion.mobile/alerts.worker',
    );
    final calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(worker, (call) async {
      calls.add(call);
      if (call.method == 'begin') return {'scope': scope};
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(worker, null));
    await pollAlerts();
    expect(calls.map((e) => e.method), ['begin', 'finish']);
    expect(calls.last.arguments, isFalse);
    expect(activeRemote, isNull);
  });
}
