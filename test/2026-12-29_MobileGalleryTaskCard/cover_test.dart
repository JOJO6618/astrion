import 'package:astrion_mobile/attachments/cover.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' as fixture;
import '../2026-12-28_MobileAttachmentMotion/flight_test.dart' as motion;

void main() {
  testWidgets(
    'a card appearing under the picker does not affect the composer',
    (t) async {
      final scene = await motion.mount(t, motion.Album());
      await fixture.press(t, find.text('Photos'));
      final before = scene.cover.value;
      final task = OverlayEntry(
        builder: (_) => const Positioned(
          left: 22,
          right: 22,
          top: 410,
          child: IgnorePointer(child: SizedBox(height: 64)),
        ),
      );
      Overlay.of(scene.context).insert(task);
      addTearDown(() {
        task.remove();
        task.dispose();
      });
      await t.pump();
      expect(scene.cover.value, before);
      await fixture.press(t, fixture.photo(0));
      await t.tap(motion.add(1));
      await t.pump();
      await t.pump();
      final flight = scene.flight!;
      expect(flight.coveredComposer, before);
      for (var i = 0; i < 10; i++) {
        expect(
          flight.keepComposerCovered,
          before && fixture.photo(0).evaluate().isNotEmpty,
        );
        await t.pump(const Duration(milliseconds: 16));
      }
      expect(flight.keepComposerCovered, isFalse);
      await t.pumpAndSettle();
    },
  );

  testWidgets('only full coverage by the current picker hides the composer', (
    t,
  ) async {
    final cover = AttachmentCover();
    addTearDown(cover.dispose);
    final owner = Object();
    cover.bind(owner);
    await t.pumpWidget(
      Stack(
        textDirection: TextDirection.ltr,
        children: [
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
    cover.update(owner, panel(120, 400));
    expect(cover.value, isFalse);
    cover.update(owner, panel(473, 580));
    expect(cover.value, isFalse);
    cover.update(owner, panel(120, 580));
    expect(cover.value, isTrue);
    final next = Object();
    cover.bind(next);
    expect(cover.value, isFalse);
    cover.update(owner, panel(120, 580));
    expect(cover.value, isFalse);
    cover.update(next, panel(120, 580));
    cover.release(owner);
    expect(cover.value, isTrue);
    cover.reveal(next);
    expect(cover.value, isFalse);
    cover.update(next, panel(120, 580));
    cover.release(next);
    expect(cover.value, isFalse);
  });
}
