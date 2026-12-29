import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/scene.dart';
import '../2026-12-27_MobileModels/fixture.dart' as fixture;

class _Host extends fixture.ModelHost {
  @override
  String get deviceId => 'fixture';
  @override
  String get deviceName => 'Test';
  @override
  String get origin => 'https://example.invalid';
}

const thread = ThreadInfo(
  id: 'conv_a',
  title: 'Previous',
  lane: Lane.agent,
  workspaceId: 'two',
);

Future<void> _mount(WidgetTester t, Widget child) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = const Size(402, 874);
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(
      theme: phoneTheme(
        Brightness.light,
      ).copyWith(platform: TargetPlatform.iOS),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: const [Locale('en'), Locale('zh')],
      locale: const Locale('en'),
      home: child,
    ),
  );
  await t.pumpAndSettle();
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'settings slides up and never captures the underlying conversation',
    (t) async {
      final data = Scene();
      addTearDown(data.dispose);
      final prefs = Appearance();
      addTearDown(prefs.dispose);
      await _mount(
        t,
        Scaffold(
          body: Center(
            child: Builder(
              builder: (context) => TextButton(
                onPressed: () => settingsSheet(
                  context,
                  data,
                  prefs,
                  () {},
                  false,
                  (v) async => v,
                ),
                child: const Text('launch'),
              ),
            ),
          ),
        ),
      );
      final origin = find.text('launch', skipOffstage: false);
      final initial = t.getCenter(origin);
      await t.tap(origin);
      await t.pump();
      final title = find.text('Settings');
      await t.pump(const Duration(milliseconds: 85));
      expect(t.getCenter(title).dx, closeTo(initial.dx, 1));
      final entering = t.getCenter(title).dy;
      for (var i = 0; i < 4; i++) {
        await t.pump(const Duration(milliseconds: 63));
        expect(t.getCenter(origin), initial);
        expect(
          t.element(origin).getInheritedWidgetOfExactType<MaterialCapture>(),
          isNull,
        );
      }
      await t.pumpAndSettle();
      expect(t.getCenter(title).dx, closeTo(initial.dx, 1));
      final resting = t.getCenter(title);
      expect(entering, greaterThan(resting.dy));
      final swipe = await t.startGesture(t.getCenter(find.byType(SheetHandle)));
      await swipe.moveBy(const Offset(0, 45));
      await t.pump();
      await swipe.moveBy(const Offset(0, 480));
      await t.pump();
      expect(t.getCenter(title).dy, greaterThan(resting.dy + 201));
      expect(t.getCenter(origin), initial);
      expect(
        t.element(origin).getInheritedWidgetOfExactType<MaterialCapture>(),
        isNull,
      );
      await swipe.up();
      await t.pumpAndSettle();
      expect(title, findsNothing);
      expect(t.getCenter(origin), initial);
      expect(
        t.element(origin).getInheritedWidgetOfExactType<MaterialCapture>(),
        isNull,
      );
    },
  );

  for (final pinned in [false, true]) {
    testWidgets(
      'Home restores the previous tab and draft with pinned=$pinned',
      (t) async {
        final host = _Host();
        final c = Conversations(host)..setActive(false);
        // The injected controller belongs to this fixture. Dispose its cache
        // timer before the widget binding checks the fake clock.
        final prefs = Appearance()..pinned = pinned;
        addTearDown(prefs.dispose);
        await _mount(
          t,
          PhoneHome(
            remote: host,
            conversations: c,
            preferences: prefs,
            disconnect: () {},
          ),
        );
        c.setDraft('Chat draft');
        await t.runAsync(() => c.open(thread));
        await t.pumpAndSettle();
        expect(c.error, isNull);
        c.setDraft('Agent draft');
        final owner = c.modelOwner;
        Future<void> tab(String name) async {
          await t.tap(find.byKey(ValueKey('tab-$name')));
          await t.pump();
          for (var i = 0; i < 100 && (c.loading || c.refreshing); i++) {
            await t.runAsync(
              () => Future<void>.delayed(const Duration(milliseconds: 10)),
            );
            await t.pump(const Duration(milliseconds: 16));
          }
          await t.pumpAndSettle();
          expect(c.error, isNull);
        }

        await tab('more');
        await tab('home');
        if (!pinned) {
          expect(c.modelOwner, same(owner));
          expect(c.conversationId, 'conv_a');
        } else {
          expect(c.lane, Lane.chat);
          expect(c.draft, 'Chat draft');
          await tab('agent');
        }
        await tab('asta');
        expect(c.lane, Lane.asta);
        await tab('home');
        if (pinned) {
          expect(c.lane, Lane.chat);
          await tab('agent');
        }
        expect(c.lane, Lane.agent);
        expect(c.workspaceId, 'two');
        expect(c.conversationId, 'conv_a');
        expect(c.draft, 'Agent draft');
        await t.tap(
          find.byWidgetPredicate(
            (w) => w is Tap && w.label == 'Conversation mode',
          ),
        );
        await t.pumpAndSettle();
        await t.tap(find.text('Chat').last);
        await t.pumpAndSettle();
        expect(c.lane, Lane.chat);
        expect(c.draft, 'Chat draft');
        await tab('asta');
        await tab('home');
        expect(c.lane, Lane.chat);
        await t.pumpWidget(const SizedBox.shrink());
        c.dispose();
        await t.pump(const Duration(milliseconds: 450));
      },
    );
  }

  test(
    'reopening into Asta retains the last home conversation for that computer',
    () async {
      final host = _Host();
      final c = Conversations(host)..setActive(false);
      await c.start();
      await c.open(thread);
      await c.switchLane(Lane.asta);
      c.dispose();
      await Future<void>.delayed(Duration.zero);
      final next = Conversations(host)..setActive(false);
      addTearDown(next.dispose);
      await next.start();
      expect(next.lane, Lane.asta);
      await next.switchLane(next.homeLane);
      expect(next.lane, Lane.agent);
      expect(next.workspaceId, 'two');
      expect(next.conversationId, 'conv_a');
      final other = Conversations(_Host())..setActive(false);
      addTearDown(other.dispose);
      await other.start();
      expect(other.homeLane, Lane.chat);
      expect(other.conversationId, isNull);
    },
  );
}
