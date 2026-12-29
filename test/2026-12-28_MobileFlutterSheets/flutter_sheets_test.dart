import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

Future<BuildContext> _mount(
  WidgetTester tester, {
  Size size = const Size(402, 874),
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: phoneTheme(
        Brightness.light,
      ).copyWith(platform: TargetPlatform.iOS),
      home: const Scaffold(body: Text('conversation')),
    ),
  );
  return tester.element(find.text('conversation'));
}

final _surface = find.byType(PhoneSheetSurface);
final _rail = find.byKey(const ValueKey('model-effort-slider'));

void _checkLayers() {
  expect(find.byType(IosSurface, skipOffstage: false), findsNothing);
  expect(find.byType(UiKitView, skipOffstage: false), findsNothing);
  expect(find.byType(Glass, skipOffstage: false), findsNothing);
}

void main() {
  testWidgets(
    'a short landscape viewport can dismiss a long list without overflowing',
    (t) async {
      final context = await _mount(t, size: const Size(568, 320));
      t.view.padding = const FakeViewPadding(bottom: 21);
      final result = panel<void>(
        context,
        'Activity',
        (sheet) => ListView.builder(
          itemCount: 15,
          itemExtent: 46,
          itemBuilder: (context, i) => Text('Task $i'),
        ),
        expandable: true,
      );
      await t.pumpAndSettle();
      await t.fling(find.byType(ListView), const Offset(0, 200), 900);
      await t.pumpAndSettle();
      expect(t.takeException(), isNull);
      expect(_surface, findsNothing);
      await result;
    },
  );

  testWidgets('a long panel expands, scrolls and returns the selected item', (
    t,
  ) async {
    final context = await _mount(t);
    final choice = panel<int>(
      context,
      'Workspaces',
      (sheet) => ListView.builder(
        shrinkWrap: true,
        itemCount: 50,
        itemExtent: 60,
        itemBuilder: (context, i) => TextButton(
          onPressed: () => Navigator.pop(sheet, i),
          child: Text('project $i'),
        ),
      ),
      expandable: true,
    );
    await t.pumpAndSettle();
    _checkLayers();
    final start = t.getSize(_surface).height;
    expect(start, closeTo((874 - 8) * .455, 1));
    await t.drag(find.byType(ListView), const Offset(0, -490));
    await t.pumpAndSettle();
    expect(t.getSize(_surface).height, greaterThan(start + 300));
    await t.drag(find.byType(ListView), const Offset(0, -320));
    await t.pumpAndSettle();
    expect(find.text('project 0').hitTestable(), findsNothing);
    expect(find.text('Workspaces').hitTestable(), findsOneWidget);
    await t.tap(find.text('project 10').hitTestable());
    await t.pumpAndSettle();
    expect(await choice, 10);
    expect(_surface, findsNothing);
  });

  testWidgets(
    'model pull gestures are independent of resizing and closing the sheet',
    (t) async {
      final context = await _mount(t);
      final data = MenuScene()..current = Lane.agent;
      addTearDown(data.dispose);
      final result = showModelPicker(context, data);
      await t.pumpAndSettle();
      final initial = t.getSize(_surface).height;
      final handle = find.byType(SheetHandle);
      final effort = data.effort;
      await t.drag(_rail, const Offset(0, 76));
      await t.pumpAndSettle();
      expect(data.swarm, isTrue);
      expect(data.effort, effort);
      expect(t.getSize(_surface).height, initial);
      await t.drag(handle, const Offset(0, -250));
      await t.pumpAndSettle();
      expect(t.getSize(_surface).height, greaterThan(initial));
      expect(data.swarm, isTrue);
      _checkLayers();
      await t.fling(handle, const Offset(0, 630), 1450);
      await t.pumpAndSettle();
      expect(_surface, findsNothing);
      expect(await result, isNull);
    },
  );

  testWidgets(
    'a slow continuous drag keeps the same handle on a short screen',
    (t) async {
      final context = await _mount(t, size: const Size(320, 568));
      final data = MenuScene()..current = Lane.agent;
      addTearDown(data.dispose);
      final result = showModelPicker(context, data);
      await t.pumpAndSettle();
      final handle = find.byType(SheetHandle);
      final initialHandle = t.element(handle);
      final drag = await t.startGesture(t.getCenter(handle));
      for (var i = 0; i < 20 && _surface.evaluate().isNotEmpty; i++) {
        await drag.moveBy(const Offset(0, 12));
        await t.pump(const Duration(milliseconds: 24));
        if (handle.evaluate().isNotEmpty)
          expect(t.element(handle), same(initialHandle));
      }
      await drag.up();
      await t.pumpAndSettle();
      expect(_surface, findsNothing);
      expect(await result, isNull);
    },
  );

  testWidgets(
    'narrow model picker keeps the selected effort through search and IME',
    (t) async {
      final context = await _mount(t, size: const Size(320, 568));
      final data = MenuScene()..current = Lane.agent;
      addTearDown(data.dispose);
      final result = showModelPicker(context, data);
      await t.pumpAndSettle();
      await t.tap(find.text('Low'));
      await t.pumpAndSettle();
      expect(data.effort, 'low');
      await t.enterText(find.byType(TextField), 'Astra');
      t.view.viewInsets = const FakeViewPadding(bottom: 276);
      await t.pumpAndSettle();
      expect(_rail, findsNothing);
      expect(find.byType(TextField).hitTestable(), findsOneWidget);
      await t.enterText(find.byType(TextField), '');
      t.view.resetViewInsets();
      await t.pumpAndSettle();
      expect(_rail, findsOneWidget);
      expect(data.effort, 'low');
      _checkLayers();
      await t.tap(find.byType(SheetCloseButton));
      await t.pumpAndSettle();
      expect(await result, isNull);
    },
  );
}
