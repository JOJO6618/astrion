import 'dart:async';

import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/keyboard_viewport.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' as fixture;
import '../2026-12-27_MobileFrontend/scene.dart';
import '../2026-12-28_MobileAttachmentMotion/flight_test.dart' as motion;

class _CloudAlbum extends motion.Album {
  final ready = Completer<void>();

  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async {
    final result = await super.recent(imagesOnly: imagesOnly, request: request);
    return (
      limited: false,
      denied: false,
      photos: [
        for (final photo in result.photos)
          GalleryPhoto(
            id: photo.id,
            thumbnail: photo.thumbnail,
            open: () async {
              await ready.future;
              return photo.open();
            },
          ),
      ],
    );
  }
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('a slow import keeps the grid intact through takeoff', (t) async {
    final source = _CloudAlbum();
    final scene = await motion.mount(t, source);
    final glass = find.byKey(scene.cover.glassKey);
    await fixture.press(t, find.text('Photos'));
    await fixture.press(t, fixture.photo(4));
    await t.tap(motion.add(1));
    await t.pump();
    await t.pump(const Duration(milliseconds: 600));
    final pulse = find.byType(WaitPulse);
    expect(pulse, findsOneWidget);
    final overlay = find.ancestor(of: pulse, matching: find.byType(ColoredBox));
    final masks = overlay.evaluate().where((e) => e.size!.height > 200).length;
    source.ready.complete();
    await t.pump();
    await t.pump();
    expect(motion.moving(0), findsOneWidget);
    final intact = fixture.photo(4).evaluate().isNotEmpty;
    expect([masks, intact], [0, true]);
    for (var i = 0; i < 10; i++) {
      final visible = fixture.photo(4).evaluate().isNotEmpty;
      expect(t.widget<Glass>(glass).suspendNative, visible);
      await t.pump(const Duration(milliseconds: 16));
    }
    expect(fixture.photo(4), findsNothing);
    expect(motion.moving(0), findsOneWidget);
    expect(t.widget<Glass>(glass).suspendNative, isFalse);
    await t.pumpAndSettle();
  });

  for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
    testWidgets(
      'one then three, slow IME tail $platform',
      (t) async {
        t.view.devicePixelRatio = 1;
        t.view.physicalSize = const Size(430, 932);
        t.view.viewPadding = const FakeViewPadding(top: 59, bottom: 34);
        addTearDown(t.view.reset);
        final scene = Scene()..current = Lane.agent;
        final prefs = Appearance();
        final samples = StreamController<KeyboardSample>.broadcast(sync: true);
        addTearDown(scene.dispose);
        addTearDown(prefs.dispose);
        addTearDown(samples.close);
        await t.pumpWidget(
          MaterialApp(
            theme: phoneTheme(Brightness.light),
            home: KeyboardViewport(
              covered: false,
              samples: samples.stream,
              child: PhoneHome(
                remote: scene.remote,
                conversations: scene,
                preferences: prefs,
                disconnect: () {},
                attachmentSource: motion.Album(),
              ),
            ),
          ),
        );
        final bar = find.byType(Composer);
        Composer composer() => t.widget<Composer>(bar);
        void keyboard(double shown, double target) {
          final android = platform == TargetPlatform.android;
          t.view.viewInsets = FakeViewPadding(
            bottom: android ? shown : shown / 2,
          );
          samples.add((shown: android ? null : shown, target: target));
        }

        await t.pumpAndSettle();
        composer().focus.requestFocus();
        keyboard(395, 395);
        await t.pumpAndSettle();
        for (final picks in [
          [4],
          [5, 2, 1],
        ]) {
          await fixture.press(t, motion.plus);
          keyboard(0, 0);
          await t.pumpAndSettle();
          await fixture.press(t, find.text('Photos'));
          for (final i in picks) {
            await fixture.press(t, fixture.photo(i));
          }
          await t.tap(motion.add(picks.length));
          await t.pump();
          await t.pump();
          expect(composer().focus.hasFocus, isTrue);
          final paths = List.generate(
            picks.length,
            (i) => [t.getCenter(motion.moving(i))],
          );
          for (var ms = 16; ms <= 704; ms += 16) {
            final shown =
                395 *
                Curves.easeOutCubic.transform(
                  ((ms - 48) / 540).clamp(0.0, 1.0),
                );
            keyboard(shown, 395);
            await t.pump(const Duration(milliseconds: 16));
            if (motion.moving(0).evaluate().isEmpty) break;
            for (var i = 0; i < paths.length; i++) {
              paths[i].add(t.getCenter(motion.moving(i)));
            }
          }
          await t.pumpAndSettle();
          final targets = find.descendant(
            of: bar,
            matching: find.byType(Image),
          );
          expect(targets, findsNWidgets(picks.length == 1 ? 1 : 4));
          for (var i = 0; i < paths.length; i++) {
            final path = paths[i];
            final goal = t.getCenter(
              targets.at(i + (picks.length == 1 ? 0 : 1)),
            );
            expect((path.last - goal).distance, lessThan(1));
            expect(path.length, greaterThan(25));
            expect((path[25] - goal).distance, lessThan(.5));
            // Never brake to a stop a few points short, then accelerate again.
            for (var j = 20; j < path.length; j++) {
              final previous = (path[j - 1] - path[j - 2]).distance;
              final step = (path[j] - path[j - 1]).distance;
              expect(
                step,
                lessThanOrEqualTo(previous + .5),
                reason:
                    'slot $i, ${j * 16}ms, ${path[j - 2]} -> ${path[j - 1]} -> ${path[j]}',
              );
            }
          }
        }
        await t.pumpWidget(const SizedBox.shrink());
      },
      variant: TargetPlatformVariant.only(platform),
    );
  }
}
