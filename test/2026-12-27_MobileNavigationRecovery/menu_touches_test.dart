import 'package:astrion_mobile/ui/floating_menu.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Future<void> menuEvent(WidgetTester t, String action, String token) async {
  const codec = StandardMethodCodec();
  await t.binding.defaultBinaryMessenger.handlePlatformMessage(
    'com.cyjai.astrion.mobile/menus',
    codec.encodeMethodCall(MethodCall(action, token)),
    null,
  );
  await t.pump();
}

void main() {
  final outside = <String>[];
  setUp(() {
    outside.clear();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('com.cyjai.astrion.mobile/menus'),
          (call) async {
            expect(call.method, 'dismissOutside');
            outside.add((call.arguments as Map)['presentation'] as String);
            return null;
          },
        );
  });

  testWidgets('a missing native menu up does not poison the next Flutter tap', (
    t,
  ) async {
    var taps = 0;
    final cancelled = <int>[];
    final guard = MenuTouchGuard()..attach(t.view.viewId);
    addTearDown(guard.dispose);
    await t.pumpWidget(
      Listener(
        onPointerCancel: (e) => cancelled.add(e.pointer),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => taps++,
        ),
      ),
    );
    const point = Offset(70, 140);
    for (var i = 0; i < 8; i++) {
      await menuEvent(t, 'opened', 'menu$i');
      await t.startGesture(point, pointer: i + 101);
      expect(outside, ['menu$i']);
      outside.clear();
      await menuEvent(t, 'closing', 'menu$i');
      await menuEvent(t, 'closed', 'old-menu');
      expect(cancelled, hasLength(i));
      // No up event from UIKit. Only the matching dismissal can retire it.
      await menuEvent(t, 'closed', 'menu$i');
      expect(cancelled.last, i + 101);
      await t.tapAt(point);
      await t.pump();
      expect(taps, i + 1);
    }
  });

  testWidgets(
    'dragging, completed taps and new gestures outlive old menu callbacks',
    (t) async {
      final cancelled = <int>[];
      final guard = MenuTouchGuard()..attach(t.view.viewId);
      addTearDown(guard.dispose);
      await t.pumpWidget(
        Listener(
          behavior: HitTestBehavior.opaque,
          onPointerCancel: (e) => cancelled.add(e.pointer),
        ),
      );
      await menuEvent(t, 'opened', 'first');
      await t.tapAt(const Offset(40, 50));
      final drag = await t.startGesture(const Offset(50, 90));
      await drag.moveBy(const Offset(0, 60));
      await menuEvent(t, 'closing', 'first');
      final next = await t.startGesture(const Offset(80, 110));
      await menuEvent(t, 'closed', 'first');
      await drag.up();
      await next.up();
      await menuEvent(t, 'opened', 'second');
      final held = await t.startGesture(const Offset(80, 140));
      await menuEvent(t, 'closed', 'first');
      await held.up();
      await menuEvent(t, 'closed', 'second');
      expect(cancelled, isEmpty);
      expect(outside, ['first', 'first', 'second']);
    },
  );
}
