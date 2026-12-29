import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

void main() {
  for (final draft in ['', '保留这一行草稿']) {
    withSurface(
      'keyboard handoff preserves composer, draft and real search insets (${draft.length})',
      (t) async {
        final scene = MenuScene()..current = Lane.agent;
        final h = Harness(t, source: scene);
        await h.mount();
        final field = h.field;
        final composer = find.byType(Composer);
        await t.tap(field);
        if (draft.isNotEmpty) await t.enterText(field, draft);
        h.keyboard(336);
        await h.settle();
        final original = t.state(composer);
        final label = find.descendant(
          of: composer,
          matching: find.text('6.3 Astra'),
        );
        await t.tap(label);
        await t.pump();
        final surface = find.byType(PhoneSheetSurface, skipOffstage: false);
        final initial = t.getSize(surface).height;
        for (final inset in [315, 280, 205, 143, 76, 25, 0]) {
          h.keyboard(inset.toDouble());
          await t.pump(const Duration(milliseconds: 17));
          expect(t.state(composer), same(original));
          expect(t.widget<Composer>(composer).settleLayout, isTrue);
          expect(MediaQuery.viewInsetsOf(t.element(field)).bottom, 0);
          expect(t.getSize(surface).height, closeTo(initial, .01));
        }
        await t.pumpAndSettle();
        final search = find.descendant(
          of: surface,
          matching: find.byType(TextField),
        );
        await t.tap(search);
        h.keyboard(320);
        await t.pumpAndSettle();
        expect(MediaQuery.viewInsetsOf(t.element(search)).bottom, 320);
        expect(
          t.getBottomLeft(surface).dy,
          lessThanOrEqualTo(t.view.physicalSize.height - 320),
        );
        h.keyboard(0);
        await t.tap(find.byType(SheetCloseButton));
        await t.pumpAndSettle();
        expect(t.state(composer), same(original));
        expect(t.widget<Composer>(composer).settleLayout, isFalse);
        expect(t.widget<TextField>(field).controller!.text, draft);
        expect(scene.draft, draft);
        await t.tap(field);
        h.keyboard(290);
        await h.settle();
        expect(MediaQuery.viewInsetsOf(t.element(field)).bottom, 290);
        expect(
          t.getBottomLeft(field).dy,
          lessThan(t.view.physicalSize.height - 290),
        );
      },
    );
  }
}
