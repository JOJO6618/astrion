import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileSettings/settings_test.dart' show Fixture, open;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('pages, headings and lists share one edge in both directions', (
    t,
  ) async {
    await open(t, Fixture());
    final panel = t.getRect(find.byType(PhoneSheetSurface));
    final close = t.getRect(find.byType(SheetCloseButton));
    final entry = find.text('Personalization');
    await t.ensureVisible(entry);
    await t.pumpAndSettle();
    final oldLabel = t.getCenter(entry);
    final body = find.byKey(const ValueKey('settings-body'));
    await t.tap(entry);
    await t.pump();
    Future<void> checkFrame() async {
      final left = t.getRect(body.first);
      final right = t.getRect(body.last);
      expect(left.left, lessThan(panel.left));
      expect(left.right, closeTo(right.left, .01));
      expect(right.left, greaterThan(panel.left));
      expect(
        t.getCenter(find.text('Settings')).dx,
        closeTo(left.center.dx, .01),
      );
      expect(t.getCenter(entry.last).dx, closeTo(right.center.dx, .01));
      expect(
        t.getCenter(entry.first).dx - oldLabel.dx,
        closeTo(left.left - panel.left, .01),
      );
      expect(t.getRect(find.byType(SheetCloseButton)), close);
      expect(ModalRoute.of(t.element(body.last))!.barrierColor, isNull);
    }

    final route = ModalRoute.of(t.element(body.last))!;
    expect(route.transitionDuration, const Duration(milliseconds: 280));
    expect(route.reverseTransitionDuration, route.transitionDuration);
    for (var i = 0; i < 6; i++) {
      await t.pump(const Duration(milliseconds: 40));
      await checkFrame();
    }
    await t.pump(const Duration(milliseconds: 40));
    expect(t.getTopLeft(body.last).dx, closeTo(panel.left, .01));
    await t.pumpAndSettle();

    // Exercise the actual back button independently of the edge gesture.
    await t.tap(find.byWidgetPredicate((w) => w is Tap && w.label == 'Back'));
    await t.pump();
    await t.pump(const Duration(milliseconds: 140));
    await checkFrame();
    expect(route.animation!.value, closeTo(.5, .01));
    await t.pump(const Duration(milliseconds: 140));
    // Verify the visible position at 280 ms, before route disposal.
    expect(t.getTopLeft(body.first).dx, closeTo(panel.left, .01));
    expect(t.getCenter(entry.first).dx, closeTo(oldLabel.dx, .01));
    await t.pumpAndSettle();
    expect(body, findsOneWidget);
    expect(t.getCenter(entry), oldLabel);

    await t.tap(entry);
    await t.pumpAndSettle();
    final drag = await t.startGesture(Offset(panel.left + 2, panel.center.dy));
    await drag.moveBy(const Offset(40, 0));
    await t.pump();
    await drag.moveBy(const Offset(125, 0));
    await t.pump();
    await checkFrame();
    await drag.moveBy(const Offset(110, 0));
    await t.pump();
    await checkFrame();
    await drag.up();
    await t.pumpAndSettle();
    expect(find.text('Settings'), findsOneWidget);
  });
}
