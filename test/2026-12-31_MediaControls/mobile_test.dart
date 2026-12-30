import 'dart:ui' as ui;

import 'package:astrion_mobile/ui/media_preview.dart';
import 'package:astrion_mobile/ui/media_progress.dart';
import 'package:astrion_mobile/ui/style.dart' show Tap, WebIcon;
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:video_player/video_player.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

import '../2026-12-29_MobileShowMedia/player_test.dart' show Recorder;

Finder icon(String name) => find.byWidgetPredicate(
  (widget) => widget is WebIcon && widget.assetName == name,
);
Finder buttonOf(Finder content) =>
    find.ancestor(of: content, matching: find.byType(Tap)).first;
Widget sample(String text, double width, {double scale = 1}) => MaterialApp(
  home: Scaffold(
    body: MediaQuery(
      data: MediaQueryData(
        size: const Size(800, 600),
        textScaler: TextScaler.linear(scale),
      ),
      child: SingleChildScrollView(
        child: SizedBox(width: width, child: RichReply(text)),
      ),
    ),
  ),
);
void main() {
  const film =
      '<show_media src="https://example.invalid/a.mp4" poster="local.png" title="Movie" />';
  const voice =
      '<show_media src="https://example.invalid/a.mp3" poster="local.png" title="Voice" />';
  const small =
      '<show_media src="https://example.invalid/a.mp3" title="Voice" />';
  testWidgets(
    'mobile controls are outside the video, speed stays centered before and during playback',
    (tester) async {
      final old = VideoPlayerPlatform.instance;
      final fake = Recorder();
      VideoPlayerPlatform.instance = fake;
      addTearDown(() => VideoPlayerPlatform.instance = old);
      await tester.pumpWidget(sample(film, 358));
      final play = buttonOf(icon('media-play'));
      final rate = buttonOf(find.text('1×'));
      final rateBox = tester.getRect(rate);
      final seekBox = tester.getRect(find.byType(Slider));
      expect(tester.getSize(play), const Size(44, 44));
      expect(rateBox.size, const Size(52, 44));
      expect(tester.getCenter(find.text('1×')), rateBox.center);
      expect(tester.getCenter(find.text('Movie')).dx, closeTo(179, .1));
      expect(
        tester.getTopLeft(find.text('Movie')).dy,
        greaterThanOrEqualTo(rateBox.bottom),
      );
      expect(find.byIcon(CupertinoIcons.fullscreen), findsNothing);
      expect(fake.created, 0);
      await tester.tap(play);
      await tester.pump();
      await tester.pump();
      expect(fake.playing, {1});
      expect(tester.getRect(find.byType(Slider)), seekBox);
      expect(
        tester.getBottomLeft(find.byType(VideoPlayer)).dy,
        lessThanOrEqualTo(rateBox.top),
      );
      expect(
        tester.getCenter(icon('media-pause')),
        tester.getCenter(buttonOf(icon('media-pause'))),
      );
      for (final label in ['1.25×', '1.5×', '2×', '0.75×', '1×']) {
        await tester.tapAt(rateBox.center);
        await tester.pump();
        expect(tester.getRect(buttonOf(find.text(label))), rateBox);
        expect(
          tester.getCenter(find.text(label)).dx,
          closeTo(rateBox.center.dx, .1),
        );
        expect(
          tester.getCenter(find.text(label)).dy,
          closeTo(rateBox.center.dy, .1),
        );
        expect(tester.getRect(find.byType(Slider)), seekBox);
      }
      expect(fake.rates, containsAllInOrder([1.25, 1.5, 2.0, .75, 1.0]));
      await tester.tap(icon('media-pause'));
      await tester.pump();
      expect(fake.playing, isEmpty);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'audio title starts at track, with and without artwork, on narrow screens',
    (tester) async {
      for (final width in [244.0, 285.0, 358.0]) {
        for (final text in [voice, small]) {
          await tester.pumpWidget(sample(text, width, scale: 1.3));
          await tester.pump();
          final play = tester.getRect(buttonOf(icon('media-play')));
          final slider = tester.getRect(find.byType(Slider));
          final rate = tester.getRect(buttonOf(find.text('1×')));
          expect(play.left, text == voice ? 61 : 0);
          expect(play.right, lessThan(slider.left));
          expect(
            tester.getTopLeft(find.text('Voice')).dx,
            closeTo(slider.left, .1),
          );
          expect(slider.right, lessThan(rate.left));
          expect(rate.width, 52);
          expect(rate.right, lessThanOrEqualTo(width));
          expect(tester.takeException(), isNull);
        }
      }
    },
  );
  testWidgets('square poster and video keep the same control baseline', (
    tester,
  ) async {
    const url = 'https://example.invalid/square.png';
    final old = VideoPlayerPlatform.instance;
    VideoPlayerPlatform.instance = Recorder(size: const Size.square(720));
    final recorder = ui.PictureRecorder();
    ui.Canvas(recorder).drawColor(const Color(0xfff4f4f4), ui.BlendMode.src);
    final picture = recorder.endRecording();
    final cover = picture.toImageSync(32, 32);
    picture.dispose();
    final cache = PaintingBinding.instance.imageCache;
    cache.putIfAbsent(
      const NetworkImage(url),
      () => OneFrameImageStreamCompleter(Future.value(ImageInfo(image: cover))),
    );
    addTearDown(() {
      cache.evict(const NetworkImage(url));
      VideoPlayerPlatform.instance = old;
    });
    await tester.pumpWidget(sample(film.replaceFirst('local.png', url), 358));
    await tester.pump();
    final before = tester.getRect(buttonOf(icon('media-play')));
    expect(before.top, closeTo(358 + 4, .1));
    await tester.tap(icon('media-play'));
    await tester.pump();
    await tester.pump();
    expect(tester.getSize(find.byType(VideoPlayer)), const Size.square(358));
    expect(tester.getRect(buttonOf(icon('media-pause'))), before);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
  testWidgets(
    'multiple videos fit the exterior bar and caption without overflow',
    (tester) async {
      const group =
          '<show_media><video src="a.mp4" title="Title"/><video src="b.mp4" title="Second"/></show_media>';
      await tester.pumpWidget(sample(group, 278, scale: 1.35));
      await tester.pump();
      expect(
        tester.getCenter(find.text('Title')).dx,
        closeTo(278 * .92 / 2, .1),
      );
      final controlsEnd = tester.getBottomLeft(find.byType(Slider).first).dy;
      final title = tester.getRect(find.text('Title'));
      expect(title.top, greaterThanOrEqualTo(controlsEnd));
      expect(title.center.dy, closeTo(controlsEnd + 10, .1));
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'progress moves between samples and stops on buffering, pause, inactivity and disposal',
    (tester) async {
      final controller = VideoPlayerController.networkUrl(
        Uri.parse('https://example.invalid/sample'),
      );
      controller.value = const VideoPlayerValue(
        duration: Duration(seconds: 8),
        position: Duration(seconds: 1),
        isInitialized: true,
        isPlaying: true,
      );
      Widget view({bool enabled = true}) => MaterialApp(
        home: Scaffold(
          body: TickerMode(
            enabled: enabled,
            child: MediaProgress(
              player: controller,
              video: false,
              peaks: const [.2, .8, .5, .9],
            ),
          ),
        ),
      );
      await tester.pumpWidget(view());
      await tester.pump();
      final paint = find.byWidgetPredicate(
        (w) => w is CustomPaint && w.painter is PeakPainter,
      );
      final painter = tester.widget<CustomPaint>(paint).painter as PeakPainter;
      final progress = painter.fraction;
      final start = progress.value;
      for (final delta in [16, 16, 16, 16]) {
        final previous = progress.value;
        await tester.pump(Duration(milliseconds: delta));
        expect(progress.value, greaterThan(previous));
      }
      expect(progress.value, closeTo(start + .064 / 8, .001));
      expect(tester.widget<CustomPaint>(paint).painter, same(painter));
      controller.value = controller.value.copyWith(
        isBuffering: true,
        position: const Duration(milliseconds: 1070),
      );
      final buffering = progress.value;
      await tester.pump(const Duration(milliseconds: 75));
      expect(progress.value, buffering);
      controller.value = controller.value.copyWith(
        isBuffering: false,
        playbackSpeed: 2,
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 35));
      expect(progress.value, closeTo(buffering + .070 / 8, .001));
      final beforeSwitch = progress.value;
      controller.value = controller.value.copyWith(playbackSpeed: .75);
      await tester.pump(const Duration(milliseconds: 20));
      expect(progress.value, closeTo(beforeSwitch + .015 / 8, .0001));
      controller.value = controller.value.copyWith(
        isPlaying: false,
        position: const Duration(milliseconds: 1140),
      );
      await tester.pump(const Duration(milliseconds: 80));
      expect(progress.value, closeTo(1.14 / 8, .001));
      await tester.pumpWidget(view(enabled: false));
      controller.value = controller.value.copyWith(isPlaying: true);
      await tester.pump(const Duration(milliseconds: 80));
      expect(progress.value, closeTo(1.14 / 8, .001));
      await tester.pumpWidget(const SizedBox());
      await controller.dispose();
      expect(tester.takeException(), isNull);
    },
  );
}
