import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final lane in [Lane.chat, Lane.asta]) {
    for (final draft in ['', 'draft']) {
      testWidgets(
        'iOS $lane delayed keyboard with "$draft"',
        (t) async {
          final h = Harness(t);
          h.scene.current = lane;
          await h.mount(screen: const Size(430, 932));
          if (draft.isNotEmpty) {
            t.widget<TextField>(h.field).controller!.text = draft;
            await h.settle();
          }
          final bar = find.byType(Composer);
          double bottom() => t.getRect(bar).bottom;
          final rest = bottom();
          await t.tap(h.field);
          await t.pump();
          var fieldY = t.getTopLeft(h.field).dy;
          for (var i = 0; i < 8; i++) {
            await t.pump(const Duration(milliseconds: 16));
            expect(bottom(), closeTo(rest, .01));
            expect(t.getTopLeft(h.field).dy, lessThanOrEqualTo(fieldY + .01));
            fieldY = t.getTopLeft(h.field).dy;
          }
          for (final inset in [12, 49, 49, 106, 120, 170, 270, 340]) {
            final before = bottom();
            h.keyboard(inset.toDouble());
            await t.pump(const Duration(milliseconds: 16));
            expect(bottom(), lessThanOrEqualTo(before + .01));
            expect(t.getTopLeft(h.field).dy, lessThanOrEqualTo(fieldY + .01));
            fieldY = t.getTopLeft(h.field).dy;
          }
          await h.settle();
          expect(bottom(), closeTo(932 - 340 - 12.5, .01));
          FocusManager.instance.primaryFocus?.unfocus();
          for (final inset in [340, 270, 140, 82, 34, 0]) {
            final before = bottom();
            h.keyboard(inset.toDouble());
            await t.pump(const Duration(milliseconds: 32));
            expect(bottom(), greaterThanOrEqualTo(before - .01));
          }
          await h.settle();
          expect(bottom(), closeTo(rest, .01));
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }
}
