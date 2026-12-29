import 'dart:async';

import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/scene.dart';

void main() {
  final ios = TargetPlatformVariant.only(TargetPlatform.iOS);
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets('settings sheet has no edge blur after a cancelled pull', (
    t,
  ) async {
    final data = Scene();
    final prefs = Appearance();
    addTearDown(data.dispose);
    addTearDown(prefs.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(
          Brightness.light,
        ).copyWith(platform: TargetPlatform.iOS),
        home: Scaffold(
          body: Builder(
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
    await t.tap(find.text('launch'));
    await t.pumpAndSettle();
    expect(find.text('Settings'), findsOneWidget);
    expect(find.byType(Mist), findsNothing);
    final title = find.text('Settings');
    final initial = t.getCenter(title);
    final swipe = await t.startGesture(t.getCenter(find.byType(SheetHandle)));
    await swipe.moveBy(const Offset(0, 35));
    await t.pump();
    await swipe.moveBy(const Offset(0, 78));
    await t.pump(const Duration(milliseconds: 200));
    expect(t.getCenter(title).dy, greaterThan(initial.dy));
    await swipe.up();
    await t.pumpAndSettle();
    expect(find.text('Settings'), findsOneWidget);
    expect(find.byType(Mist), findsNothing);
    expect(t.getCenter(title), initial);
    await t.tap(find.byType(SheetCloseButton));
    await t.pumpAndSettle();
    expect(find.text('launch'), findsOneWidget);
  }, variant: ios);

  testWidgets('top backing waits for native commit and fades only once', (
    t,
  ) async {
    final messenger = t.binding.defaultBinaryMessenger;
    final channels = <MethodChannel>[];
    final replies = <Completer<void>>[];
    messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
      call,
    ) async {
      if (call.method != 'create') return null;
      final channel = MethodChannel(
        '${IosSurface.viewType}/${call.arguments['id']}',
      );
      channels.add(channel);
      messenger.setMockMethodCallHandler(channel, (change) async {
        if (change.arguments['restoreBackdrop'] == true) {
          final reply = Completer<void>();
          replies.add(reply);
          await reply.future;
        }
        return null;
      });
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(SystemChannels.platform_views, null);
      for (final channel in channels) {
        messenger.setMockMethodCallHandler(channel, null);
      }
    });
    Future<void> show(bool covered, {bool ticker = true}) => t.pumpWidget(
      MaterialApp(
        home: TickerMode(
          enabled: ticker,
          child: MaterialCapture(
            active: covered,
            child: IosSurface(
              kind: SurfaceKind.top,
              dark: false,
              transitionBackdrop: (strength) =>
                  Mist(transition: true, strength: strength),
            ),
          ),
        ),
      ),
    );
    double strength() => find.byType(Mist).evaluate().isEmpty
        ? 0
        : t.widget<Mist>(find.byType(Mist)).strength;
    await show(false);
    await t.pump();
    replies.single.complete();
    await t.pumpAndSettle();
    expect(strength(), 0);
    await show(false, ticker: false);
    expect(strength(), 0);
    await show(false);
    expect(strength(), 0);
    expect(replies, hasLength(1));
    await show(true);
    expect(strength(), 1);
    await show(false);
    await t.pump(const Duration(milliseconds: 260));
    expect(strength(), 1);
    replies.last.complete();
    final samples = <double>[strength()];
    for (var i = 0; i < 7; i++) {
      await t.pump(const Duration(milliseconds: 16));
      samples.add(strength());
    }
    expect(samples.last, inExclusiveRange(0, 1), reason: samples.toString());
    for (var i = 1; i < samples.length; i++) {
      expect(samples[i], lessThanOrEqualTo(samples[i - 1]));
    }
    await show(true);
    expect(strength(), 1);
    await show(false);
    await t.pump();
    replies.last.complete();
    await t.pumpAndSettle();
    expect(strength(), 0);
    expect(channels, hasLength(1));
    expect(replies, hasLength(3));
  }, variant: ios);
}
