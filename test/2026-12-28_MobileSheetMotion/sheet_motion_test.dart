import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import 'package:astrion_mobile/data/conversations.dart';

class _Observer extends NavigatorObserver {
  ModalBottomSheetRoute<dynamic>? current;
  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (route is ModalBottomSheetRoute) current = route;
  }
}

Future<BuildContext> mount(
  WidgetTester t,
  _Observer observer, {
  bool reduced = false,
}) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = const Size(402, 874);
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(
      navigatorObservers: [observer],
      theme: phoneTheme(
        Brightness.light,
      ).copyWith(platform: TargetPlatform.iOS),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
        child: child!,
      ),
      home: const Scaffold(body: Text('open')),
    ),
  );
  return t.element(find.text('open'));
}

void checkFlutterSheet() {
  final sheet = find.byType(PhoneSheetSurface, skipOffstage: false);
  expect(sheet, findsOneWidget);
  for (final type in [Glass, IosSurface, UiKitView]) {
    expect(
      find.descendant(
        of: sheet,
        matching: find.byType(type, skipOffstage: false),
        skipOffstage: false,
      ),
      findsNothing,
    );
  }
  expect(find.byType(SheetCloseButton, skipOffstage: false), findsOneWidget);
}

void main() {
  testWidgets(
    'iOS panels use the source route and slide without rebuilding their contents',
    (t) async {
      final observer = _Observer();
      final context = await mount(t, observer);
      var builds = 0;
      final result = panel<String>(context, 'Options', (c) {
        builds++;
        return SizedBox(
          height: 200,
          child: Center(
            child: TextButton(
              onPressed: () => Navigator.pop(c, 'ok'),
              child: const Text('choose'),
            ),
          ),
        );
      });
      await t.pump();
      final item = find.text('choose', skipOffstage: false);
      final owner = t.element(item);
      final animation = observer.current!.animation!;
      expect(animation.value, 0);
      expect(observer.current, isA<ModalBottomSheetRoute<String>>());
      expect(observer.current!.transitionAnimationController, isNull);
      expect(observer.current!.willDisposeAnimationController, isTrue);
      expect(
        find.byType(PhoneSheetHeader, skipOffstage: false),
        findsOneWidget,
      );
      await t.pump(const Duration(milliseconds: 60));
      expect(animation.value, greaterThan(0));
      final before = builds;
      await t.pump(const Duration(milliseconds: 40));
      final y = t.getCenter(item).dy;
      await t.pump(const Duration(milliseconds: 80));
      expect(t.getCenter(item).dy, lessThan(y));
      expect(builds, before);
      expect(animation.isCompleted, isFalse);
      checkFlutterSheet();
      await t.pumpAndSettle();
      expect(t.element(item), same(owner));
      checkFlutterSheet();
      await t.tap(item);
      await t.pumpAndSettle();
      expect(await result, 'ok');
      expect(find.byType(PhoneSheetSurface), findsNothing);
    },
  );

  testWidgets(
    'immediate cancel, drag close and reopening do not leave a ticker or barrier',
    (t) async {
      final observer = _Observer();
      final context = await mount(t, observer);
      Future<void> open() =>
          panel<void>(context, 'Options', (_) => const SizedBox(height: 200));
      final first = open();
      observer.navigator!.pop();
      await t.pumpAndSettle();
      await first;
      final next = open();
      await t.pumpAndSettle();
      await t.fling(find.text('Options'), const Offset(0, 300), 1300);
      await t.pumpAndSettle();
      await next;
      expect(find.byType(PhoneSheetSurface), findsNothing);
      expect(observer.navigator!.canPop(), isFalse);
    },
  );

  testWidgets(
    'removing the navigator while a sheet enters releases the ticker',
    (t) async {
      final observer = _Observer();
      final context = await mount(t, observer);
      panel<void>(context, 'Options', (_) => const SizedBox(height: 200));
      await t.pump();
      await t.pump(const Duration(milliseconds: 30));
      await t.pumpWidget(const SizedBox.shrink());
      await t.pump();
      expect(t.takeException(), isNull);
    },
  );

  testWidgets(
    'model controls remain on the first frame and survive the keyboard dismissal',
    (t) async {
      final observer = _Observer();
      final context = await mount(t, observer);
      final scene = MenuScene()..current = Lane.agent;
      addTearDown(scene.dispose);
      final result = showModelPicker(context, scene);
      await t.pump();
      final rail = find.byKey(
        const ValueKey('model-effort-slider'),
        skipOffstage: false,
      );
      final element = t.element(rail);
      expect(
        find.byKey(const ValueKey('default-reasoning'), skipOffstage: false),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('chatgpt-fast'), skipOffstage: false),
        findsOneWidget,
      );
      expect(observer.current!.enableDrag, isFalse);
      expect(observer.current, isA<ModalBottomSheetRoute<bool>>());
      expect(observer.current!.transitionAnimationController, isNull);
      expect(observer.current!.willDisposeAnimationController, isTrue);
      checkFlutterSheet();
      await t.pumpAndSettle();
      expect(t.element(rail), same(element));
      checkFlutterSheet();
      expect(find.byType(DraggableScrollableSheet), findsOneWidget);
      await t.tapAt(const Offset(12, 25));
      await t.pumpAndSettle();
      expect(await result, isNull);
    },
  );

  testWidgets('reduced motion skips both staging and the slide', (t) async {
    final observer = _Observer();
    final context = await mount(t, observer, reduced: true);
    final result = panel<void>(
      context,
      'Options',
      (_) => const SizedBox(height: 220),
    );
    await t.pump();
    expect(observer.current!.animation!.isCompleted, isTrue);
    checkFlutterSheet();
    observer.navigator!.pop();
    await t.pumpAndSettle();
    await result;
  });
}
