import 'dart:async';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/keyboard_viewport.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' as fixture;
import '../2026-12-27_MobileFrontend/scene.dart';
import '../2026-12-28_MobileAttachmentMotion/flight_test.dart'
    show Album, moving, plus, add;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final platform in [TargetPlatform.iOS, TargetPlatform.android]) {
    for (final mode in [
      'normal',
      'delayed',
      'slow',
      'hardware',
      'camera',
      'draft',
      'resize',
      'cancel',
      'cold',
      'fast',
    ]) {
      testWidgets(
        'photo trajectory $platform $mode',
        (t) async {
          t.view.devicePixelRatio = 1;
          t.view.physicalSize = const Size(430, 932);
          t.view.viewPadding = const FakeViewPadding(top: 59, bottom: 34);
          addTearDown(t.view.reset);
          final camera = mode == 'camera';
          if (camera) {
            final previous = CameraPlatform.instance;
            CameraPlatform.instance = fixture.Camera();
            addTearDown(() => CameraPlatform.instance = previous);
          }
          final scene = Scene()
            ..current = mode == 'delayed' ? Lane.asta : Lane.agent;
          final prefs = Appearance();
          final samples = StreamController<KeyboardSample>.broadcast(
            sync: true,
          );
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
                  attachmentSource: Album(),
                ),
              ),
            ),
          );
          samples.add((shown: 0, target: 0));
          await t.pumpAndSettle();
          final bar = find.byType(Composer);
          Composer composer() => t.widget<Composer>(bar);
          if (mode == 'draft') {
            composer().controller.text = 'a\nb\nc\nd\ne\nf';
            await t.pumpAndSettle();
          }
          await fixture.press(t, plus);
          await fixture.press(t, find.text(camera ? 'Camera' : 'Photos'));
          if (camera) {
            await fixture.press(t, find.bySemanticsLabel('Take photo'));
            await t.tap(find.byIcon(CupertinoIcons.checkmark));
          } else {
            await fixture.press(t, fixture.photo(7));
            await fixture.press(t, fixture.photo(0));
            await t.tap(add(2));
          }
          await t.pump();
          await t.pump();
          expect(composer().focus.hasFocus, isTrue);
          final n = camera ? 1 : 2;
          final startWidth = t.getSize(moving(0)).width;
          final positions = List.generate(n, (i) => [t.getCenter(moving(i))]);
          final delayed = mode == 'delayed';
          final slow = mode == 'slow';
          final fast = mode == 'fast';
          final signal = delayed
              ? 128
              : fast
              ? 0
              : 32;
          final duration = slow
              ? 430
              : fast
              ? 85
              : 205;
          final android = platform == TargetPlatform.android;
          final initialBottom = t.getBottomLeft(bar).dy;
          final cold = mode == 'cold';
          if (cold) {
            await t.pump(const Duration(milliseconds: 230));
            expect(
              (t.getCenter(moving(0)) - positions.first.first).distance,
              lessThan(.05),
            );
            expect(t.getSize(moving(0)).width, lessThan(startWidth));
          }
          var end = 0;
          for (var ms = 8; ms <= 720; ms += 8) {
            final target = mode == 'hardware' || ms < signal
                ? 0.0
                : mode == 'resize' && ms >= 184
                ? 330.0
                : 285.0;
            final actual = mode == 'cancel'
                ? 0.0
                : target *
                      Curves.easeOutCubic.transform(
                        ((ms - signal - 24) / duration).clamp(0.0, 1.0),
                      );
            t.view.viewInsets = FakeViewPadding(
              bottom: android ? actual : actual / 2,
            );
            samples.add((shown: android ? null : actual, target: target));
            await t.pump(const Duration(milliseconds: 8));
            if (moving(0).evaluate().isEmpty) {
              end = ms;
              break;
            }
            for (var i = 0; i < n; i++) {
              final curr = t.getCenter(moving(i));
              if (actual > 0) {
                expect(
                  t.getBottomLeft(moving(i)).dy,
                  lessThanOrEqualTo(932 - actual - 3.99),
                  reason: 'slot $i hidden by keyboard at ${ms}ms',
                );
              }
              if (ms + (cold ? 17 : 0) < 70) {
                final original = positions[i].first;
                final limit =
                    932 - actual - 4 - t.getSize(moving(i)).height / 2;
                expect(curr.dx, closeTo(original.dx, .05));
                expect(curr.dy, closeTo(original.dy.clamp(0.0, limit), .05));
              }
              positions[i].add(curr);
            }
            if (ms == 48) {
              expect(t.getSize(moving(0)).width, lessThan(startWidth));
              if (!android && !fast) {
                expect(t.getBottomLeft(bar).dy, closeTo(initialBottom, .1));
              }
            }
            if (delayed && ms == 112) {
              expect(
                positions.first.last.dy,
                closeTo(positions.first.first.dy, .1),
              );
              expect(
                positions.first.last.dx,
                lessThan(positions.first.first.dx),
              );
            }
          }
          expect(end, inInclusiveRange(cold ? 390 : 400, 680));
          if (slow) expect(end, greaterThan(460));
          if (mode == 'hardware') expect(end, lessThan(430));
          await t.pumpAndSettle();
          expect(composer().flight, isNull);
          final targets = find.descendant(
            of: bar,
            matching: find.byType(Image),
          );
          expect(targets, findsNWidgets(n));
          for (var i = 0; i < n; i++) {
            final goal = t.getCenter(targets.at(i));
            final path = positions[i];
            expect((path.last - goal).distance, lessThan(1), reason: 'slot $i');
            if (mode == 'cancel') continue;
            final direction = (goal.dy - path.first.dy).sign;
            if (mode == 'normal') expect(direction, i == 0 ? -1 : 1);
            for (var j = 1; j < path.length; j++) {
              final step = (path[j].dy - path[j - 1].dy) * direction;
              expect(
                step,
                greaterThanOrEqualTo(-.1),
                reason:
                    'slot $i at ${j * 8}ms ${path[j - 1]} -> ${path[j]} goal=$goal',
              );
            }
          }
          await t.pumpWidget(const SizedBox.shrink());
        },
        variant: TargetPlatformVariant.only(platform),
      );
    }
  }
}
