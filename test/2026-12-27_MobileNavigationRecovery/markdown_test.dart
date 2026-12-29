import 'dart:ui' as ui;
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/reply_canvas.dart';
import 'package:astrion_mobile/ui/stream_reveal.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;

final copies = find.byKey(const ValueKey('copy-code'));

Future<void> show(
  WidgetTester t,
  String text, {
  bool live = false,
  bool reduced = false,
}) async {
  await t.pumpWidget(
    MaterialApp(
      theme: phoneTheme(Brightness.light),
      home: Scaffold(
        body: MediaQuery(
          data: MediaQueryData(disableAnimations: reduced),
          child: SizedBox(width: 335, child: RichReply(text, streaming: live)),
        ),
      ),
    ),
  );
}

// Inspect just the animation paint, excluding glyph colour and the OS font.
Future<int> overlayPixels(
  WidgetTester t, {
  int firstColumn = 0,
  int lastColumn = 335,
}) async {
  final paint = find
      .descendant(
        of: find.byType(StreamReveal),
        matching: find.byWidgetPredicate(
          (e) => e is CustomPaint && e.foregroundPainter != null,
        ),
      )
      .first;
  final recorder = ui.PictureRecorder();
  t
      .widget<CustomPaint>(paint)
      .foregroundPainter!
      .paint(Canvas(recorder), t.getSize(paint));
  final picture = recorder.endRecording();
  final result = await t.runAsync(() async {
    final image = await picture.toImage(335, 180);
    final bytes = (await image.toByteData())!;
    image.dispose();
    var count = 0;
    for (var row = 0; row < 180; row++) {
      for (var x = firstColumn; x < lastColumn; x++) {
        if (bytes.getUint8(4 * (335 * row + x) + 3) > 0) count++;
      }
    }
    return count;
  });
  picture.dispose();
  return result!;
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'each code button copies only its own block including indentation and literal markup',
    (t) async {
      final clipboard = <String>[];
      final messenger = t.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData')
          clipboard.add(call.arguments['text'] as String);
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      const first = 'if x < 2 && ok:\n    foo("<b>")  \n\n    bar()';
      const second = '```\n<show_ui js="on">example</show_ui>\n```';
      await show(
        t,
        'Inline `literal`\n\n```python\n$first\n```\n\n~~~~text\n$second\n~~~~',
      );
      await t.pumpAndSettle();
      expect(copies, findsNWidgets(2));
      expect(find.text('python'), findsOneWidget);
      expect(find.byType(ReplyCanvas), findsNothing);
      for (var i = 0; i < 2; i++) {
        await t.tap(copies.at(i));
        await t.pumpAndSettle();
      }
      expect(clipboard, [first, second]);
      await t.pump(const Duration(seconds: 6));
      await t.pumpAndSettle();
    },
  );

  testWidgets(
    'code copies the current stream and the final content with no extra fence',
    (t) async {
      final clipboard = <String>[];
      final messenger = t.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData')
          clipboard.add(call.arguments['text'] as String);
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      const prefix = '```dart\n  const message = ';
      await show(t, prefix, live: true);
      await t.pumpAndSettle();
      await t.tap(copies);
      await t.pump();
      await show(t, '$prefix"Hi";', live: true);
      await t.pump(const Duration(milliseconds: 60));
      await t.tap(copies);
      await t.pump();
      await show(t, '$prefix"Hi";\n```');
      await t.pumpAndSettle();
      await t.tap(copies);
      await t.pump();
      expect(clipboard, [
        '  const message = ',
        '  const message = "Hi";',
        '  const message = "Hi";',
      ]);
      await t.pump(const Duration(seconds: 6));
      await t.pumpAndSettle();
    },
  );

  testWidgets(
    'only new visible Markdown text fades, not the previous line or a correction',
    (t) async {
      const start = '**Hello** ';
      await show(t, start, live: true);
      expect(await overlayPixels(t), 0);
      await show(t, '${start}world', live: true);
      await t.pump(const Duration(milliseconds: 30));
      expect(await overlayPixels(t), greaterThan(0));
      expect(await overlayPixels(t, lastColumn: 36), 0);
      await t.pump(const Duration(milliseconds: 180));
      expect(await overlayPixels(t), 0);
      await show(t, '## Replacement', live: true);
      expect(await overlayPixels(t), 0);
      await show(t, '## Replacement\n\n- new line', live: true);
      await t.pump(const Duration(milliseconds: 16));
      expect(await overlayPixels(t), greaterThan(0));
      await show(t, '## Replacement\n\n- new line', live: true, reduced: true);
      expect(find.byType(StreamReveal), findsNothing);
      await show(t, '## Final');
      expect(find.byType(StreamReveal), findsNothing);
    },
  );

  for (final live in [true, false]) {
    testWidgets(
      'summary renders Markdown and copy with live=$live, never runs quoted cards',
      (t) async {
        final h = Harness(t);
        const body =
            '## Title\n\n**Bold**\n\n- one\n- two\n\n```sh\n  echo hi\n```\n\n<show_ui js="on">quoted</show_ui>';
        h.scene
          ..current = Lane.agent
          ..id = 'conv_a'
          ..active = live
          ..items = [
            ChatItem(
              id: 'sum',
              role: 'thinking',
              category: 'compression',
              streaming: live,
              text: body,
            ),
          ];
        await h.mount();
        await t.tap(find.byKey(const ValueKey('disclose:sum')));
        await h.settle();
        expect(find.byType(MarkdownBody), findsOneWidget);
        expect(find.text('Title', findRichText: true), findsOneWidget);
        expect(find.text('## Title', findRichText: true), findsNothing);
        expect(find.byType(ReplyCanvas), findsNothing);
        expect(find.byType(StreamReveal), live ? findsOneWidget : findsNothing);
        expect(copies, findsOneWidget);
      },
    );
  }
}
