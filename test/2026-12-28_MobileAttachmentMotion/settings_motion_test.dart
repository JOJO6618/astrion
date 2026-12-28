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

    for (var i = 0; i < 5; i++) {
      await t.pump(const Duration(milliseconds: 60));
      await checkFrame();
    }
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
