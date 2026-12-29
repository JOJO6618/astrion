import 'dart:io';
import 'dart:ui' as ui;

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixture.dart';

final rail = find.byKey(const ValueKey('model-effort-slider'));
final automatic = find.byKey(const ValueKey('default-reasoning'));
final fast = find.byKey(const ValueKey('chatgpt-fast'));
final swarm = find.byKey(const ValueKey('swarm-switch'));
const _folder = String.fromEnvironment('MODEL_PROOF_DIR');
const _font = String.fromEnvironment('MODEL_TEST_FONT');

Future<Conversations> show(
  WidgetTester tester, {
  Lane lane = Lane.agent,
  ModelHost? host,
  Size size = const Size(402, 869),
  bool dark = false,
  bool reduce = false,
  bool existing = false,
  bool zh = false,
  double scale = 1,
  GlobalKey? boundary,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  tester.view.viewPadding = const FakeViewPadding(top: 54, bottom: 34);
  tester.view.padding = const FakeViewPadding(top: 54, bottom: 34);
  addTearDown(tester.view.reset);
  final c = (await tester.runAsync(
    () => controller(host ?? ModelHost(), lane, existing: existing),
  ))!;
  final theme = phoneTheme(dark ? Brightness.dark : Brightness.light);
  await tester.pumpWidget(
    MaterialApp(
      theme: _font.isEmpty
          ? theme
          : theme.copyWith(
              textTheme: theme.textTheme.apply(fontFamily: 'Proof CJK'),
            ),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: const [Locale('en'), Locale('zh')],
      locale: Locale(zh ? 'zh' : 'en'),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(
          disableAnimations: reduce,
          textScaler: TextScaler.linear(scale),
        ),
        child: RepaintBoundary(key: boundary, child: child),
      ),
      home: Scaffold(
        body: Builder(
          builder: (context) => Center(
            child: TextButton(
              onPressed: () => showModelPicker(context, c),
              child: const Text('open'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.text('open'));
  await tester.pumpAndSettle();
  return c;
}

Offset stop(WidgetTester tester, double fraction) {
  final rect = tester.getRect(rail);
  return Offset(rect.left + 13 + fraction * (rect.width - 26), rect.top + 20);
}

Future<void> frames(WidgetTester tester, int count) async {
  for (var i = 0; i < count; i++) {
    await tester.pump(const Duration(milliseconds: 16));
  }
}

Future<void> close(WidgetTester tester) async {
  await tester.binding.handlePopRoute();
  await tester.pumpAndSettle();
}

Future<void> settleWrite(WidgetTester tester, Conversations c) async {
  // A saved conversation re-reads history outside the fake frame clock.
  await tester.pump();
  for (var i = 0; i < 100 && c.modelBusy; i++) {
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 10)),
    );
    await tester.pump(const Duration(milliseconds: 16));
  }
  expect(c.modelBusy, isFalse);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'Provider headings appear once, collapse, and search by provider or model',
    (tester) async {
      final c = await show(tester);
      expect(find.text('OpenAI'), findsOneWidget);
      expect(find.text('Ollama'), findsOneWidget);
      expect(find.text('Unavailable'), findsNothing);
      expect(find.text('Atlas Mini'), findsOneWidget);
      await tester.tap(find.text('OpenAI'));
      await tester.pumpAndSettle();
      expect(find.text('Atlas Mini'), findsNothing);
      await tester.enterText(find.byType(TextField), 'OPENAI');
      await tester.pumpAndSettle();
      expect(find.text('Atlas Mini'), findsOneWidget);
      expect(find.text('Ollama'), findsNothing);
      await tester.enterText(find.byType(TextField), 'summit');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Summit R1'));
      await tester.pumpAndSettle();
      expect(c.model, other);
      expect(rail, findsNothing);
    },
  );

  testWidgets('Rejected model changes preserve search text and allow retry', (
    tester,
  ) async {
    final host = ModelHost();
    final c = await show(tester, host: host, existing: true);
    host.failNext = true;
    await tester.enterText(find.byType(TextField), 'summit');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Summit R1'));
    await tester.pumpAndSettle();
    expect(c.model, oauth);
    expect(find.text('model update rejected'), findsOneWidget);
    expect(find.text('summit'), findsOneWidget);
    expect(find.text('Atlas Pro'), findsNothing);
    // The fixture suspends polling. Explicitly perform the same re-read the
    // active controller schedules after a rejected scoped write.
    expect(c.recovering, isTrue);
    await tester.runAsync(c.refresh);
    await tester.pumpAndSettle();
    expect(c.modelBusy, isFalse);
    await tester.tap(find.text('Summit R1'));
    await settleWrite(tester, c);
    expect(c.model, other);
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
  });

  testWidgets(
    'Accessible boundaries, graded gestures, default memory and independent Fast',
    (tester) async {
      final c = await show(tester, lane: Lane.chat);
      expect(swarm, findsNothing);
      expect(fast, findsOneWidget);
      expect(c.effort, isNull);
      final accessible = find.bySemanticsLabel('Reasoning effort');
      final node = tester.getSemantics(accessible);
      expect(node.increasedValue, 'xhigh');
      expect(node.decreasedValue, 'medium');
      await tester.tapAt(stop(tester, .5));
      await tester.pumpAndSettle();
      expect(c.effort, 'high');
      await tester.dragFrom(stop(tester, .5), const Offset(210, 4));
      await tester.pumpAndSettle();
      expect(c.effort, 'max');
      expect(tester.getSemantics(accessible).increasedValue, isEmpty);
      await tester.tap(automatic);
      await tester.pumpAndSettle();
      expect(c.effort, isNull);
      expect(c.thinking, isTrue);
      await tester.tap(fast);
      await tester.pumpAndSettle();
      expect(c.chatgptFastMode, isTrue);
      expect(c.effort, isNull);
      await tester.tap(automatic);
      await tester.pumpAndSettle();
      expect(c.effort, 'max');
      await tester.tapAt(stop(tester, 0));
      await tester.pumpAndSettle();
      expect(c.effort, 'low');
      expect(tester.getSemantics(accessible).decreasedValue, isEmpty);
      expect(c.chatgptFastMode, isTrue);
      await close(tester);
    },
  );

  testWidgets(
    'Swarm locks to the vertical axis and commits only after 50pt on release',
    (tester) async {
      final c = await show(tester);
      final start = stop(tester, .5);
      final early = await tester.startGesture(start);
      await early.moveBy(const Offset(0, 49));
      await frames(tester, 3);
      await early.up();
      await tester.pumpAndSettle();
      expect(c.swarm, isFalse);
      final drag = await tester.startGesture(start);
      await drag.moveBy(const Offset(0, 10));
      await drag.moveBy(const Offset(80, 40));
      await frames(tester, 10);
      expect(find.text('Release to enter Swarm'), findsOneWidget);
      expect(c.swarm, isFalse);
      await drag.up();
      await frames(tester, 36);
      expect(c.swarm, isTrue);
      expect(c.effort, isNull);
      expect(tester.getCenter(rail).dx, closeTo(start.dx, .01));
      final abort = await tester.startGesture(start);
      await abort.moveBy(const Offset(1, 68));
      await abort.cancel();
      await frames(tester, 6);
      expect(c.swarm, isTrue);
      await tester.dragFrom(start, const Offset(1, 62));
      await tester.pumpAndSettle();
      expect(c.swarm, isFalse);
      expect(c.effort, isNull);
      await close(tester);
    },
  );

  testWidgets('A running Agent locks model and effort but can toggle Swarm', (
    tester,
  ) async {
    final host = ModelHost()..running = true;
    final c = await show(tester, host: host, existing: true, reduce: true);
    await tester.tapAt(stop(tester, .25));
    await tester.tap(find.text('Atlas Mini'));
    await tester.pumpAndSettle();
    expect(c.model, oauth);
    expect(c.effort, 'high');
    await tester.tap(swarm);
    await settleWrite(tester, c);
    expect(c.swarm, isTrue);
    expect(host.writes.single.method, 'PUT');
    await close(tester);
  });

  testWidgets(
    'Asta offers grouped model selection without Chat or Agent controls',
    (tester) async {
      final c = await show(tester, lane: Lane.asta);
      expect(rail, findsNothing);
      expect(automatic, findsNothing);
      expect(fast, findsNothing);
      expect(swarm, findsNothing);
      await tester.tap(find.text('Atlas Pro'));
      await tester.pumpAndSettle();
      expect(c.model, oauth);
    },
  );

  testWidgets(
    'Small screens, large type and a keyboard keep model search accessible',
    (tester) async {
      await show(
        tester,
        size: const Size(320, 568),
        scale: 1.6,
        dark: true,
        zh: true,
      );
      expect(find.text('默认推理'), findsOneWidget);
      expect(find.text('高速模式'), findsOneWidget);
      final a = tester.getRect(find.byKey(const ValueKey('track-默认推理')));
      final b = tester.getRect(find.byKey(const ValueKey('track-高速模式')));
      expect(a.right, b.right);
      expect(a.left, b.left);
      expect(a.bottom, lessThan(b.top));
      expect(tester.getCenter(find.text('默认推理')).dy, closeTo(a.center.dy, 1));
      expect(tester.getCenter(find.text('高速模式')).dy, closeTo(b.center.dy, 1));
      tester.view.viewInsets = const FakeViewPadding(bottom: 276);
      await tester.enterText(find.byType(TextField), 'Breeze');
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('model-local/breeze')), findsOneWidget);
      expect(rail, findsNothing);
      tester.view.resetViewInsets();
      await tester.enterText(find.byType(TextField), '');
      await tester.pumpAndSettle();
      expect(rail, findsOneWidget);
      await close(tester);
    },
  );

  testWidgets('Short landscape layouts keep modes usable next to the list', (
    tester,
  ) async {
    final c = await show(
      tester,
      size: const Size(568, 320),
      scale: 1.4,
      zh: true,
    );
    expect(rail, findsOneWidget);
    expect(tester.getCenter(rail).dx, greaterThan(280));
    await tester.tap(fast);
    await tester.pumpAndSettle();
    expect(c.chatgptFastMode, isTrue);
    await tester.tapAt(stop(tester, .75));
    await tester.pumpAndSettle();
    expect(c.effort, 'xhigh');
    await close(tester);
  });

  testWidgets(
    'Binary thinking controls and unavailable OAuth Fast reflect the catalogue',
    (tester) async {
      final h = ModelHost()..defaultModel = simple;
      final c = await show(tester, host: h, lane: Lane.chat);
      expect(automatic, findsNothing);
      expect(fast, findsNothing);
      expect(find.text('None'), findsOneWidget);
      await tester.tapAt(stop(tester, 0));
      await tester.pumpAndSettle();
      expect(c.thinking, isFalse);
      await tester.tap(find.text('Atlas Mini'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('open'));
      await tester.pumpAndSettle();
      final before = c.chatgptFastMode;
      await tester.tap(fast);
      await tester.pumpAndSettle();
      expect(c.chatgptFastMode, before);
      expect(find.text('None'), findsNothing);
      await close(tester);
    },
  );

  if (_folder.isNotEmpty) {
    testWidgets('Synthetic provider sheet and Swarm interaction frames', (
      tester,
    ) async {
      expect(_folder, startsWith('/private/tmp/astrion-models-'));
      final shadows = debugDisableShadows;
      debugDisableShadows = false;
      addTearDown(() => debugDisableShadows = shadows);
      if (_font.isNotEmpty) {
        await tester.runAsync(() async {
          final loader = FontLoader('Proof CJK')
            ..addFont(
              Future.value(ByteData.sublistView(File(_font).readAsBytesSync())),
            );
          await loader.load();
        });
      }
      final root = GlobalKey();
      final c = await show(tester, boundary: root, zh: true);
      Future<void> capture(String name) async {
        final boundary =
            root.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        await tester.runAsync(() async {
          final result = await boundary.toImage(pixelRatio: 592 / 402);
          final bytes = await result.toByteData(format: ui.ImageByteFormat.png);
          File(
            '$_folder/$name.png',
          ).writeAsBytesSync(bytes!.buffer.asUint8List());
          result.dispose();
        });
      }

      await capture('01-default');
      await tester.tapAt(stop(tester, .75));
      await tester.pumpAndSettle();
      await capture('02-xhigh');
      final pull = await tester.startGesture(stop(tester, .75));
      await pull.moveBy(const Offset(-5, 30));
      await frames(tester, 10);
      await capture('03-pull');
      await pull.moveBy(const Offset(-4, 15));
      await frames(tester, 8);
      await capture('03-bridge');
      await pull.moveBy(const Offset(-3, 15));
      await frames(tester, 10);
      await capture('04-release');
      await pull.up();
      for (var i = 0; i < 18; i++) {
        await frames(tester, 2);
        await capture('wrap-${i.toString().padLeft(2, "0")}');
      }
      expect(c.swarm, isTrue);
      await tester.tapAt(stop(tester, 1));
      await frames(tester, 28);
      await capture('05-max');
      await close(tester);
      debugDisableShadows = shadows;
    });
  }
}
