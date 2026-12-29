import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart' show CupertinoSwitch;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileSettings/settings_test.dart' show Fixture, open;

void main() {
  testWidgets('scrolling reuses labels and leaves rows interactive', (t) async {
    FlutterSecureStorage.setMockInitialValues({});
    await open(t, Fixture());
    final sheet = find.byType(PhoneSheetSurface);
    final label = find.text('Task notifications');
    final position = Scrollable.of(t.element(label)).position;
    final labels = find
        .descendant(of: sheet, matching: find.byType(RichText))
        .evaluate()
        .map((e) => e.renderObject)
        .toSet();
    expect(labels.length, greaterThan(20));
    final top = t.getTopLeft(label).dy;
    var paints = 0;
    final previous = debugOnProfilePaint;
    try {
      debugOnProfilePaint = (child) {
        if (labels.contains(child)) paints++;
      };
      for (final offset in [15.0, 45.0, position.maxScrollExtent, 0.0]) {
        position.jumpTo(offset);
        await t.pump();
        expect(t.getTopLeft(label).dy, closeTo(top - offset, .01));
      }
    } finally {
      debugOnProfilePaint = previous;
    }
    expect(paints, 0);
    final toggle = find.byType(CupertinoSwitch).hitTestable().first;
    final before = t.widget<CupertinoSwitch>(toggle).value;
    await t.tap(toggle);
    await t.pumpAndSettle();
    expect(t.widget<CupertinoSwitch>(toggle).value, !before);
    await t.tap(find.byType(SheetCloseButton));
    await t.pumpAndSettle();
    expect(sheet, findsNothing);
  });
}
