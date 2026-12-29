import 'dart:async';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart' as wire;
import 'package:astrion_mobile/ui/dock_glyph.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as f;
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Harness, Scene, withSurface;
import '../2026-12-27_MobileSidebarTuning/sidebar_tuning_test.dart'
    show SelectedScene;

class ResumeScene extends Scene {
  @override
  bool refreshing = false;
  void refreshState(bool value) {
    refreshing = value;
    notifyListeners();
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  withSurface(
    'in-memory refresh actually shows and dismisses the phone banner',
    (t) async {
      final scene = ResumeScene()
        ..id = 'conv_a'
        ..active = true;
      final h = Harness(t, source: scene);
      await h.mount();
      final banner = find.text('正在同步最新进度');
      expect(banner, findsNothing);
      scene.refreshState(true);
      await h.settle();
      expect(banner, findsOneWidget);
      expect(find.text('正在同步本地记录'), findsNothing);
      scene.refreshState(false);
      await h.settle();
      expect(banner, findsNothing);
    },
  );

  withSurface('a title owns the row height with a limited horizontal inset', (
    t,
  ) async {
    final scene = SelectedScene()..id = 'active';
    final h = Harness(t, source: scene);
    await h.mount();
    await t.tap(find.byKey(const ValueKey('history')).last);
    await h.settle();
    final title = find.text('其他对话');
    final rect = t.getRect(title);
    final hit = t.getRect(find.byKey(const ValueKey('thread:chat:other')));
    expect(hit.height, 45);
    expect(rect.left, 27);
    expect(hit.left, rect.left - 10);
    expect(hit.right, rect.right + 10);
    expect(hit.center.dy, rect.center.dy);
    for (final position in [
      rect.centerRight + const Offset(28, 0),
      rect.centerRight + const Offset(11, 0),
      rect.centerLeft - const Offset(11, 0),
    ]) {
      await t.tapAt(position);
      await h.settle();
      expect(scene.opened, isNull);
      // The existing background dismisses the drawer on a blank tap.
      expect(title, findsNothing);
      await t.tap(find.byKey(const ValueKey('history')).last);
      await h.settle();
    }
    await t.tapAt(hit.topLeft + const Offset(1, 1));
    await h.settle();
    expect(scene.opened?.id, 'other');
  });

  for (final running in [false, true]) {
    withSurface('a status marker never opens a thread, running = $running', (
      t,
    ) async {
      final scene = SelectedScene()..id = 'active';
      scene.visibleSections = [
        HistorySection(
          key: 'chat',
          title: 'Chat',
          lane: Lane.chat,
          threads: [
            ThreadInfo(
              id: 'other',
              title: '短',
              lane: Lane.chat,
              running: running,
              unread: !running,
            ),
          ],
        ),
      ];
      final h = Harness(t, source: scene);
      await h.mount();
      await t.tap(find.byKey(const ValueKey('history')).last);
      await h.settle();
      final hit = t.getRect(find.byKey(const ValueKey('thread:chat:other')));
      final dot = t.getRect(
        find.byType(running ? RunningDot : UnreadCompletionDot),
      );
      expect(dot.left, t.getRect(find.text('短')).right + 8);
      expect(hit.right, dot.left);
      await t.tapAt(dot.center);
      await h.settle();
      expect(scene.opened, isNull);
      expect(find.text('短'), findsNothing);
    });
  }

  for (final brightness in Brightness.values) {
    testWidgets(
      'Android selection is flat and all three icons fill in $brightness',
      (t) async {
        var active = TabPage.home;
        await t.pumpWidget(
          MaterialApp(
            theme: phoneTheme(brightness),
            home: Scaffold(
              body: Center(
                child: StatefulBuilder(
                  builder: (ctx, update) => Dock(
                    pages: const [TabPage.home, TabPage.asta, TabPage.more],
                    active: active,
                    choose: (next) => update(() => active = next),
                    pin: (_) {},
                    waiting: false,
                  ),
                ),
              ),
            ),
          ),
        );
        await t.pumpAndSettle();
        for (final (tab, asset) in [
          (TabPage.home, 'mobile-home-fill'),
          (TabPage.asta, 'mobile-asta-fill'),
          (TabPage.more, 'mobile-layout-grid-fill'),
        ]) {
          final item = find.byKey(ValueKey('tab-${tab.name}'));
          await t.tap(item);
          await t.pumpAndSettle();
          expect(active, tab);
          expect(find.byType(DockGlyph), findsNothing);
          final glyph = t.widget<WebIcon>(
            find.descendant(of: item, matching: find.byType(WebIcon)),
          );
          expect(glyph.assetName, asset);
          expect(glyph.color, t.element(item).ink);
          final pill = find.descendant(
            of: find.byType(Dock),
            matching: find.byType(DecoratedBox),
          );
          final decoration =
              t.widget<DecoratedBox>(pill).decoration as BoxDecoration;
          expect(decoration.gradient, isNull);
          expect(decoration.border, isNull);
          expect(decoration.color!.a, 1);
          expect(t.getCenter(pill), t.getCenter(item));
        }
        await t.drag(
          find.byKey(const ValueKey('tab-more')),
          const Offset(-90, 0),
        );
        await t.pumpAndSettle();
        expect(active, TabPage.asta);
      },
      variant: TargetPlatformVariant.only(TargetPlatform.android),
    );
  }

  test(
    'foreground refresh with no cache keeps progress visible until the current request finishes',
    () async {
      final host = f.Host()..snapshot = () => f.agent(running: true);
      final c = f.controller(host);
      await c.start();
      await c.open(f.first);
      expect(c.running, isTrue);
      final pending = Completer<wire.Row>();
      host.bootstrap = (_, ws) => ws == 'one'
          ? pending.future
          : Future.value(f.agent(workspace: 'two'));
      c.setActive(true);
      expect(c.cached, isFalse);
      expect(c.syncingProgress, isTrue);
      await f.waitUntil(
        () => host.reads.where((s) => s.contains('/bootstrap')).length == 2,
      );
      await c.open(f.second);
      expect(c.syncingProgress, isFalse);
      pending.complete(f.agent(answer: 'stale'));
      await Future<void>.delayed(Duration.zero);
      expect(c.workspaceId, 'two');
      expect(c.messages.last.text, isNot('stale'));
      expect(c.syncingProgress, isFalse);
    },
  );

  test(
    'foreground sync clears on failure, reconnect and a blank draft',
    () async {
      final host = f.Host();
      final c = f.controller(host);
      await c.start();
      await c.open(f.first);
      host.offline = true;
      c.setActive(true);
      expect(c.syncingProgress, isTrue);
      await f.waitUntil(() => c.offline && !c.refreshing);
      expect(c.syncingProgress, isFalse);
      host.offline = false;
      final retry = c.refresh();
      expect(c.syncingProgress, isTrue);
      await retry;
      expect(c.offline || c.syncingProgress, isFalse);
      await c.newThread();
      c.setActive(false);
      c.setActive(true);
      expect(c.syncingProgress, isFalse);
    },
  );

  test(
    'a new desktop turn discovered by the task index shows progress',
    () async {
      final host = f.Host();
      final c = f.controller(host, active: true);
      await c.start();
      await c.open(f.first);
      final latest = Completer<wire.Row>();
      var count = 0;
      host.bootstrap = (_, _) async {
        if (++count == 1) return f.agent();
        return latest.future;
      };
      host.tasks = [
        {
          'workspace_id': 'one',
          'conversation_id': 'conv_a',
          'task_id': 'from-desktop',
          'status': 'succeeded',
        },
      ];
      await c.refresh();
      await f.waitUntil(() => count == 2);
      expect(c.refreshing, isFalse);
      expect(c.syncingProgress, isTrue);
      latest.complete(f.agent(answer: 'desktop reply'));
      await f.waitUntil(() => !c.syncingProgress);
      expect(c.messages.last.text, 'desktop reply');
    },
  );

  test(
    'manual reconnect after an uncached first load failed remains visible',
    () async {
      final host = f.Host();
      final c = f.controller(host);
      await c.start();
      host.offline = true;
      await c.open(f.first);
      expect(c.offline, isTrue);
      host.offline = false;
      final latest = Completer<wire.Row>();
      host.bootstrap = (_, _) => latest.future;
      final reconnect = c.refresh();
      expect(c.syncingProgress, isTrue);
      latest.complete(f.agent(answer: 'restored'));
      await reconnect;
      expect(c.syncingProgress, isFalse);
      expect(c.messages.last.text, 'restored');
    },
  );

  test(
    'continuous events stay silent, lost cursor shows recovery during the replacement snapshot',
    () async {
      final host = f.Host()..snapshot = () => f.agent(running: true);
      final c = f.controller(host, active: true);
      await c.start();
      await c.open(f.first);
      final snapshot = Completer<wire.Row>();
      host.bootstrap = (_, _) => snapshot.future;
      var calls = 0;
      host.poll = (_) async => {
        'data': {
          'conversation_id': 'conv_a',
          'task_id': 'run-1',
          'workspace_id': 'one',
          'status': 'running',
          'next_offset': 38,
          'window_start': ++calls == 1 ? 20 : 47,
          'events': [],
        },
      };
      await f.waitUntil(() => calls == 1);
      expect(c.syncingProgress, isFalse);
      await f.waitUntil(() => c.syncingProgress);
      snapshot.complete(f.agent(answer: 'latest'));
      await f.waitUntil(() => !c.syncingProgress);
      expect(c.messages.last.text, 'latest');
    },
  );
}
