import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;
import '../2026-12-27_MobileFrontend/scene.dart' show Scene;
import '../2026-12-29_MobileWelcomeTasks/welcome_tasks_test.dart'
    show entry, task, toggle;

class _RunningScene extends Scene {
  @override
  final List<TaskInfo> tasks = [task(1), task(2), task(3)];
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
    final variant = TargetPlatformVariant.only(platform);
    for (final reduce in [false, true]) {
      testWidgets('card pulse and fixed surface, reduced motion $reduce', (
        t,
      ) async {
        final h = Harness(t, source: _RunningScene());
        await h.mount(dark: reduce, reduce: reduce);
        final dot = find.descendant(
          of: entry(1),
          matching: find.byType(RunningDot),
        );
        expect(t.getSize(dot), const Size.square(24));
        expect(
          find.descendant(of: entry(1), matching: find.byType(WaitPulse)),
          findsNothing,
        );
        final layers = find.descendant(
          of: dot,
          matching: find.byType(Container),
        );
        expect(layers, findsNWidgets(2));
        final surface = find.byKey(const ValueKey('welcome-task-surface'));
        void checkFill() {
          final card = t.widget<DecoratedBox>(surface);
          final fill = card.decoration as BoxDecoration;
          expect(fill.color, t.element(surface).cell);
          expect(fill.color!.a, 1);
          expect(fill.borderRadius, BorderRadius.circular(19));
          expect(
            find.ancestor(of: entry(1), matching: find.byType(Glass)),
            findsNothing,
          );
          expect(
            find.descendant(of: surface, matching: find.byType(BackdropFilter)),
            findsNothing,
          );
        }

        checkFill();
        final initial = t.getSize(layers.first).width;
        final text = t.getTopLeft(find.text('Title 1'));
        await t.pump(const Duration(milliseconds: 900));
        final next = t.getSize(layers.first).width;
        expect(next, reduce ? equals(initial) : isNot(closeTo(initial, .1)));
        expect(t.getTopLeft(find.text('Title 1')), text);
        await t.pump(const Duration(milliseconds: 900));
        expect(t.getSize(layers.first).width, closeTo(initial, .01));
        await t.tap(toggle);
        await t.pump();
        await t.pump(const Duration(milliseconds: 130));
        checkFill();
        await h.settle();
        checkFill();
        expect(find.byType(RunningDot), findsNWidgets(3));
        await t.tap(toggle);
        await h.settle();
        checkFill();
        expect(find.byType(RunningDot), findsOneWidget);
      }, variant: variant);
    }
  }
}
