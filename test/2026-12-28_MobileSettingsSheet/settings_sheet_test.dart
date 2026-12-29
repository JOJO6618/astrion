import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileSettings/settings_test.dart'
    show Fixture, open, tap;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  final panel = find.byType(PhoneSheetSurface);
  final close = find.byType(SheetCloseButton);
  final handle = find.byType(SheetHandle);

  testWidgets(
    'one sheet, stable close target and scroll, edge and system back',
    (t) async {
      await open(t, Fixture());
      final bounds = t.getRect(panel);
      final button = t.getRect(close);
      expect(bounds.height, closeTo(680 * .89, .01));
      expect(bounds.left, 8);
      expect(bounds.right - button.right, 22);
      expect(button.top - bounds.top, 22);
      final entry = find.text('Personalization');
      await t.ensureVisible(entry);
      await t.pumpAndSettle();
      final before = t.getCenter(entry);
      await t.tap(entry);
      await t.pump(const Duration(milliseconds: 75));
      expect(t.getRect(close), button);
      await t.pumpAndSettle();
      expect(panel, findsOneWidget);
      expect(t.getRect(panel), bounds);
      expect(find.text('My name'), findsOneWidget);
      final swipe = await t.startGesture(
        Offset(bounds.left + 2, bounds.center.dy),
      );
      await swipe.moveBy(const Offset(45, 0));
      await t.pump();
      await swipe.moveBy(const Offset(230, 0));
      await t.pump();
      expect(t.getRect(close), button);
      await swipe.up();
      await t.pumpAndSettle();
      expect(find.text('Settings'), findsOneWidget);
      expect(t.getCenter(entry), before);
      await tap(t, 'Personalization');
      await t.binding.handlePopRoute();
      await t.pumpAndSettle();
      expect(find.text('Settings'), findsOneWidget);
      await t.binding.handlePopRoute();
      await t.pumpAndSettle();
      expect(panel, findsNothing);
    },
  );

  for (final way in ['close', 'scrim', 'drag']) {
    testWidgets('whole panel dismisses from a nested page by $way', (t) async {
      await open(t, Fixture());
      await tap(t, 'Providers');
      if (way == 'close') await t.tap(close);
      if (way == 'scrim') await t.tapAt(const Offset(170, 25));
      if (way == 'drag') {
        await t.dragFrom(t.getCenter(handle), const Offset(0, 420));
      }
      await t.pumpAndSettle();
      expect(panel, findsNothing);
      expect(find.text('open'), findsOneWidget);
    });
  }

  testWidgets('dirty editor guards all exits and still returns typed results', (
    t,
  ) async {
    final remote = Fixture();
    await open(t, remote);
    await tap(t, 'Personalization');
    await tap(t, 'My name');
    final field = find.byType(TextField);
    await t.enterText(field, 'Draft');
    await t.pumpAndSettle();
    for (final leave in <Future<void> Function()>[
      () => t.tap(close),
      () => t.tapAt(const Offset(170, 25)),
      () => t.dragFrom(t.getCenter(handle), const Offset(0, 420)),
      () => t.dragFrom(t.getCenter(close), const Offset(0, 420)),
      () => t.dragFrom(const Offset(3, 200), const Offset(0, 420)),
      () => t.binding.handlePopRoute(),
    ]) {
      await leave();
      await t.pumpAndSettle();
      expect(find.text('Discard changes?'), findsOneWidget);
      await tap(t, 'Cancel');
      expect(t.widget<TextField>(field).controller!.text, 'Draft');
      expect(remote.writes, isEmpty);
    }
    await tap(t, 'Save');
    expect(remote.writes.single.$3, {'user_name': 'Draft'});
    expect(find.text('Personalization'), findsOneWidget);
    await t.pump(const Duration(seconds: 4));
    await t.tap(close);
    await t.pumpAndSettle();
    expect(panel, findsNothing);
  });

  testWidgets('confirmed discard leaves the editor without writing', (t) async {
    final remote = Fixture();
    await open(t, remote);
    await tap(t, 'Personalization');
    await tap(t, 'My name');
    await t.enterText(find.byType(TextField), 'Never saved');
    await t.pumpAndSettle();
    await t.tap(find.byWidgetPredicate((w) => w is Tap && w.label == 'Back'));
    await t.pumpAndSettle();
    await tap(t, 'Discard');
    expect(find.text('Personalization'), findsOneWidget);
    expect(find.text('Sample'), findsOneWidget);
    expect(remote.writes, isEmpty);
    await t.dragFrom(t.getCenter(handle), const Offset(0, 420));
    await t.pumpAndSettle();
    expect(panel, findsNothing);
  });

  testWidgets('landscape keyboard keeps the editor accessible', (t) async {
    await open(t, Fixture());
    await tap(t, 'Personalization');
    await tap(t, 'My name');
    await t.enterText(find.byType(TextField), 'Edited');
    t.view.physicalSize = const Size(568, 320);
    addTearDown(t.view.resetViewInsets);
    t.view.viewInsets = const FakeViewPadding(bottom: 220);
    await t.pumpAndSettle();
    expect(t.takeException(), isNull);
    expect(
      t.widget<TextField>(find.byType(TextField)).controller!.text,
      'Edited',
    );
    expect(t.getBottomLeft(close).dy, lessThan(100));
    t.view.resetViewInsets();
    await t.pumpAndSettle();
    await t.tap(close);
    await t.pumpAndSettle();
    await tap(t, 'Discard');
    expect(panel, findsNothing);
  });

  testWidgets('direct provider entry has its own sheet root', (t) async {
    final c = Conversations(Fixture());
    addTearDown(c.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.dark),
        home: const Scaffold(body: Text('chat')),
      ),
    );
    final result = providerSettings(t.element(find.text('chat')), c);
    await t.pumpAndSettle();
    expect(panel, findsOneWidget);
    expect(find.text('Providers'), findsOneWidget);
    expect(
      find.byWidgetPredicate((w) => w is Tap && w.label == 'Back'),
      findsNothing,
    );
    await t.tap(close);
    await t.pumpAndSettle();
    await result;
    expect(panel, findsNothing);
  });
}
