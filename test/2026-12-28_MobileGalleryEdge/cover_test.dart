import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' show press;
import '../2026-12-28_MobileAttachmentMotion/flight_test.dart'
    show Album, mount;

void main() {
  for (final exit in ['back', 'system', 'outside', 'pop']) {
    testWidgets('only covered glass pauses, restores on first frame of $exit', (
      t,
    ) async {
      final scene = await mount(t, Album());
      final glass = find.byKey(scene.cover.glassKey);
      final initial = t.getRect(glass);
      final element = t.element(glass);
      expect(t.widget<Glass>(glass).suspendNative, isFalse);
      await t.tap(find.text('Photos'));
      await t.pump();
      await t.pump(const Duration(milliseconds: 30));
      expect(scene.cover.value, isFalse);
      await t.pumpAndSettle();
      expect(t.widget<Glass>(glass).suspendNative, isTrue);
      expect(t.getRect(glass), initial);
      expect(
        t.widgetList<Glass>(find.byType(Glass)).where((g) => g.suspendNative),
        hasLength(1),
      );
      switch (exit) {
        case 'back':
          await t.tap(find.byIcon(CupertinoIcons.chevron_left));
        case 'system':
          await t.binding.handlePopRoute();
        case 'outside':
          await t.tapAt(const Offset(120, 90));
        case 'pop':
          Navigator.of(scene.context).pop();
      }
      await t.pump();
      expect(t.widget<Glass>(glass).suspendNative, isFalse);
      await t.pumpAndSettle();
      expect(t.element(glass), same(element));
      expect(scene.cover.value, isFalse);
      expect(scene.files, isEmpty);
    });
  }

  testWidgets('an interrupted expansion never leaves glass hidden', (t) async {
    final scene = await mount(t, Album());
    await t.tap(find.text('Photos'));
    await t.pump();
    await t.pump(const Duration(milliseconds: 95));
    await t.binding.handlePopRoute();
    await t.pumpAndSettle();
    expect(scene.cover.value, isFalse);
    await press(t, find.text('Photos'));
    expect(scene.cover.value, isTrue);
    await t.pumpWidget(const SizedBox.shrink());
    await t.pump();
    expect(t.takeException(), isNull);
  });

  testWidgets('resize checks real coverage and preserves the same draft', (
    t,
  ) async {
    final scene = await mount(t, Album());
    scene.editor.text = 'draft';
    await press(t, find.text('Photos'));
    expect(scene.cover.value, isTrue);
    t.view.physicalSize = const Size(844, 390);
    await t.pumpAndSettle();
    expect(scene.cover.value, isFalse);
    t.view.physicalSize = const Size(390, 844);
    await t.pumpAndSettle();
    expect(scene.cover.value, isTrue);
    await t.binding.handlePopRoute();
    await t.pumpAndSettle();
    expect(scene.cover.value, isFalse);
    expect(scene.editor.text, 'draft');
  });
}
