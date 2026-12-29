import 'package:astrion_mobile/data/reply_markup.dart';
import 'package:astrion_mobile/data/reply_media.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/sidebar_swipe.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

const group =
    '<show_media><image src="a.gif" alt="First" />\n<image src="b.webp" alt="Second"/><image src="c.jpg" alt="Third"/></show_media>';
void main() {
  test('complete tags only, quoted angles, examples and mixed types', () {
    for (var i = 1; i < group.length; i++) {
      final parts = replyParts(group.substring(0, i), streaming: true);
      expect(parts.where((p) => p.kind == 'media'), isEmpty, reason: '$i');
    }
    expect(
      replyParts(
        '`$group`\n```\n$group\n```',
        streaming: false,
      ).where((p) => p.kind == 'media'),
      isEmpty,
    );
    final parts = replyParts('intro $group end', streaming: true);
    expect(parts.map((p) => p.kind), ['markdown', 'media', 'markdown']);
    expect(ReplyMedia.parse(parts[1].body).map((i) => i.src), [
      'a.gif',
      'b.webp',
      'c.jpg',
    ]);
    final film = ReplyMedia.parse(
      '<show_media src="a.mp4?x=1&amp;y=2" title="2 > 1"/>',
    ).single;
    expect(film.kind, MediaKind.video);
    expect(film.name, '2 > 1');
    expect(film.src, 'a.mp4?x=1&y=2');
    expect(
      () => ReplyMedia.parse(
        '<show_media><image src="x.gif"/><video src="x.mp4"/></show_media>',
      ),
      throwsFormatException,
    );
    expect(
      () => ReplyMedia.parse('<show_media><image src="x.mp4"/></show_media>'),
      throwsFormatException,
    );
    expect(
      ReplyMedia.parse(
        '<show_media src="voice.m4a" poster="cover.jpg"/>',
      ).single.poster,
      'cover.jpg',
    );
    expect(
      replyParts('<show_image src="a.gif"/>', streaming: false).single.kind,
      'image',
    );
  });
  test('older appearance, selection and cold reload', () async {
    FlutterSecureStorage.setMockInitialValues({
      'mobile.appearance.v1': 'dark/en/1/0/1/1',
    });
    final a = Appearance();
    await a.load();
    expect(a.mediaPages, isFalse);
    await a.change(pages: true);
    final b = Appearance();
    await b.load();
    expect(b.mediaPages, isTrue);
    expect(b.mode, ThemeMode.dark);
    expect(b.pinned, isTrue);
  });
  testWidgets(
    'horizontal media owns the sidebar gesture, paging survives appended text',
    (tester) async {
      final c = AnimationController(vsync: tester);
      addTearDown(c.dispose);
      var starts = 0;
      Widget view(bool pages, String content) => MaterialApp(
        home: Scaffold(
          body: SidebarSwipe(
            progress: c,
            enabled: true,
            onStart: () => starts++,
            open: () {},
            close: () {},
            child: MediaPaging(
              enabled: pages,
              child: ListView(children: [RichReply(content, streaming: true)]),
            ),
          ),
        ),
      );
      await tester.binding.setSurfaceSize(const Size(360, 640));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await tester.pumpWidget(view(false, group));
      expect(find.byType(HorizontalMedia), findsOneWidget);
      expect(find.byType(PageView), findsNothing);
      await tester.dragFrom(const Offset(40, 100), const Offset(190, 0));
      await tester.pumpAndSettle();
      expect(starts, 0);
      await tester.pumpWidget(view(true, group));
      await tester.pumpAndSettle();
      await tester.drag(find.byType(PageView), const Offset(-310, 0));
      await tester.pumpAndSettle();
      expect(find.text('2 / 3'), findsOneWidget);
      await tester.pumpWidget(view(true, '$group\n\nmore'));
      await tester.pumpAndSettle();
      expect(find.text('2 / 3'), findsOneWidget);
      await tester.tap(find.byType(PageView));
      await tester.pumpAndSettle();
      expect(find.byType(InteractiveViewer), findsWidgets);
      await tester.dragFrom(const Offset(275, 300), const Offset(-240, 0));
      await tester.pumpAndSettle();
      expect(find.text('3 / 3'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets(
    'video and audio groups render without autoplay or layout overflow',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 300,
              child: SingleChildScrollView(
                child: RichReply(
                  '<show_media><video src="a.mp4"/><video src="b.mov"/></show_media>\n<show_media><audio src="a.wav"/><audio src="b.mp3" poster="c.png"/></show_media>',
                ),
              ),
            ),
          ),
        ),
      );
      expect(find.byType(Slider), findsWidgets);
      expect(tester.takeException(), isNull);
    },
  );
}
