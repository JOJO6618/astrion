import 'package:astrion_mobile/attachments/cover.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' as fixture;
import '../2026-12-28_MobileAttachmentMotion/flight_test.dart' as motion;

void main() {
  testWidgets('new task remains covered until the photo grid fades', (t) async {
    final scene = await motion.mount(t, motion.Album());
    await fixture.press(t, find.text('Photos'));
    expect(scene.cover.taskCovered.value, isFalse);
    final task = OverlayEntry(
      builder: (_) => Positioned(
        left: 22,
        right: 22,
        top: 410,
        child: IgnorePointer(
          child: SizedBox(key: scene.cover.taskKey, height: 64),
        ),
      ),
    );
    Overlay.of(scene.context).insert(task);
    addTearDown(() {
      task.remove();
      task.dispose();
    });
    await t.pump();
    expect(scene.cover.taskCovered.value, isTrue);
    await fixture.press(t, fixture.photo(0));
    await t.tap(motion.add(1));
    await t.pump();
    await t.pump();
    expect(scene.cover.taskCovered.value, isFalse);
    final flight = scene.flight!;
    expect(flight.keepTaskCovered, isTrue);
    for (var i = 0; i < 10; i++) {
      expect(flight.keepTaskCovered, fixture.photo(0).evaluate().isNotEmpty);
      await t.pump(const Duration(milliseconds: 16));
    }
    expect(flight.keepTaskCovered, isFalse);
    await t.pumpAndSettle();
  });

  testWidgets('task and input coverage are independent', (t) async {
    final cover = AttachmentCover();
    addTearDown(cover.dispose);
    final owner = Object();
    cover.bind(owner);
    Future<void> layout({bool task = true}) => t.pumpWidget(
      Stack(
        textDirection: TextDirection.ltr,
        children: [
          if (task)
            Positioned(
              left: 22,
              top: 160,
              child: SizedBox(key: cover.taskKey, width: 346, height: 66),
            ),
          Positioned(
            left: 22,
            top: 475,
            child: SizedBox(key: cover.glassKey, width: 346, height: 44),
          ),
        ],
      ),
    );
    RRect panel(double top, double bottom) => RRect.fromRectAndRadius(
      Rect.fromLTRB(11, top, 379, bottom),
      const Radius.circular(40),
    );
    await layout();
    // The top corners of the card are still outside the rounded tray.
    cover.update(owner, panel(158, 580));
    expect(cover.value, isTrue);
    expect(cover.taskCovered.value, isFalse);
    cover.update(owner, panel(120, 400));
    expect(cover.value, isFalse);
    expect(cover.taskCovered.value, isTrue);
    await layout(task: false);
    cover.update(owner, panel(120, 580));
    expect(cover.taskCovered.value, isFalse);
    await layout();
    cover.update(owner, panel(120, 580));
    expect(cover.taskCovered.value, isTrue);
    expect(cover.value, isTrue);
    final next = Object();
    cover.bind(next);
    expect(cover.taskCovered.value, isFalse);
    expect(cover.value, isFalse);
    cover.update(next, panel(120, 580));
    cover.release(owner);
    expect(cover.taskCovered.value, isTrue);
    cover.reveal(next);
    expect(cover.taskCovered.value, isFalse);
    cover.update(next, panel(120, 580));
    cover.release(next);
    expect(cover.taskCovered.value, isFalse);
    expect(cover.value, isFalse);
  });
}
