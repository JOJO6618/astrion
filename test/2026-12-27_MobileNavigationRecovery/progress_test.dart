import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('loading and running use one size-stable circular indicator', (
    t,
  ) async {
    for (final reduced in [false, true]) {
      await t.pumpWidget(
        MaterialApp(
          home: MediaQuery(
            data: MediaQueryData(disableAnimations: reduced),
            child: const Row(
              children: [
                WaitPulse(radius: 6),
                WaitPulse(radius: 8, color: Colors.white),
                WaitPulse(),
              ],
            ),
          ),
        ),
      );
      final indicators = find.byType(CupertinoActivityIndicator);
      expect(indicators, findsNWidgets(3));
      for (var i = 0; i < 3; i++) {
        final indicator = t.widget<CupertinoActivityIndicator>(
          indicators.at(i),
        );
        expect(indicator.animating, !reduced);
        expect(t.getSize(indicators.at(i)), Size.square(12.0 + 4 * i));
      }
      expect(
        t.widget<CupertinoActivityIndicator>(indicators.at(1)).color,
        Colors.white,
      );
    }
  });

  testWidgets(
    'the transcript ends one scaled line above the existing footer space',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'sample'
        ..items = List.generate(
          40,
          (i) => ChatItem(id: 'row$i', role: 'user', text: 'Line $i'),
        );
      await h.mount();
      final view = find.byType(Transcript);
      final last = find.byKey(const ValueKey('row39'));
      void verify(double scale) {
        final page = t.widget<Transcript>(view);
        final position = t.state<TranscriptState>(view).reading.position;
        expect(position.extentAfter, lessThan(1));
        final gap =
            t.getBottomLeft(view).dy - t.getBottomLeft(last).dy - page.bottom;
        expect(gap, closeTo(16.5 * 1.5 * scale, 1));
      }

      verify(1);
      await t.tap(h.field);
      h.keyboard(290);
      await h.settle();
      verify(1);
      t.platformDispatcher.textScaleFactorTestValue = 1.3;
      addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
      await h.settle();
      verify(1.3);
    },
  );
}
