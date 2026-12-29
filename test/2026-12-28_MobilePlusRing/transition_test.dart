import 'package:astrion_mobile/ui/navigation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  withSurface('sample sending row without an immediate receipt', (t) async {
    final h = Harness(t);
    await h.mount();
    await t.enterText(h.field, 'hello');
    await h.settle();
    await t.tap(h.send);
    await t.pump();
    await t.pump();
    final row = find.byKey(const ValueKey('user:local'));
    for (int i=0; i<60; i++) {
      if (i==44) h.scene.accept();
      await t.pump(const Duration(milliseconds:16));
      if (i>=27 && i<=48) debugPrint('sending ${(i+1)*16}ms height=${t.getSize(row).height}');
    }
    await h.settle();
    expect(t.takeException(), isNull);
  });
  withSurface('measure drawer and section separately', (t) async {
    final h = Harness(t,source: MenuScene());
    await h.mount();
    await t.tap(find.byKey(const ValueKey('history')).last);
    await t.pump();
    final controller = t.widget<HistoryGlass>(find.byType(HistoryGlass)).controller;
    final section = find.byKey(const ValueKey('section:chats'));
    for (int i=0;i<12;i++) {
      await t.pump(const Duration(milliseconds:32));
      debugPrint('drawer ${(i+1)*32}ms t=${controller.value.toStringAsFixed(3)} x=${t.getTopLeft(section).dx.toStringAsFixed(1)}');
    }
    for (final action in ['fold','unfold']) {
      await t.tap(find.byKey(const ValueKey('heading:chats')));
      for (int i=0;i<8;i++) {
        await t.pump(const Duration(milliseconds:32));
        debugPrint('$action ${(i+1)*32}ms height=${t.getSize(section).height}');
      }
    }
    expect(t.takeException(), isNull);
  });
}
