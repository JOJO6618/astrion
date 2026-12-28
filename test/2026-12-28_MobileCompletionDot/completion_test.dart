import 'dart:async';

import 'package:astrion_mobile/data/completion_marks.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart' hide Row;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileInteraction/interaction_test.dart' show Sample;

Row run(String id, String status, {String workspace = 'one'}) => {
  'workspace_id': workspace,
  'conversation_kind': workspace.isEmpty ? 'chat' : 'agent',
  'conversation_id': 'conv_a',
  'run_id': id,
  'run_status': status,
  'running': status == 'running',
};

class ActivityHost extends fixture.Host {
  ActivityHost() : super('completion-controller');

  @override
  Future<Row> get(String path, {String? workspace}) async {
    if (path == '/api/user-questions/pending' ||
        path == '/api/plan-approvals/pending') {
      return {'success': true, 'items': []};
    }
    return super.get(path, workspace: workspace);
  }
}

class DotScene extends Sample {
  bool delivered = false;
  bool acknowledged = false;

  @override
  VoidCallback? get completionReceipt => delivered && !acknowledged
      ? () {
          acknowledged = true;
          notifyListeners();
        }
      : null;

  @override
  List<HistorySection> get sections => [
    HistorySection(
      key: 'dots',
      title: 'Tasks',
      lane: Lane.agent,
      loading: true,
      threads: [
        const ThreadInfo(
          id: '1',
          title: 'Running',
          lane: Lane.agent,
          running: true,
        ),
        ThreadInfo(
          id: '2',
          title: 'Done',
          lane: Lane.agent,
          unread: delivered && !acknowledged,
        ),
      ],
    ),
  ];
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  const scope = 'agent:one:conv_a';

  test('baseline, a complete turn between polls, re-run and pending work', () {
    final marks = CompletionMarks('baseline');
    void update(Row entry) => marks.update([parseTask(entry)]);
    update(run('historic', 'succeeded'));
    expect(marks.unread(scope), isNull);
    update(run('short', 'succeeded'));
    expect(marks.unread(scope), 'short');
    update(run('later', 'running'));
    expect(marks.unread(scope), isNull);
    update({...run('later', 'succeeded'), 'running': true});
    expect(marks.unread(scope), isNull);
    update({
      ...run('later', 'succeeded'),
      'pending': {
        'approval': ['ask'],
      },
    });
    expect(marks.unread(scope), isNull);
    update(run('later', 'succeeded'));
    marks.markViewed(scope, 'short');
    expect(marks.unread(scope), 'later');
    marks.markViewed(scope, 'later');
    update(run('later', 'succeeded'));
    expect(marks.unread(scope), isNull);
    for (final state in ['failed', 'stopped', 'cancel_requested']) {
      update(run(state, state));
      expect(marks.unread(scope), isNull);
    }
  });

  test(
    'Chat, workspaces and connections have independent durable receipts',
    () async {
      final marks = CompletionMarks('phone')..update([]);
      final tasks = [
        for (final ws in ['', 'one', 'two'])
          parseTask(run('r', 'succeeded', workspace: ws)),
      ];
      marks.update(tasks);
      marks.markViewed(scope, 'r');
      // Drain the in-memory secure storage mock's queued writes before restart.
      await Future<void>.delayed(Duration.zero);
      final restored = CompletionMarks('phone');
      await restored.restore();
      restored.update(tasks);
      expect(restored.unread('chat::conv_a'), 'r');
      expect(restored.unread('agent:two:conv_a'), 'r');
      expect(restored.unread(scope), isNull);
      final other = CompletionMarks('another');
      await other.restore();
      other.update(tasks);
      expect(other.unread('chat::conv_a'), isNull);
      await restored.clear();
      final fresh = CompletionMarks('phone');
      await fresh.restore();
      fresh.update(tasks);
      expect(fresh.unread('agent:two:conv_a'), isNull);
    },
  );

  test('real task index, idle bootstrap and a stale page callback', () async {
    final host = ActivityHost()..tasks = [run('a', 'running')];
    host.bootstrap = (_, ws) async {
      final snapshot = fixture.agent(workspace: ws!);
      final data = row(snapshot['data']);
      return {
        'data': {
          ...data,
          'display': <String, dynamic>{'task': null, 'next_event_idx': 0},
        },
      };
    };
    final c = fixture.controller(host, active: true);
    await c.start();
    await c.refreshSidebar();
    await fixture.waitUntil(() => c.tasks.isNotEmpty);
    ThreadInfo thread(String ws) =>
        c.sections.singleWhere((s) => s.workspaceId == ws).threads.single;
    expect(thread('one').running, isTrue);
    expect(thread('one').unread, isFalse);
    host.tasks = [run('a', 'succeeded')];
    await c.refresh();
    await fixture.waitUntil(() => thread('one').unread);
    expect(thread('one').running, isFalse);
    expect(thread('two').unread, isFalse);
    await c.refreshSidebar();
    expect(thread('one').unread, isTrue);
    final gate = Completer<void>();
    host.wait = gate.future;
    final opening = c.open(fixture.first);
    expect(c.completionReceipt, isNull);
    gate.complete();
    await opening;
    expect(c.error, isNull);
    expect(c.conversationId, fixture.first.id);
    expect(c.completionReceipt, isNotNull);
    final stale = c.completionReceipt!;
    await c.open(fixture.second);
    stale();
    expect(thread('one').unread, isTrue);
    await c.open(fixture.first);
    c.completionReceipt!();
    expect(thread('one').unread, isFalse);
    await c.refresh();
    expect(thread('one').unread, isFalse);
  });

  test(
    'a delayed foreground receipt cannot clear a newer completion',
    () async {
      final host = ActivityHost()..tasks = [run('baseline', 'succeeded')];
      final c = fixture.controller(host, active: true);
      await c.start();
      await c.refreshSidebar();
      await fixture.waitUntil(() => c.tasks.isNotEmpty);
      await c.open(fixture.first);
      ThreadInfo current() =>
          c.sections.singleWhere((s) => s.workspaceId == 'one').threads.single;
      expect(current().unread, isFalse);
      host.tasks = [run('first', 'succeeded')];
      await c.refresh();
      await fixture.waitUntil(() => c.completionReceipt != null);
      final old = c.completionReceipt!;
      c.setActive(false);
      old();
      expect(current().unread, isTrue);
      host.tasks = [run('second', 'succeeded')];
      c.setActive(true);
      await fixture.waitUntil(
        () => c.tasks.single.id == 'second' && !c.refreshing,
      );
      await c.refresh();
      old();
      expect(current().unread, isTrue);
      c.completionReceipt!();
      expect(current().unread, isFalse);
    },
  );

  withSurface('drawer keeps a static green mark until the page is shown', (
    tester,
  ) async {
    final scene = DotScene();
    final harness = Harness(tester, source: scene);
    await harness.mount();
    await tester.tap(find.byKey(const ValueKey('history')).last);
    await harness.settle();
    scene.delivered = true;
    scene.notifyListeners();
    await harness.settle();
    final dot = find.byType(UnreadCompletionDot);
    expect(dot, findsOneWidget);
    expect(find.byType(RunningDot), findsOneWidget);
    expect(find.byType(WaitPulse), findsOneWidget);
    expect(find.bySemanticsLabel(RegExp('已完成，未查看')), findsWidgets);
    final spot = find.descendant(of: dot, matching: find.byType(Container));
    final color =
        (tester.widget<Container>(spot).decoration! as BoxDecoration).color;
    expect(color, CupertinoColors.systemGreen.resolveFrom(tester.element(dot)));
    expect(tester.getSize(spot), const Size.square(8));
    await tester.pump(const Duration(milliseconds: 900));
    expect(tester.getSize(spot), const Size.square(8));
    expect(scene.acknowledged, isFalse);
    await tester.tapAt(Offset(tester.view.physicalSize.width - 8, 290));
    await harness.settle();
    expect(scene.acknowledged, isTrue);
    expect(dot, findsNothing);
  });
}
