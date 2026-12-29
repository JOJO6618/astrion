import 'dart:async';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/keyboard_viewport.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/scene.dart';

class _RunningTask extends Scene {
  @override
  bool get astaEnabled => true;

  @override
  List<TaskInfo> get tasks => const [
    TaskInfo(
      id: 't',
      conversationId: 'another',
      title: 'Test',
      lane: Lane.agent,
      status: 'running',
    ),
  ];
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final lane in [Lane.agent, Lane.asta]) {
    for (final history in [false, true]) {
      testWidgets(
        'iOS $lane history=$history ignores a second inset sweep',
        (t) async {
          t.view.devicePixelRatio = 1;
          t.view.physicalSize = const Size(430, 932);
          t.view.viewPadding = const FakeViewPadding(top: 59, bottom: 34);
          addTearDown(t.view.reset);
          final scene = _RunningTask()..current = lane;
          if (history) {
            scene.id = 'sample';
            scene.items = [
              for (var i = 0; i < 20; i++)
                ChatItem(id: '$i', role: 'user', text: 'Message $i'),
            ];
          }
          addTearDown(scene.dispose);
          final guide = StreamController<KeyboardSample>.broadcast(sync: true);
          addTearDown(guide.close);
          // Inject the native stream outside PhoneHome. Its inner viewport on
          // the non-iOS test host passes the MediaQuery through unchanged.
          await t.pumpWidget(
            MaterialApp(
              theme: phoneTheme(Brightness.light),
              locale: const Locale('zh'),
              supportedLocales: const [Locale('zh')],
              localizationsDelegates: GlobalMaterialLocalizations.delegates,
              home: KeyboardViewport(
                covered: false,
                samples: guide.stream,
                child: PhoneHome(
                  remote: scene.remote,
                  preferences: Appearance(),
                  conversations: scene,
                  disconnect: () {},
                ),
              ),
            ),
          );
          guide.add((shown: 0, target: 0));
          await t.pump();
          await t.pump(const Duration(milliseconds: 600));
          await t.pump();
          final bar = find.byType(Composer);
          final field = find.descendant(
            of: bar,
            matching: find.byType(TextField),
          );
          final content = history
              ? find.text('Message 19', findRichText: true)
              : lane == Lane.agent
              ? find.byKey(const ValueKey('welcome-workspace'))
              : find.text('Asta').first;
          double y() => t.getCenter(content).dy;
          double bottom() => t.getRect(bar).bottom;
          var previous = y();
          var lastBar = bottom();
          await t.tap(field);
          await t.pump();
          // Approximate keyboard coverage measured in the second opening of
          // the recording. The conflicting engine heights are synthetic.
          const heights = [
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            171,
            216,
            258,
            291,
            317,
            337,
            352,
            363,
            372,
            378,
            382,
            386,
            388,
            390,
            391,
            392,
            393,
            393,
            394,
            395,
          ];
          Future<void> step(int actual, int engine) async {
            t.view.viewInsets = FakeViewPadding(bottom: engine.toDouble());
            guide.add((shown: actual.toDouble(), target: 395));
            await t.pump(const Duration(microseconds: 16667));
            expect(
              y(),
              lessThanOrEqualTo(previous + .6),
              reason:
                  'content previous=$previous actual=$actual engine=$engine',
            );
            expect(bottom(), lessThanOrEqualTo(lastBar + .01));
            previous = y();
            lastBar = bottom();
          }

          for (final h in heights) {
            await step(h, h ~/ 2);
          }
          final settled = y();
          for (final engine in [
            395,
            176,
            178,
            201,
            220,
            254,
            285,
            322,
            380,
            395,
          ]) {
            await step(395, engine);
            expect(y(), closeTo(settled, .1));
            expect(bottom(), closeTo(932 - 395 - 12.5, .1));
          }
        },
        variant: TargetPlatformVariant.only(TargetPlatform.iOS),
      );
    }
  }
}
