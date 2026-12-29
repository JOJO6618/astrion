import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer_edge.dart';
import 'package:astrion_mobile/ui/dock_glyph.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/reply_canvas.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

void main() {
  test(
    'composer backdrop follows both lower arcs and the flat bottom edge',
    () {
      const size = Size(402, 874);
      final geometry = ValueNotifier((44.0, 22.0));
      addTearDown(geometry.dispose);
      for (final bottom in [98.0, 347.0]) {
        final clip = ComposerEdge(geometry, bottom, 0);
        var count = 0;
        clip.addListener(() => count++);
        for (final height in [44.0, 82.0, 148.0]) {
          geometry.value = (height, 22.0);
          final edge = clip.getClip(size);
          final base = size.height - bottom;
          final top = base - height;
          expect(edge.contains(Offset(201, top + 1)), isTrue);
          for (final x in [45.0, 201.0, 357.0]) {
            expect(edge.contains(Offset(x, base - .5)), isTrue);
            expect(edge.contains(Offset(x, base + .5)), isFalse);
          }
          for (final x in [.5, 21.0, 381.0, 401.5]) {
            expect(edge.contains(Offset(x, base - 23)), isTrue);
            expect(edge.contains(Offset(x, base - 21)), isFalse);
          }
          // At x = 28 or 374 the 22 pt arc ends about 6.9 pt above the base.
          for (final x in [28.0, 374.0]) {
            expect(edge.contains(Offset(x, base - 8)), isTrue);
            expect(edge.contains(Offset(x, base - 6)), isFalse);
          }
          for (final strip in [32.0, 52.0]) {
            final blocked = ComposerEdge(geometry, bottom, strip).getClip(size);
            expect(blocked.contains(Offset(201, top - strip + 1)), isFalse);
            expect(blocked.contains(Offset(201, top - strip - 1)), isTrue);
            expect(blocked.contains(Offset(201, base - 1)), isTrue);
            expect(blocked.contains(Offset(28, base - 6)), isFalse);
          }
        }
        expect(count, greaterThanOrEqualTo(2));
      }
    },
  );

  for (final size in [const Size(402, 874), const Size(568, 320)]) {
    testWidgets('model, search and ordinary sheet share centers on $size', (
      t,
    ) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = size;
      addTearDown(t.view.reset);
      await t.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.light),
          home: const Scaffold(body: Text('surface')),
        ),
      );
      final ctx = t.element(find.text('surface'));
      final scene = MenuScene()..current = Lane.agent;
      addTearDown(scene.dispose);
      void centers({bool search = false}) {
        final sheet = t.getRect(find.byType(PhoneSheetSurface));
        final close = t.getRect(find.byType(SheetCloseButton));
        expect(close.size, const Size.square(44));
        expect(close.center.dx, closeTo(sheet.right - 44, .01));
        expect(close.center.dy, closeTo(sheet.top + 44, .01));
        final handle = t.getCenter(find.byType(SheetHandle));
        expect(handle.dx, closeTo(sheet.center.dx, .01));
        expect(handle.dy, closeTo(sheet.top + 11, .01));
        if (search) {
          final field = find
              .ancestor(
                of: find.byType(TextField),
                matching: find.byWidgetPredicate(
                  (w) =>
                      w is DecoratedBox &&
                      w.decoration is BoxDecoration &&
                      (w.decoration as BoxDecoration).borderRadius ==
                          BorderRadius.circular(22),
                ),
              )
              .first;
          final rect = t.getRect(field);
          expect(rect.left, closeTo(sheet.left + 22, .01));
          expect(rect.top, closeTo(sheet.top + 22, .01));
          expect(rect.height, 44);
        }
      }

      final result = showModelPicker(ctx, scene);
      await t.pumpAndSettle();
      centers(search: true);
      await t.enterText(find.byType(TextField), 'Astra');
      await t.pumpAndSettle();
      centers(search: true);
      await t.tap(find.byType(SheetCloseButton));
      await t.pumpAndSettle();
      await result;
      final ordinary = panel<void>(
        ctx,
        'Activity',
        (context) => const SizedBox(height: 56),
      );
      await t.pumpAndSettle();
      centers();
      await t.tap(find.byType(SheetCloseButton));
      await t.pumpAndSettle();
      await ordinary;
    });
  }

  testWidgets(
    'moving lens uses one center, stationary samples beyond its rim, and fixed hit targets',
    (t) async {
      final choices = <TabPage>[];
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Center(
              child: Dock(
                pages: const [TabPage.home, TabPage.asta, TabPage.more],
                active: TabPage.home,
                choose: choices.add,
                pin: (_) {},
                waiting: true,
              ),
            ),
          ),
        ),
      );
      await t.pumpAndSettle();
      final glyphs = find.byType(DockGlyph);
      expect(glyphs, findsNWidgets(3));
      final area = find.byKey(const ValueKey('tab-home'));
      final origin = t.getCenter(area);
      final resting = t.widget<DockGlyph>(glyphs.first).lens;
      expect(dockSample(const Offset(7, 6), resting), const Offset(7, 6));
      expect(
        find.descendant(of: area, matching: find.byType(WebIcon)),
        findsOneWidget,
      );
      final drag = await t.startGesture(origin);
      await drag.moveBy(const Offset(23, 0));
      await t.pump();
      await drag.moveBy(const Offset(13, 0));
      await t.pump();
      final a = t.widget<DockGlyph>(glyphs.first).lens;
      final b = t.widget<DockGlyph>(glyphs.at(1)).lens;
      expect(a.center.dx, closeTo(36, .01));
      expect(a.center.dx - b.center.dx, closeTo(81, .01));
      expect(dockSample(const Offset(-8, 0), a), const Offset(-8, 0));
      expect(dockSample(const Offset(8, 0), a).dx, greaterThan(8));
      expect(t.getCenter(area), origin);
      await drag.moveBy(const Offset(55, 0));
      await drag.up();
      await t.pumpAndSettle();
      expect(choices, [TabPage.asta]);
      expect(
        find.descendant(of: area, matching: find.byType(WebIcon)),
        findsOneWidget,
      );
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  testWidgets(
    'draft UI appears immediately, fixed interactive HTML waits for closure',
    (t) async {
      Future<void> show(String text) => t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ListView(children: [RichReply(text, streaming: true)]),
          ),
        ),
      );
      await show('<show_ui js="on"><b>draft');
      expect(find.byType(WaitPulse), findsNothing);
      final state = t.state(find.byType(ReplyCanvas));
      await show('<show_ui js="on"><b>draft</b></show_ui>');
      await show('<show_ui js="on"><b>draft</b></show_ui>tail');
      expect(t.state(find.byType(ReplyCanvas)), same(state));
      await show('<show_html ratio="16:9" js="on"><b>draft');
      expect(find.byType(WaitPulse), findsOneWidget);
      await show('<show_html ratio="16:9" js="on"><b>draft</b></show_html>');
      expect(find.byType(WaitPulse), findsNothing);
      await show('<show_html ratio="16:9" js="off"><b>draft');
      expect(find.byType(WaitPulse), findsNothing);
    },
  );
}
