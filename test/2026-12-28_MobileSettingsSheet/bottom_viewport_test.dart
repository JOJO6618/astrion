import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileSettings/settings_test.dart'
    show Fixture, open, tap;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final inset in [34.0, 0.0]) {
    testWidgets('settings uses the whole sheet with bottom inset $inset', (
      t,
    ) async {
      await open(t, Fixture());
      addTearDown(t.view.resetPadding);
      addTearDown(t.view.resetViewPadding);
      t.view.viewPadding = FakeViewPadding(bottom: inset);
      t.view.padding = FakeViewPadding(bottom: inset);
      await t.pumpAndSettle();
      final panel = find.byType(PhoneSheetSurface);
      final bottom = t.getBottomLeft(panel).dy;
      expect(bottom, closeTo(680 - 8, .01));

      void fillsPanel(Finder list) {
        expect(t.getBottomLeft(list).dy, closeTo(bottom, .01));
        expect(
          t.getBottomLeft(find.byKey(const ValueKey('settings-body'))).dy,
          closeTo(bottom, .01),
        );
      }

      fillsPanel(find.byType(SingleChildScrollView));
      final entry = find.text('Personalization');
      final scroll = Scrollable.of(t.element(entry)).position;
      scroll.jumpTo(scroll.pixels + t.getCenter(entry).dy - (bottom - 16));
      await t.pumpAndSettle();
      expect(t.getCenter(entry).dy, closeTo(bottom - 16, .01));
      expect(entry.hitTestable(), findsOneWidget);
      scroll.jumpTo(scroll.maxScrollExtent);
      await t.pumpAndSettle();
      final footer = find.textContaining('Astrion Remote   ');
      expect(bottom - t.getBottomLeft(footer).dy, closeTo(8 + inset, .01));

      await tap(t, 'Personalization');
      fillsPanel(find.byType(ListView));
      await tap(t, 'My name');
      fillsPanel(find.byType(ListView));
      await t.tap(find.byType(SheetCloseButton));
      await t.pumpAndSettle();
      expect(panel, findsNothing);
    });
  }
}
