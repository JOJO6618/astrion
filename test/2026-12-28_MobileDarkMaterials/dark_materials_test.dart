import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/history_backdrop.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

LinearGradient gradientIn(WidgetTester t, Type type) => t
    .widgetList<DecoratedBox>(
      find.descendant(
        of: find.byType(type),
        matching: find.byType(DecoratedBox),
      ),
    )
    .map((box) => (box.decoration as BoxDecoration).gradient)
    .whereType<LinearGradient>()
    .single;

void main() {
  testWidgets('dark top and drawer blend into paper, including mid-drag', (
    t,
  ) async {
    final progress = AnimationController(vsync: t, value: .5);
    addTearDown(progress.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.dark),
        home: Stack(
          fit: StackFit.expand,
          children: [
            HistoryBackdrop(progress: progress, body: const SizedBox.expand()),
            const Mist(transition: true),
          ],
        ),
      ),
    );
    final top = gradientIn(t, Mist);
    expect(top.stops, [0, .35, .52, .74, .97, 1]);
    expect(top.colors.first.a, closeTo(.94, .001));
    expect(top.colors[3].a, closeTo(.94 * .35, .001));
    expect(top.colors.last.a, 0);
    final paper = t.element(find.byType(Mist)).paper;
    for (final value in [.5, 1.0, .25]) {
      progress.value = value;
      await t.pump();
      final veil = gradientIn(t, HistoryBackdrop);
      expect(veil.colors.first.a, closeTo(.75 * value, .001));
      expect(veil.colors.last.a, closeTo(.50 * value, .001));
      for (final color in veil.colors) {
        expect(
          Color.alphaBlend(color, paper).computeLuminance(),
          lessThanOrEqualTo(paper.computeLuminance()),
        );
      }
    }
  });

  for (final brightness in Brightness.values) {
    testWidgets('model panel controls and pinned groups in $brightness', (
      t,
    ) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(430, 932);
      addTearDown(t.view.reset);
      final scene = MenuScene()..current = Lane.agent;
      addTearDown(scene.dispose);
      await t.pumpWidget(
        MaterialApp(
          theme: phoneTheme(brightness),
          home: const Scaffold(body: Text('chat')),
        ),
      );
      final context = t.element(find.text('chat'));
      final result = showModelPicker(context, scene);
      await t.pumpAndSettle();
      final close = find.byType(SheetCloseButton);
      final circle = t.widget<DecoratedBox>(
        find.descendant(of: close, matching: find.byType(DecoratedBox)),
      );
      final fill = (circle.decoration as BoxDecoration).color!;
      final headers = t.widgetList<PinnedHeaderSliver>(
        find.byType(PinnedHeaderSliver),
      );
      expect(headers.length, 2);
      for (final header in headers) {
        final color = (header.child as ColoredBox).color;
        expect(color.a, 1);
        if (brightness == Brightness.dark) {
          expect(fill, Color.alphaBlend(context.wash, context.cell));
          expect(
            color.computeLuminance(),
            greaterThan(context.cell.computeLuminance()),
          );
          expect(color.computeLuminance(), lessThan(fill.computeLuminance()));
        } else {
          expect(fill, Colors.white);
          expect(color, context.paper);
          expect(context.topTint, isNull);
        }
      }
      await t.tap(close);
      await t.pumpAndSettle();
      expect(await result, isNull);
    });
  }
}
