import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

Future<BuildContext> _mount(WidgetTester t) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = const Size(402, 874);
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(
      theme: phoneTheme(
        Brightness.light,
      ).copyWith(platform: TargetPlatform.iOS),
      home: const Scaffold(body: Text('page')),
    ),
  );
  return t.element(find.text('page'));
}

final _surface = find.byType(PhoneSheetSurface, skipOffstage: false);

double _visible(WidgetTester t) {
  final rect = t.getRect(_surface);
  return (874 - rect.top) / (rect.height + 8);
}

Future<void> _open(WidgetTester t, BuildContext context) async {
  panel<void>(context, 'Title', (_) => const SizedBox(height: 308));
  await t.pump();
  expect(_visible(t), closeTo(0, .001));
}

void main() {
  for (final hz in [60, 120]) {
    testWidgets('entry advances continuously at $hz Hz without changing exit', (
      t,
    ) async {
      final context = await _mount(t);
      await _open(t, context);
      final tick = Duration(microseconds: (1000000 / hz).round());
      var previous = 0.0;
      for (var i = 0; i < hz ~/ 4; ++i) {
        await t.pump(tick);
        final next = _visible(t);
        if (i == 0) expect(next, inExclusiveRange(0, .025));
        expect(next, greaterThanOrEqualTo(previous));
        expect(next - previous, lessThan(6.5 / hz));
        previous = next;
      }
      expect(previous, closeTo(1, .002));
      await t.pumpAndSettle();
      final route =
          ModalRoute.of(t.element(_surface))! as ModalBottomSheetRoute;
      expect(route.createSimulation(forward: false), isNull);
      Navigator.pop(context);
      await t.pump();
      await t.pump(const Duration(milliseconds: 100));
      expect(_visible(t), closeTo(Easing.legacyDecelerate.transform(.5), .003));
      await t.pumpAndSettle();
      expect(_surface, findsNothing);
    });
  }

  testWidgets(
    'a slow first layout does not jump ahead or add a second animation',
    (t) async {
      final context = await _mount(t);
      await _open(t, context);
      final owner = t.element(_surface);
      var previous = 0.0;
      for (final gap in [
        105,
        28,
        17,
        33,
        33,
        17,
        17,
        16,
        17,
        17,
        34,
        16,
        17,
        17,
        17,
        17,
        17,
      ]) {
        await t.pump(Duration(milliseconds: gap));
        expect(t.element(_surface), same(owner));
        final visible = _visible(t);
        if (previous == 0) expect(visible, inExclusiveRange(0, .025));
        expect(visible - previous, inInclusiveRange(0, .14));
        previous = visible;
      }
      expect(previous, closeTo(1, .001));
      await t.fling(find.text('Title'), const Offset(0, 250), 1200);
      await t.pumpAndSettle();
      expect(_surface, findsNothing);
    },
  );

  testWidgets(
    'interrupting the entrance hands off to the ordinary reverse motion',
    (t) async {
      final context = await _mount(t);
      await _open(t, context);
      for (var i = 0; i < 7; i++) {
        await t.pump(const Duration(milliseconds: 16));
      }
      final y = _visible(t);
      expect(y, inExclusiveRange(.3, .6));
      Navigator.pop(context);
      await t.pump();
      expect(_visible(t), closeTo(y, .005));
      await t.pumpAndSettle();
      expect(_surface, findsNothing);
      await _open(t, context);
      await t.pump(const Duration(seconds: 1));
      expect(_visible(t), closeTo(1, .001));
    },
  );

  testWidgets(
    'outgoing composer keyboard never changes the resting model geometry',
    (t) async {
      final context = await _mount(t);
      final data = MenuScene()..current = Lane.agent;
      addTearDown(data.dispose);
      t.view.viewPadding = const FakeViewPadding(bottom: 34);
      t.view.viewInsets = const FakeViewPadding(bottom: 336);
      showModelPicker(context, data);
      await t.pump();
      final height = t.getSize(_surface).height;
      final rail = find.byKey(
        const ValueKey('model-effort-slider'),
        skipOffstage: false,
      );
      final first = t.element(rail);
      var previous = 0.0;
      for (final inset in [285, 240, 180, 113, 68, 32, 18, 8, 4, 0]) {
        t.view.viewInsets = FakeViewPadding(bottom: inset.toDouble());
        t.view.padding = FakeViewPadding(
          bottom: (34.0 - inset).clamp(0.0, 34.0),
        );
        await t.pump(const Duration(milliseconds: 33));
        expect(t.element(rail), same(first));
        expect(t.getSize(_surface).height, closeTo(height, .01));
        expect(_visible(t) - previous, inInclusiveRange(0, .14));
        previous = _visible(t);
      }
      await t.pumpAndSettle();
      expect(_visible(t), closeTo(1, .001));
    },
  );
}
