import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileControls/reading_test.dart' show summary, key;

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));
  testWidgets(
    'live summary relocks when more lines arrive during iOS rebound',
    (t) async {
      final h = Harness(t);
      h.scene
        ..current = Lane.agent
        ..id = 'conv_a'
        ..active = true
        ..items = summary(42);
      await h.mount();
      await t.tap(key('disclose:compression:c1'));
      await h.settle();
      final inside = find
          .descendant(
            of: key('detail-body:compression:c1'),
            matching: find.byType(Scrollable),
          )
          .first;
      final inner = t.state<ScrollableState>(inside).position;
      final outer = t.state<TranscriptState>(find.byType(Transcript)).reading;
      final outerOffset = outer.offset;
      await t.timedDrag(
        inside,
        const Offset(0, 155),
        const Duration(milliseconds: 570),
      );
      await h.settle();
      expect(inner.extentAfter, greaterThan(80));
      final before = inner.pixels;
      h.scene.change(summary(44));
      await t.pump();
      expect(inner.pixels, closeTo(before, .1));
      final gesture = await t.startGesture(t.getCenter(inside));
      for (var i = 0; i < 14; i++) {
        await gesture.moveBy(const Offset(0, -28));
        await t.pump(const Duration(milliseconds: 34));
      }
      expect(inner.pixels, greaterThan(inner.maxScrollExtent + 5));
      await gesture.up();
      await t.pump(const Duration(milliseconds: 40));
      expect(inner.isScrollingNotifier.value, isTrue);
      for (var i = 1; i <= 9; i++) {
        h.scene.change(summary(44 + i * 5));
        await t.pump(const Duration(milliseconds: 35));
      }
      await h.settle();
      expect(inner.extentAfter, lessThan(1));
      h.scene.change(summary(102));
      await h.settle();
      expect(inner.extentAfter, lessThan(1));
      expect(outer.follow, isTrue);
      expect(outer.offset, closeTo(outerOffset, 1));
      // A real reversal before lifting the finger must override the previous hit.
      final reverse = await t.startGesture(t.getCenter(inside));
      await reverse.moveBy(const Offset(0, -75));
      await t.pump(const Duration(milliseconds: 90));
      await reverse.moveBy(const Offset(0, 210));
      await t.pump(const Duration(milliseconds: 150));
      await reverse.up();
      await h.settle();
      final saved = inner.pixels;
      h.scene.change(summary(106));
      await h.settle();
      expect(inner.pixels, closeTo(saved, .5));
      expect(inner.extentAfter, greaterThan(90));
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );

  withSurface(
    'jump button follows measured ends on every frame and yields to a drag',
    (t) async {
      final h = Harness(t);
      h.scene.items = [
        for (var i = 0; i < 150; i++)
          ChatItem(
            id: 'r$i',
            role: i.isEven ? 'user' : 'assistant',
            text: i < 15 ? 'very tall message\n' * 19 : 'line $i',
          ),
      ];
      await h.mount();
      final state = t.state<TranscriptState>(find.byType(Transcript));
      final p = state.reading.position;
      p.jumpTo(0);
      await h.settle();
      expect(p.extentAfter, greaterThan(8 * p.viewportDimension));
      await t.tap(find.byIcon(CupertinoIcons.arrow_down));
      await t.pump();
      for (var i = 0; i < 26; i++) {
        if (i == 5)
          h.scene.change([
            ...h.scene.items,
            const ChatItem(
              id: 'last',
              role: 'assistant',
              text: 'New last reply',
            ),
          ]);
        await t.pump(const Duration(milliseconds: 16));
        expect(
          p.pixels,
          lessThanOrEqualTo(p.maxScrollExtent + .1),
          reason: 'frame $i',
        );
        expect(t.takeException(), isNull);
      }
      expect(p.extentAfter, lessThan(1));
      expect(find.text('New last reply').hitTestable(), findsOneWidget);
      expect(state.reading.follow, isTrue);
      p.jumpTo(p.maxScrollExtent - 530);
      await h.settle();
      state.reveal();
      await t.pump();
      await t.pump(const Duration(milliseconds: 45));
      expect(state.reading.returning, isTrue);
      await t.timedDrag(
        key('transcript'),
        const Offset(0, 146),
        const Duration(milliseconds: 360),
      );
      await h.settle();
      expect(state.reading.returning, isFalse);
      expect(state.reading.follow, isFalse);
      expect(p.extentAfter, greaterThan(80));
      state.reveal();
      state.reveal(animated: false);
      await h.settle();
      expect(p.extentAfter, lessThan(1));
    },
  );

  testWidgets(
    'Markdown rules stay thin in both themes and respect literal and setext text',
    (t) async {
      for (final brightness in Brightness.values) {
        for (final input in [
          '---',
          '-----',
          'text\n\n---\n\nend',
          'Title\n---',
          '```\n---\n```',
          'a---b',
        ]) {
          await t.pumpWidget(
            MaterialApp(
              theme: phoneTheme(brightness),
              home: Scaffold(body: ListView(children: [RichReply(input)])),
            ),
          );
          final rule = find.byWidgetPredicate((widget) {
            if (widget is! Container || widget.decoration is! BoxDecoration)
              return false;
            final border = (widget.decoration! as BoxDecoration).border;
            return border is Border &&
                border.top.width == .5 &&
                border.top.color.a < .2;
          });
          if (input.startsWith('-') || input.startsWith('text')) {
            expect(rule, findsOneWidget);
            expect(t.getSize(rule).height, closeTo(.5, .01));
            expect(
              t
                  .widget<MarkdownBody>(find.byType(MarkdownBody))
                  .paddingBuilders['hr']!
                  .getPadding()
                  .vertical,
              16,
            );
          } else {
            expect(rule, findsNothing);
          }
        }
      }
    },
  );
}
