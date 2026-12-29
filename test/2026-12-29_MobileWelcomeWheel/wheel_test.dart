import 'dart:ui' as ui;

import 'package:astrion_mobile/data/conversations.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;
import '../2026-12-27_MobileFrontend/scene.dart' show Scene;
import '../2026-12-29_MobileWelcomeTasks/welcome_tasks_test.dart'
    show entry, rear, task, toggle;

class _Queue extends Scene {
  @override
  List<TaskInfo> tasks = List.generate(12, (i) => task(i));

  void replaceTasks(List<TaskInfo> items) {
    tasks = items;
    notifyListeners();
  }
}

final wheel = find.byKey(const ValueKey('welcome-task-wheel'));
final layers = find.byKey(const ValueKey('welcome-wheel-layers'));
final question = find.byKey(const ValueKey('welcome-question'));

Rect painted(WidgetTester t, Finder f) {
  final box = t.renderObject<RenderBox>(f);
  final transform = box.getTransformTo(null);
  expect(transform.entry(0, 1), closeTo(0, .0001));
  expect(transform.entry(1, 0), closeTo(0, .0001));
  expect(transform.entry(0, 0), closeTo(transform.entry(1, 1), .0001));
  return MatrixUtils.transformRect(transform, Offset.zero & box.size);
}

void verifyOrder(WidgetTester t) {
  final stack = t.widget<Stack>(layers);
  final order = stack.children.map((child) {
    final key = child.key! as ValueKey<(String, String?)>;
    final id = key.value.$2;
    return id == null ? 0 : int.parse(id.substring(4)) + 1;
  }).toList();
  expect(order.sublist(order.length - 3), [2, 1, 0]);
  double? lastY;
  for (final index in order) {
    final rect = painted(t, index == 0 ? toggle : rear(index - 1));
    if (lastY != null) expect(rect.center.dy, lessThanOrEqualTo(lastY + .01));
    lastY = rect.center.dy;
  }
  for (int i = 1; i < order.length; i++) {
    expect(order[i], lessThan(order[i - 1]));
  }
  final summary = painted(t, toggle);
  final first = painted(t, rear(0));
  final second = painted(t, rear(1));
  final viewport = painted(t, wheel);
  void opaqueWhenCovering(Rect front, Rect back, String? id) {
    if (!front.intersect(back).overlaps(viewport) || !front.overlaps(back)) {
      return;
    }
    final key = ValueKey<(String, String?)>(('wheel-depth', id));
    expect(t.widget<Opacity>(find.byKey(key)).opacity, 1);
  }

  opaqueWhenCovering(summary, first, null);
  opaqueWhenCovering(first, second, 'task0');
  expect(first.center.dx, closeTo(summary.center.dx, .01));
  expect(second.center.dx, closeTo(summary.center.dx, .01));
  expect(t.takeException(), isNull);
}

void checkDeck(WidgetTester t) {
  verifyOrder(t);
  final summary = painted(t, toggle);
  final first = painted(t, rear(0));
  final second = painted(t, rear(1));
  expect(first.bottom - summary.bottom, closeTo(8, .05));
  expect(second.bottom - first.bottom, closeTo(8, .05));
  expect(summary.width - first.width, closeTo(20, .05));
  expect(first.width - second.width, closeTo(20, .05));
  expect(entry(0), findsNothing);
  expect(rear(2), findsNothing);
}

Future<void> sample(WidgetTester t, int frames) async {
  for (int i = 0; i < frames; i++) {
    await t.pump(const Duration(milliseconds: 8));
    verifyOrder(t);
  }
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
    final variant = TargetPlatformVariant.only(platform);
    testWidgets('empty welcome disposes without starting a ticker', (t) async {
      final h = Harness(t, source: _Queue()..tasks = []);
      await h.mount();
      expect(wheel, findsNothing);
      await t.pumpWidget(const SizedBox.shrink());
      expect(t.takeException(), isNull);
    }, variant: variant);

    for (final dark in [false, true]) {
      testWidgets('both shadow gutters retain the fade, dark=$dark', (t) async {
        final previous = debugDisableShadows;
        final h = Harness(t, source: _Queue());
        debugDisableShadows = false;
        try {
          await h.mount(dark: dark);
          await t.tap(toggle);
          await h.settle();
        } finally {
          debugDisableShadows = previous;
        }
        final bounds = painted(t, wheel);
        final card = painted(t, rear(0));
        expect(card.left, closeTo(22, .01));
        expect(bounds.left, closeTo(0, .01));
        expect(bounds.right - card.right, closeTo(22, .01));
        final boundary =
            h.captureKey.currentContext!.findRenderObject()!
                as RenderRepaintBoundary;
        final y = boundary.globalToLocal(card.center).dy.round() + 6;
        final colors = await t.runAsync(() async {
          final image = await boundary.toImage();
          try {
            final data = (await image.toByteData(
              format: ui.ImageByteFormat.rawRgba,
            ))!;
            int red(int x) => data.getUint8((image.width * y + x) * 4);
            return [
              for (final x in [19, 12, 1]) [red(x), red(image.width - x - 1)],
            ];
          } finally {
            image.dispose();
          }
        });
        for (final side in [0, 1]) {
          final levels = [for (final pair in colors!) pair[side]];
          expect(levels.first, lessThan(levels.last), reason: '$levels');
          expect(levels[1], inInclusiveRange(levels.first, levels.last));
        }
      }, variant: variant);
    }

    testWidgets(
      'summary and real entries share continuous depth with no snap',
      (t) async {
        final h = Harness(t, source: _Queue());
        await h.mount();
        checkDeck(t);
        expect(find.text('12 个对话运行中'), findsOneWidget);
        await t.tap(toggle);
        await h.settle();
        final title = painted(t, question);
        final center = painted(t, wheel).center;
        final full = painted(t, entry(0));
        expect(full.center.dy, closeTo(center.dy, .1));
        expect(painted(t, toggle).width / full.width, closeTo(.9, .01));
        expect(painted(t, entry(1)).width / full.width, closeTo(.9, .01));
        final position = Scrollable.of(t.element(entry(0))).position;
        final stride = position.pixels;
        position.jumpTo(1.5 * stride);
        await h.settle();
        final a = painted(t, entry(0));
        final b = painted(t, entry(1));
        expect(a.width, closeTo(b.width, .01));
        expect(a.center.dy + b.center.dy, closeTo(2 * center.dy, .01));
        expect(position.pixels, closeTo(1.5 * stride, .1));
        final drag = await t.startGesture(center);
        await drag.moveBy(const Offset(0, -48));
        await t.pump(const Duration(milliseconds: 120));
        await drag.moveBy(const Offset(0, -19));
        await t.pump(const Duration(milliseconds: 200));
        await drag.up();
        await t.pump(const Duration(seconds: 1));
        final released = position.pixels;
        expect(released, greaterThan(1.5 * stride));
        final fraction = (released / stride) % 1;
        expect(fraction, inExclusiveRange(.03, .97));
        await h.settle();
        expect(position.pixels, closeTo(released, .01));
        await t.drag(wheel, const Offset(0, -155));
        await h.settle();
        expect(painted(t, toggle).bottom, lessThan(painted(t, wheel).top));
        expect(toggle.hitTestable(), findsNothing);
        expect(painted(t, question), title);
        position.jumpTo(0);
        await h.settle();
        expect(painted(t, toggle).center.dy, closeTo(center.dy, .1));
        expect(painted(t, toggle).width, closeTo(full.width, .1));
        await t.tap(toggle);
        await h.settle();
        checkDeck(t);
        await t.tap(toggle);
        await h.settle();
        expect(painted(t, entry(0)).center.dy, closeTo(center.dy, .1));
      },
      variant: variant,
    );

    testWidgets(
      '8ms samples keep rear cards underneath even on a rapid reversal',
      (t) async {
        final h = Harness(t, source: _Queue());
        await h.mount(dark: true);
        checkDeck(t);
        await t.tap(toggle);
        await t.pump();
        await sample(t, 41);
        await t.tap(toggle);
        await t.pump();
        await sample(t, 7);
        final before = painted(t, rear(0));
        await t.tap(toggle);
        await t.pump();
        expect(painted(t, rear(0)).center.dy, closeTo(before.center.dy, .1));
        await sample(t, 41);
        await t.tap(toggle);
        await t.pump();
        await sample(t, 22);
        checkDeck(t);
      },
      variant: variant,
    );

    testWidgets(
      'collapse from the end through composer focus restores the front',
      (t) async {
        final h = Harness(t, source: _Queue()..current = Lane.agent);
        await h.mount(screen: const Size(344, 640));
        await t.tap(toggle);
        await h.settle();
        final pos = Scrollable.of(t.element(entry(0))).position;
        pos.jumpTo(pos.maxScrollExtent);
        await h.settle();
        expect(entry(11).hitTestable(), findsOneWidget);
        await t.tap(h.field);
        await t.pump();
        await sample(t, 23);
        FocusManager.instance.primaryFocus?.unfocus();
        await h.settle();
        checkDeck(t);
        await t.tap(toggle);
        await h.settle();
        expect(
          painted(t, entry(0)).center.dy,
          closeTo(painted(t, wheel).center.dy, .1),
        );
      },
      variant: variant,
    );

    testWidgets(
      'when the list shrinks at the end the new last card stays reachable',
      (t) async {
        final scene = _Queue();
        final h = Harness(t, source: scene);
        await h.mount();
        await t.tap(toggle);
        await h.settle();
        final pos = Scrollable.of(t.element(entry(0))).position;
        pos.jumpTo(pos.maxScrollExtent);
        await h.settle();
        scene.replaceTasks(List.generate(5, (i) => task(i)));
        await h.settle();
        expect(
          painted(t, entry(4)).center.dy,
          closeTo(painted(t, wheel).center.dy, .1),
        );
        expect(entry(11), findsNothing);
        await t.tap(entry(4));
        await h.settle();
        expect(scene.id, 'thread4');
      },
      variant: variant,
    );

    testWidgets(
      'live threshold, deduplication, pending first and reduced motion',
      (t) async {
        final scene = _Queue();
        final h = Harness(t, source: scene);
        await h.mount(reduce: true, en: true);
        await t.tap(toggle);
        await h.settle();
        scene.replaceTasks([task(1), task(2), task(3), task(4, done: true)]);
        await h.settle();
        expect(wheel, findsNothing);
        for (final id in [1, 2, 3]) {
          expect(entry(id).hitTestable(), findsOneWidget);
        }
        scene.replaceTasks([
          task(1),
          task(2),
          task(3),
          task(4, waiting: true),
          task(1),
        ]);
        await h.settle();
        expect(find.text('4 conversations running'), findsOneWidget);
        expect(
          painted(t, entry(4)).center.dy,
          closeTo(painted(t, wheel).center.dy, .1),
        );
        await t.tap(entry(4));
        await h.settle();
        expect(scene.id, 'thread4');
      },
      variant: variant,
    );
  }
}
