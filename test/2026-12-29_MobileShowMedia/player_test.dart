import 'dart:async';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:astrion_mobile/ui/web_icon.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

class Recorder extends VideoPlayerPlatform {
  Recorder({this.size = const Size(160, 90)});
  final Size size;
  int created = 0;
  final playing = <int>{};
  final released = <int>{};
  final seeks = <Duration>[];
  final rates = <double>[];
  @override
  Future<void> init() async {}
  @override
  Future<int> createWithOptions(VideoCreationOptions options) async =>
      ++created;
  final channels = <int, StreamController<VideoEvent>>{};
  @override
  Stream<VideoEvent> videoEventsFor(int playerId) {
    final stream = channels[playerId] = StreamController<VideoEvent>();
    stream.add(
      VideoEvent(
        eventType: VideoEventType.initialized,
        duration: const Duration(minutes: 12),
        size: size,
      ),
    );
    return stream.stream;
  }

  @override
  Future<void> dispose(int playerId) async {
    released.add(playerId);
    playing.remove(playerId);
    await channels.remove(playerId)?.close();
  }

  @override
  Future<void> play(int playerId) async {
    playing.add(playerId);
  }

  @override
  Future<void> pause(int playerId) async {
    playing.remove(playerId);
  }

  @override
  Future<void> seekTo(int playerId, Duration position) async {
    seeks.add(position);
  }

  @override
  Future<void> setPlaybackSpeed(int playerId, double speed) async {
    rates.add(speed);
  }

  @override
  Future<Duration> getPosition(int playerId) async =>
      const Duration(seconds: 2);
  @override
  Future<void> setVolume(int playerId, double volume) async {}
  @override
  Future<void> setLooping(int playerId, bool looping) async {}
  @override
  Widget buildView(int playerId) => const SizedBox.expand();
}

void main() {
  testWidgets('playback ownership, seeking, speed, same stream and disposal', (
    tester,
  ) async {
    final previous = VideoPlayerPlatform.instance;
    final fake = Recorder();
    VideoPlayerPlatform.instance = fake;
    addTearDown(() => VideoPlayerPlatform.instance = previous);
    const markup =
        '<show_media><audio src="https://example.invalid/a.mp3"/><audio src="https://example.invalid/b.mp3"/></show_media>';
    Widget screen(String text) => MaterialApp(
      home: Scaffold(
        body: SizedBox(width: 285, child: RichReply(text, streaming: true)),
      ),
    );
    final play = find.byWidgetPredicate(
      (widget) => widget is WebIcon && widget.assetName == 'media-play',
    );
    await tester.pumpWidget(screen(markup));
    expect(fake.created, 0);
    await tester.tap(play.first);
    await tester.pump();
    await tester.pump();
    expect(fake.playing, {1});
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(screen('$markup\n\nextra'));
    expect(fake.playing, {1});
    await tester.tap(find.text('1×').first);
    await tester.pump();
    expect(fake.rates.last, 1.25);
    await tester.tap(find.byType(Slider).first);
    await tester.pump();
    expect(fake.seeks, isNotEmpty);
    await tester.tap(play.last);
    await tester.pump();
    await tester.pump();
    expect(fake.playing, {2});
    await tester.pumpWidget(screen('done'));
    await tester.pumpAndSettle();
    expect(find.byType(Slider, skipOffstage: false), findsNothing);
    expect(fake.channels.values.where((c) => c.hasListener), isEmpty);
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump();
    expect(fake.released, {1, 2});
  });
}
