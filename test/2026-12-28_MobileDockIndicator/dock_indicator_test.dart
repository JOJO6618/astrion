import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;

Finder keyed(String name) => find.byKey(ValueKey(name));

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  final ios = TargetPlatformVariant.only(TargetPlatform.iOS);
  const phone = Size(430, 932);

  for (final bottom in [34.0, 21.0, 0.0]) {
    testWidgets('iOS dock and composer with bottom inset $bottom', (t) async {
      final h = Harness(t);
      await h.mount(screen: phone);
      final padding = FakeViewPadding(top: 54, bottom: bottom);
      t.view.viewPadding = padding;
      t.view.padding = padding;
      await h.settle();

      void checkGeometry() {
        final field = t.getRect(find.byType(Composer));
        final dock = t.getRect(find.byType(Dock));
        expect(phone.height - field.bottom, closeTo(82, .01));
        expect(dock.height, 54);
        for (final tab in ['home', 'asta', 'more']) {
          expect(
            t.getCenter(keyed('tab-$tab')).dy,
            closeTo(dock.center.dy, .01),
          );
        }
        if (bottom == 0) {
          expect(phone.height - dock.bottom, closeTo(12, .01));
          expect(dock.top - field.bottom, closeTo(16, .01));
          return;
        }
        // Physical Home indicator is outside Flutter. Use the same assumed
        // upper edge as the design, with the iOS 26 resting lens size.
        final barTop = phone.height - 13;
        final above = dock.center.dy - 41 / 2 - field.bottom;
        final below = barTop - dock.center.dy - 41 / 2;
        expect(above, closeTo(14, .01));
        expect(below, closeTo(above, .01));
      }

      checkGeometry();
      await t.tap(keyed('tab-more'));
      await h.settle();
      checkGeometry();
    }, variant: ios);
  }

  testWidgets('keyboard frames preserve the original composer trajectory', (
    t,
  ) async {
    final h = Harness(t);
    await h.mount(screen: phone);
    final dock = t.element(find.byType(Dock));
    final composer = find.byType(Composer);
    await t.tap(h.field);
    await t.pump();
    for (final inset in [64.0, 190.0, 302.0, 340.0]) {
      h.keyboard(inset);
      await t.pump(const Duration(milliseconds: 42));
      final amount = t.getSize(keyed('persistent-dock')).height / 54;
      final expected = inset + 12.5 + (12 - 12.5) * amount + 70 * amount;
      expect(phone.height - t.getRect(composer).bottom, closeTo(expected, .01));
    }
    await h.settle();
    expect(phone.height - t.getRect(composer).bottom, closeTo(352.5, .01));
    FocusManager.instance.primaryFocus?.unfocus();
    h.keyboard(0);
    await h.settle();
    expect(t.element(find.byType(Dock)), same(dock));
    expect(phone.height - t.getRect(composer).bottom, closeTo(82, .01));
    expect(
      phone.height - t.getCenter(find.byType(Dock)).dy,
      closeTo(47.5, .01),
    );
  }, variant: ios);

  testWidgets(
    'Android keeps its original bottom inset and row spacing',
    (t) async {
      final h = Harness(t);
      await h.mount(screen: phone);
      final dock = t.getRect(find.byType(Dock));
      expect(phone.height - dock.bottom, closeTo(18, .01));
      expect(
        dock.top - t.getRect(find.byType(Composer)).bottom,
        closeTo(0, .01),
      );
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );
}
