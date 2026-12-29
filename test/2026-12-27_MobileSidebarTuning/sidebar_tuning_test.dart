import 'dart:async';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart' as data;
import 'package:astrion_mobile/ui/history_backdrop.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversationDisplay/sidebar_test.dart'
    show SidebarHost;
import '../2026-12-27_MobileConversations/controller_test.dart' as fixtures;
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Harness, Scene, withSurface;

Finder keyed(String key) => find.byKey(ValueKey(key));

class CountingPainter extends CustomPainter {
  CountingPainter(Listenable repaint) : super(repaint: repaint);
  int paints = 0;

  @override
  void paint(Canvas canvas, Size size) {
    paints++;
    canvas.drawRect(Offset.zero & size, Paint()..color = Colors.blue);
  }

  @override
  bool shouldRepaint(covariant CountingPainter oldDelegate) => false;
}

class GatedSidebarHost extends SidebarHost {
  bool hold = false;
  final gates = <String, Completer<data.Row>>{};

  @override
  Future<data.Row> get(String path, {String? workspace}) {
    if (hold &&
        (path == '/api/chat/conversations' ||
            path.startsWith('/api/conversations?'))) {
      final key = workspace ?? 'chat';
      return (gates[key] = Completer<data.Row>()).future;
    }
    return super.get(path, workspace: workspace);
  }

  void completeAll() {
    for (final entry in gates.entries) {
      if (entry.key == 'chat') {
        entry.value.complete({
          'data': [
            {'id': 'conv_a', 'title': 'Chat latest'},
          ],
        });
      } else {
        entry.value.complete({
          'data': {
            'conversations': [
              {'id': 'conv_a', 'title': '${entry.key} latest'},
            ],
            'has_more': false,
          },
        });
      }
    }
  }
}

class SelectedScene extends Scene {
  ThreadInfo? opened;
  List<HistorySection> visibleSections = const [
    HistorySection(
      key: 'chat',
      title: 'Chat',
      lane: Lane.chat,
      threads: [
        ThreadInfo(id: 'active', title: '当前对话', lane: Lane.chat),
        ThreadInfo(id: 'other', title: '其他对话', lane: Lane.chat),
      ],
    ),
  ];

  @override
  List<HistorySection> get sections => visibleSections;

  void updateTitle(String title) {
    visibleSections = [
      HistorySection(
        key: 'chat',
        title: 'Chat',
        lane: Lane.chat,
        threads: [ThreadInfo(id: 'active', title: title, lane: Lane.chat)],
      ),
    ];
    notifyListeners();
  }

  @override
  Future<void> open(ThreadInfo thread) async {
    opened = thread;
    await super.open(thread);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets('drawer progress reuses the body paint but preserves updates', (
    t,
  ) async {
    final progress = AnimationController(vsync: t);
    final changes = ValueNotifier(0);
    final painter = CountingPainter(changes);
    addTearDown(progress.dispose);
    addTearDown(changes.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.light),
        home: Scaffold(
          body: HistoryBackdrop(
            progress: progress,
            body: CustomPaint(painter: painter, child: const SizedBox.expand()),
          ),
        ),
      ),
    );
    final initial = painter.paints;
    expect(initial, greaterThan(0));
    expect(keyed('history-body-paint'), findsOneWidget);
    for (final value in [.2, .4, .6, .8]) {
      progress.value = value;
      await t.pump();
      expect(painter.paints, initial, reason: 'progress $value');
    }
    changes.value++;
    await t.pump();
    expect(painter.paints, greaterThan(initial));
    expect(
      t
          .widget<SnapshotWidget>(keyed('history-snapshot'))
          .controller
          .allowSnapshotting,
      isFalse,
    );
  });

  test(
    'sidebar refresh notifications wait for motion, other changes do not',
    () async {
      final host = GatedSidebarHost();
      final c = fixtures.controller(host);
      await c.start();
      await c.refreshHistory();
      await c.refreshSidebar();
      await Future<void>.delayed(Duration.zero);

      var notifications = 0;
      void observe() => notifications++;
      c.addListener(observe);
      addTearDown(() => c.removeListener(observe));
      setSidebarTransition(c, true);
      host.hold = true;
      final refresh = c.refreshSidebar();
      await Future<void>.delayed(Duration.zero);
      expect(host.gates.keys.toSet(), {'chat', 'one', 'two'});
      host.completeAll();
      await refresh;
      await Future<void>.delayed(Duration.zero);
      expect(notifications, 0);
      expect(
        c.sections
            .singleWhere((s) => s.workspaceId == 'one')
            .threads
            .first
            .title,
        'one latest',
      );

      c.setCompactMessageDisplay('full');
      expect(notifications, 1, reason: 'non-sidebar updates remain live');
      setSidebarTransition(c, false);
      await Future<void>.delayed(Duration.zero);
      expect(
        notifications,
        2,
        reason: 'one notification publishes all results',
      );
    },
  );

  testWidgets('drawer releases queued changes at the end and on disposal', (
    t,
  ) async {
    final host = SidebarHost();
    final c = fixtures.controller(host);
    await t.runAsync(c.start);
    await c.refreshHistory();
    await c.refreshSidebar();
    await t.pump();
    final progress = AnimationController(vsync: t);
    addTearDown(progress.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.light),
        home: Scaffold(
          body: HistoryGlass(
            data: c,
            controller: progress,
            choose: (_) {},
            pages: const [],
            settings: () {},
            open: (_) {},
            create: () {},
            close: () {},
          ),
        ),
      ),
    );
    var notifications = 0;
    void observe() => notifications++;
    c.addListener(observe);
    addTearDown(() => c.removeListener(observe));

    progress.value = .4;
    await t.pump();
    await c.refreshSidebar();
    await t.pump();
    expect(notifications, 0);
    progress.value = 1;
    await t.pump();
    expect(notifications, 1);

    progress.value = .6;
    await t.pump();
    await c.refreshSidebar();
    await t.pump();
    expect(notifications, 1);
    await t.pumpWidget(const SizedBox());
    await t.pump();
    expect(notifications, 2);
  });

  testWidgets('settling picks up other state changes during motion', (t) async {
    final scene = SelectedScene();
    final progress = AnimationController(vsync: t);
    addTearDown(scene.dispose);
    addTearDown(progress.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.light),
        home: Scaffold(
          body: AnimatedBuilder(
            animation: scene,
            builder: (context, _) => HistoryGlass(
              data: scene,
              controller: progress,
              choose: (_) {},
              pages: const [],
              settings: () {},
              open: (_) {},
              create: () {},
              close: () {},
            ),
          ),
        ),
      ),
    );
    progress.value = .4;
    await t.pump();
    expect(find.text('当前对话'), findsOneWidget);
    scene.updateTitle('状态已刷新');
    await t.pump();
    expect(find.text('当前对话'), findsOneWidget);
    progress.value = 1;
    await t.pump();
    expect(find.text('状态已刷新'), findsOneWidget);
  });

  withSurface('selected conversation has no fill and keeps its actions', (
    t,
  ) async {
    final scene = SelectedScene()..id = 'active';
    final h = Harness(t, source: scene);
    await h.mount();
    await t.tap(keyed('history').last);
    await h.settle();
    final selected = keyed('thread:chat:active');
    final other = keyed('thread:chat:other');
    expect(t.widget<Tap>(selected).selected, isTrue);
    expect(t.widget<Tap>(other).selected, isFalse);
    expect(t.widget<Tap>(selected).onTap, isNotNull);
    expect(t.widget<Tap>(selected).onHold, isNotNull);
    expect(
      find.descendant(of: selected, matching: find.byType(DecoratedBox)),
      findsNothing,
    );
    await t.longPress(selected);
    await h.settle();
    expect(find.text('复制标题'), findsOneWidget);
    Navigator.of(t.element(find.text('复制标题'))).pop();
    await h.settle();
    await t.tap(selected);
    await h.settle();
    expect(scene.opened?.id, 'active');
  });
}
