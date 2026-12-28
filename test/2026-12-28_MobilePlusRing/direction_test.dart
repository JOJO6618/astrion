import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  for (final blank in [true, false]) {
    for (final path in <String, List<Offset>>{
      'vertical': List.filled(10, const Offset(5, -24)),
      'diagonal': List.filled(10, const Offset(14, -20)),
      'bend': [const Offset(25, -8), ...List.filled(10, const Offset(6, -22))],
      'horizontal': List.filled(10, const Offset(22, -4)),
    }.entries) {
      withSurface('blank=$blank ${path.key}', (t) async {
        final h = Harness(t);
        if (!blank) {
          h.scene.id = 'demo';
          h.scene.items = [
            for (int i = 0; i < 25; i++)
              ChatItem(
                id: 'a$i',
                role: 'assistant',
                text: 'Sample paragraph $i',
              ),
          ];
        }
        await h.mount();
        final controller = t
            .widget<HistoryGlass>(find.byType(HistoryGlass))
            .controller;
        final gesture = await t.startGesture(const Offset(102, 510));
        double peak = 0;
        var time = Duration.zero;
        for (final delta in path.value) {
          const step = Duration(milliseconds: 16);
          time += step;
          await gesture.moveBy(delta, timeStamp: time);
          await t.pump(step);
          if (controller.value > peak) peak = controller.value;
        }
        await gesture.up(timeStamp: time + const Duration(milliseconds: 2));
        await h.settle();
        debugPrint(
          'probe blank=$blank ${path.key} peak=${peak.toStringAsFixed(3)} end=${controller.value}',
        );
        if (path.key == 'horizontal') {
          expect(controller.isCompleted, isTrue);
        } else {
          expect(controller.isDismissed, isTrue);
          if (path.key != 'bend') expect(peak, 0);
        }
        expect(t.takeException(), isNull);
      });
    }
  }
}
