import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/new_thread_pull.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;
import '../2026-12-27_MobileFrontend/scene.dart';

const frame = Duration(milliseconds: 16);
const contact = Offset(190, 340);
final armed = find.byKey(const ValueKey('pull-new-armed'));
final ring = find.byKey(const ValueKey('pull-new-ring'));

Future<Harness> editingAtTail(WidgetTester tester, Lane lane) async {
  final scene = Scene()
    ..current = lane
    ..id = 'conv_reading'
    ..items = [
      ChatItem(
        id: 'reply',
        role: 'assistant',
        text: List.filled(60, 'Reading').join('\n'),
      ),
    ];
  final h = Harness(tester, source: scene);
  await h.mount();
  await tester.tap(h.field);
  await tester.pump();
  await tester.enterText(h.field, 'draft kept');
  h.keyboard(345);
  await h.settle();
  expect(tester.widget<TextField>(h.field).focusNode!.hasFocus, isTrue);
  final state = tester.state<TranscriptState>(find.byType(Transcript));
  state.reveal(animated: false);
  await tester.pump();
  expect(state.reading.position.extentAfter, 0);
  return h;
}

Future<void> dismissKeyboard(
  WidgetTester tester,
  Harness h, {
  TestGesture? finger,
}) async {
  final controller = tester
      .state<TranscriptState>(find.byType(Transcript))
      .reading;
  final before = controller.position.maxScrollExtent;
  for (final height in [320.0, 275.0, 206.0, 140.0, 78.0, 34.0, 0.0]) {
    h.keyboard(height);
    // The keyboard frame and pointer update can land in the same layout pass.
    if (finger != null) await finger.moveBy(const Offset(0, -2));
    await tester.pump(frame);
  }
  expect(before - controller.position.maxScrollExtent, greaterThan(150));
}

void main() {
  final phones = TargetPlatformVariant(<TargetPlatform>{
    TargetPlatform.iOS,
    TargetPlatform.android,
  });
  for (final lane in [Lane.chat, Lane.agent]) {
    testWidgets('$lane tapping the transcript only dismisses the keyboard', (
      tester,
    ) async {
      final h = await editingAtTail(tester, lane);
      await tester.tapAt(contact);
      await tester.pump();
      await dismissKeyboard(tester, h);
      await h.settle();
      expect(tester.widget<TextField>(h.field).focusNode!.hasFocus, isFalse);
      expect(h.scene.id, 'conv_reading');
      expect(h.scene.draft, 'draft kept');
      expect(armed, findsNothing);
    }, variant: phones);

    testWidgets(
      '$lane a slight drag while the keyboard retreats cannot create a thread',
      (tester) async {
        final h = await editingAtTail(tester, lane);
        final finger = await tester.startGesture(contact);
        await finger.moveBy(const Offset(0, -24));
        await tester.pump(frame);
        await finger.moveBy(const Offset(0, -4));
        await tester.pump(frame);
        expect(tester.widget<TextField>(h.field).focusNode!.hasFocus, isFalse);
        await dismissKeyboard(tester, h, finger: finger);
        final sawPrompt =
            armed.evaluate().isNotEmpty || ring.evaluate().isNotEmpty;
        await finger.up();
        await h.settle();
        expect(
          h.scene.id,
          'conv_reading',
          reason: 'The keyboard moved over 150 points, the finger only 42',
        );
        expect(sawPrompt, isFalse);
        expect(h.scene.draft, 'draft kept');
        await h.settle();
        tester
            .state<TranscriptState>(find.byType(Transcript))
            .reveal(animated: false);
        await tester.pump();
        final fresh = await tester.startGesture(const Offset(190, 570));
        for (var i = 0; i < 10; i++) {
          await fresh.moveBy(const Offset(0, -36));
          await tester.pump(frame);
        }
        expect(armed, findsOneWidget);
        await fresh.up();
        await h.settle();
        expect(h.scene.id, isNull);
        expect(h.scene.lane, lane);
        await h.settle();
      },
      variant: phones,
    );
  }

  testWidgets(
    'a drag starting during dismissal stays ineligible until the next touch',
    (tester) async {
      final h = await editingAtTail(tester, Lane.agent);
      await tester.tapAt(contact);
      await tester.pump(frame);
      expect(tester.widget<TextField>(h.field).focusNode!.hasFocus, isFalse);
      h.keyboard(220);
      await tester.pump(frame);
      final finger = await tester.startGesture(const Offset(190, 470));
      h.keyboard(0);
      await h.settle();
      for (var i = 0; i < 10; i++) {
        await finger.moveBy(const Offset(0, -36));
        await tester.pump(frame);
      }
      expect(armed, findsNothing);
      expect(ring, findsNothing);
      await finger.up();
      await h.settle();
      expect(h.scene.id, 'conv_reading');
      expect(h.scene.draft, 'draft kept');
    },
    variant: phones,
  );

  testWidgets(
    'shrinking the bottom padding alone never supplies pull distance',
    (tester) async {
      final controller = ScrollController();
      final bottom = ValueNotifier<double>(330);
      addTearDown(controller.dispose);
      addTearDown(bottom.dispose);
      var created = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ValueListenableBuilder<double>(
              valueListenable: bottom,
              builder: (context, height, _) => NewThreadPull(
                owner: 'stable',
                controller: controller,
                bottom: height,
                onCreate: () => created++,
                child: ListView(
                  controller: controller,
                  physics: const BouncingScrollPhysics(
                    parent: AlwaysScrollableScrollPhysics(),
                  ),
                  padding: EdgeInsets.only(bottom: height),
                  children: const [SizedBox(height: 1500)],
                ),
              ),
            ),
          ),
        ),
      );
      controller.jumpTo(controller.position.maxScrollExtent);
      await tester.pump();
      final finger = await tester.startGesture(contact);
      await finger.moveBy(const Offset(0, -24));
      await tester.pump(frame);
      bottom.value = 70;
      await finger.moveBy(const Offset(0, -4));
      await tester.pump(frame);
      await finger.moveBy(const Offset(0, -3));
      await tester.pump(frame);
      expect(
        controller.offset - controller.position.maxScrollExtent,
        greaterThan(112),
      );
      final didArm = armed.evaluate().isNotEmpty;
      await finger.up();
      await tester.pumpAndSettle();
      expect(created, 0);
      expect(didArm, isFalse);
    },
    variant: phones,
  );
}
