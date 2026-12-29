import 'package:astrion_mobile/data/conversations.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;
import '../2026-12-27_MobileFrontend/scene.dart' show Scene;
import '../2026-12-28_MobileReadingPosition/reading_test.dart'
    show DrawerFixture;

TaskInfo task(
  int i, {
  bool waiting = false,
  bool done = false,
  bool background = false,
}) => TaskInfo(
  id: 'task$i',
  conversationId: 'thread$i',
  title: 'Title $i',
  lane: Lane.agent,
  workspaceId: 'workspace$i',
  waiting: waiting,
  status: done ? 'completed' : 'running',
  backgroundRunning: background,
);

class _Tasks extends Scene {
  @override
  List<TaskInfo> tasks = [
    task(1),
    task(2, waiting: true),
    task(3, done: true),
    task(4, done: true, background: true),
    task(5),
  ];
  void replace(List<TaskInfo> next) {
    tasks = next;
    notifyListeners();
  }
}

Finder entry(int i) => find.byKey(ValueKey(('welcome-task', 'task$i')));
Finder rear(int i) => find.byKey(ValueKey(('welcome-task-back', 'task$i')));
final toggle = find.byKey(const ValueKey('welcome-task-toggle'));

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
    final variant = TargetPlatformVariant.only(platform);
    testWidgets(
      'three active tasks keep the original deck and waiting first',
      (t) async {
        final scene = _Tasks()..tasks.removeLast();
        final h = Harness(t, source: scene);
        await h.mount();
        expect(entry(2).hitTestable(), findsOneWidget);
        expect(
          find.descendant(of: toggle, matching: find.text('3')),
          findsOneWidget,
        );
        expect(rear(5), findsNothing);
        expect(
          t.getBottomLeft(rear(1)).dy - t.getBottomLeft(entry(2)).dy,
          closeTo(8, .01),
        );
        expect(
          t.getBottomLeft(rear(4)).dy - t.getBottomLeft(rear(1)).dy,
          closeTo(8, .01),
        );
        await t.tap(entry(2));
        await t.pump();
        await t.pump(const Duration(milliseconds: 130));
        final partial = t.getSize(rear(1)).height;
        expect(partial, greaterThan(8));
        await h.settle();
        expect(partial, lessThan(t.getSize(rear(1)).height));
        expect(entry(3), findsNothing);
        for (final i in [2, 1, 4]) {
          expect(entry(i).hitTestable(), findsOneWidget);
        }
        await t.tap(toggle);
        await h.settle();
        expect(entry(4), findsNothing);
        await t.tap(toggle);
        await h.settle();
        await t.tap(entry(4));
        await h.settle();
        expect(scene.id, 'thread4');
      },
      variant: variant,
    );

    testWidgets(
      'task refresh removes stale entries and preserves single tap',
      (t) async {
        final scene = _Tasks();
        final h = Harness(t, source: scene);
        await h.mount(reduce: true);
        await t.tap(toggle);
        await t.pump();
        expect(entry(2).hitTestable(), findsOneWidget);
        scene.replace([]);
        await h.settle();
        expect(toggle, findsNothing);
        expect(entry(2), findsNothing);
        scene.replace([task(7)]);
        await h.settle();
        expect(toggle, findsNothing);
        await t.tap(entry(7));
        await h.settle();
        expect(scene.id, 'thread7');
      },
      variant: variant,
    );

    testWidgets('the last of many tasks can be reached inside the wheel', (
      t,
    ) async {
      final scene = _Tasks()..tasks = List.generate(16, (i) => task(i));
      final h = Harness(t, source: scene);
      await h.mount(screen: const Size(344, 712), dark: true);
      await t.tap(toggle);
      await h.settle();
      expect(entry(15).hitTestable(), findsNothing);
      final heading = find.byKey(const ValueKey('welcome-heading'));
      final before = t.getCenter(heading);
      final wheel = find.byKey(const ValueKey('welcome-task-wheel'));
      for (int i = 0; i < 9; i++) {
        await t.drag(wheel, const Offset(0, -185));
        await h.settle();
      }
      expect(t.getCenter(heading), before);
      expect(t.getCenter(entry(15)).dy, closeTo(t.getCenter(wheel).dy, .1));
      await t.tap(entry(15));
      await h.settle();
      expect(scene.id, 'thread15');
    }, variant: variant);

    testWidgets('keyboard reverses from an intermediate frame', (t) async {
      final h = Harness(t, source: _Tasks());
      await h.mount();
      double opacity() => t
          .widget<Opacity>(find.byKey(const ValueKey('welcome-task-opacity')))
          .opacity;
      await t.tap(h.field);
      await t.pump();
      h.keyboard(150);
      await t.pump(const Duration(milliseconds: 100));
      final midway = opacity();
      expect(midway, inExclusiveRange(0, 1));
      FocusManager.instance.primaryFocus?.unfocus();
      await t.pump();
      await t.pump();
      expect(opacity(), closeTo(midway, .01));
      h.keyboard(100);
      await t.pump(const Duration(milliseconds: 80));
      expect(opacity(), greaterThan(midway));
      h.keyboard(0);
      await h.settle();
      expect(opacity(), 1);
    }, variant: variant);

    testWidgets('keyboard fades in both directions and suppresses taps', (
      t,
    ) async {
      final h = Harness(t, source: _Tasks()..current = Lane.agent);
      await h.mount();
      double opacity() => t
          .widget<Opacity>(find.byKey(const ValueKey('welcome-task-opacity')))
          .opacity;
      expect(opacity(), 1);
      final welcome = find.byKey(const ValueKey('welcome-workspace'));
      final y = t.getCenter(welcome).dy;
      await t.tap(h.field);
      await t.pump();
      if (platform == TargetPlatform.iOS) {
        expect(t.getCenter(welcome).dy, closeTo(y, .1));
      }
      h.keyboard(160);
      await t.pump(const Duration(milliseconds: 100));
      expect(opacity(), inExclusiveRange(0, 1));
      expect(toggle.hitTestable(), findsNothing);
      h.keyboard(355);
      await h.settle();
      expect(opacity(), 0);
      FocusManager.instance.primaryFocus?.unfocus();
      await t.pump();
      await t.pump();
      h.keyboard(160);
      await t.pump(const Duration(milliseconds: 130));
      expect(opacity(), inExclusiveRange(0, 1));
      h.keyboard(0);
      await h.settle();
      expect(opacity(), 1);
      expect(toggle.hitTestable(), findsOneWidget);
      expect(t.getCenter(welcome).dy, closeTo(y, .1));
    }, variant: variant);

    testWidgets('only the line approaching the clock softens continuously', (
      t,
    ) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(390, 844);
      t.view.viewPadding = const FakeViewPadding(top: 59);
      addTearDown(t.view.reset);
      final drawer = DrawerFixture(t);
      await drawer.mount();
      final heading = drawer.top('heading:s0');
      final effects = <Object>{};
      // Place a real thread at successive heights in the viewport.
      final center = drawer.top('history-row:s0:row0') + 22.5;
      for (final y in [70.0, 62.0, 58.0, 51.0, 44.0, 37.0, 30.0, 22.0]) {
        await drawer.move(center - y);
        expect(drawer.top('heading:s0'), closeTo(heading - center + y, .01));
        expect(t.layers.whereType<ShaderMaskLayer>(), isEmpty);
        // The preceding heading may still be crossing the clock. Inspect
        // the actual thread's enclosing paint effect independently.
        final row = t.renderObject(
          find.byKey(const ValueKey('history-row:s0:row0')),
        );
        final effect = row.parent!.parent!.debugLayer;
        if (y == 70) {
          expect(effect, isNull);
        } else {
          expect(effect, isA<ImageFilterLayer>());
          expect(
            effects.add((effect as ImageFilterLayer).imageFilter!),
            isTrue,
          );
        }
      }
      await drawer.move(0);
      expect(t.layers.whereType<ImageFilterLayer>(), isEmpty);
      await t.pumpWidget(const SizedBox.shrink());
    }, variant: variant);
  }
}
