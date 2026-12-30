part of 'transcript.dart';

class _ReplyPlayer extends StatefulWidget {
  const _ReplyPlayer({
    super.key,
    required this.item,
    required this.assets,
    required this.inRail,
  });
  final ReplyMedia item;
  final _ReplyAssets? assets;
  final bool inRail;
  @override
  State<_ReplyPlayer> createState() => _ReplyPlayerState();
}

class _ReplyPlayerState extends State<_ReplyPlayer>
    with AutomaticKeepAliveClientMixin {
  static _ReplyPlayerState? active;
  static const rates = [1.0, 1.25, 1.5, 2.0, .75];
  VideoPlayerController? controller;
  MediaStreamSource? stream;
  bool busy = false, failed = false;
  double speed = 1;
  (bool, bool, Duration, double)? _displayState;
  bool get video => widget.item.kind == MediaKind.video;
  @override
  bool get wantKeepAlive => active == this;

  void pause() {
    if (active == this) active = null;
    controller?.pause();
    if (mounted) updateKeepAlive();
  }

  Uint8List? poster;
  List<double> peaks = const [];
  MediaStreamSource? previewStream;
  @override
  void initState() {
    super.initState();
    if (video && widget.item.poster.isEmpty) loadPoster();
  }

  Future<void> loadPoster() async {
    try {
      final uri = await resolve(preview: true);
      if (!mounted || controller != null) return;
      final bytes = await VideoThumbnail.thumbnailData(
        video: uri.toString(),
        imageFormat: ImageFormat.JPEG,
        maxWidth: 720,
        quality: 82,
      ).timeout(const Duration(seconds: 12));
      if (mounted && bytes != null) setState(() => poster = bytes);
    } catch (_) {
      /* Playback can still work when thumbnail extraction fails. */
    } finally {
      await previewStream?.close();
      previewStream = null;
    }
  }

  Future<void> loadWave(Uri uri, VideoPlayerController player) async {
    bool current() =>
        mounted && controller == player && (widget.assets?.current ?? true);
    final values = await audioPeaks(uri, current);
    if (current() && values.isNotEmpty) setState(() => peaks = values);
  }

  Future<Uri> resolve({bool preview = false}) async {
    final item = widget.item;
    final web = _mediaLink(item.src);
    if (web != null) return web;
    final assets = widget.assets;
    final target = assets?.file(item.src, media: item.kind);
    if (assets == null || target?.url == null) {
      throw const FormatException('Media unavailable');
    }
    final remote = assets.data.remote;
    final source = await MediaStreamSource.open(
      (start, end) => remote.mediaSlice(
        target.url!,
        start,
        end,
        workspace: target.workspaceId,
      ),
      () =>
          mounted &&
          assets.current &&
          !assets.data.cached &&
          !assets.data.offline,
      target!.mime,
    );
    if (!mounted) {
      await source.close();
      throw const FormatException('Expired');
    }
    if (preview) {
      previewStream = source;
    } else {
      stream = source;
    }
    return source.uri;
  }

  Future<void> toggle() async {
    if (busy) return;
    if (controller?.value.isPlaying == true) {
      pause();
      return;
    }
    if (active != this) active?.pause();
    active = this;
    updateKeepAlive();
    setState(() {
      busy = true;
      failed = false;
    });
    try {
      if (controller == null || controller!.value.hasError) {
        final previous = controller;
        controller = null;
        previous?.removeListener(playbackChanged);
        await previous?.dispose();
        await stream?.close();
        stream = null;
        if (!mounted) return;
        final uri = await resolve();
        if (!mounted) return;
        final player = VideoPlayerController.networkUrl(uri);
        controller = player;
        await player.initialize();
        if (!mounted) return;
        player.addListener(playbackChanged);
        if (speed != 1) await player.setPlaybackSpeed(speed);
        if (!mounted) return;
        if (!video &&
            player.value.duration > Duration.zero &&
            player.value.duration <= const Duration(minutes: 10)) {
          loadWave(uri, player);
        }
      }
      if (mounted && active == this) await controller!.play();
    } catch (_) {
      if (mounted) {
        failed = true;
        pause();
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  void playbackChanged() {
    if (!mounted) return;
    final value = controller!.value;
    if (active == this && (value.isCompleted || value.hasError)) {
      active = null;
      updateKeepAlive();
    }
    // Position events belong to MediaProgress, not the poster, cover or control row.
    final next = (
      value.isPlaying,
      value.hasError,
      value.duration,
      value.aspectRatio,
    );
    if (next != _displayState) setState(() => _displayState = next);
  }

  void cycleSpeed() {
    setState(() => speed = rates[(rates.indexOf(speed) + 1) % rates.length]);
    if (controller?.value.isInitialized == true) {
      controller?.setPlaybackSpeed(speed);
    }
  }

  @override
  void dispose() {
    if (active == this) active = null;
    controller?.removeListener(playbackChanged);
    controller?.dispose();
    stream?.close();
    previewStream?.close();
    super.dispose();
  }

  Widget playButton(bool playing) => Tap(
    size: 44,
    label: playing ? context.tr('暂停', 'Pause') : context.tr('播放', 'Play'),
    onTap: toggle,
    child: Center(
      child: busy
          ? const WaitPulse()
          : WebIcon.named(
              playing ? 'media-pause' : 'media-play',
              color: context.ink,
              size: 22,
            ),
    ),
  );

  Widget get speedButton => SizedBox(
    width: 52,
    height: 44,
    child: Tap(
      label: context.tr('播放速度', 'Playback speed'),
      onTap: cycleSpeed,
      child: Center(
        child: FittedBox(
          fit: BoxFit.scaleDown,
          child: Text(
            '${speed == speed.round() ? speed.toInt() : speed}×',
            maxLines: 1,
            style: TextStyle(
              color: context.ink,
              fontSize: 13,
              fontWeight: FontWeight.w500,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ),
      ),
    ),
  );

  Widget caption(String text, {bool error = false}) => SizedBox(
    height: video ? 20 : 19,
    width: double.infinity,
    child: Align(
      alignment: video ? Alignment.center : Alignment.centerLeft,
      child: Text(
        text,
        textAlign: video ? TextAlign.center : TextAlign.start,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          color: error
              ? context.danger
              : video
              ? context.secondary
              : context.ink,
          fontSize: video ? 13 : 14,
          height: 1.2,
          fontWeight: video ? FontWeight.normal : FontWeight.w500,
        ),
      ),
    ),
  );

  Widget screen(VideoPlayerController? player) {
    const empty = AspectRatio(aspectRatio: 16 / 9);
    final Widget frame;
    if (player != null) {
      frame = AspectRatio(
        aspectRatio: player.value.aspectRatio,
        child: VideoPlayer(player),
      );
    } else if (poster != null) {
      frame = Image.memory(
        poster!,
        width: double.infinity,
        fit: BoxFit.contain,
      );
    } else if (widget.item.poster.isNotEmpty) {
      frame = _MediaPicture(
        widget.item.poster,
        widget.assets,
        width: double.infinity,
        failure: empty,
      );
    } else {
      frame = empty;
    }
    // A matching poster and video share their natural aspect ratio. Only rails need a common height.
    final content = Center(heightFactor: 1, child: frame);
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: toggle,
      child: ClipRRect(
        borderRadius: BorderRadius.circular(14),
        child: ColoredBox(
          color: context.wash,
          child: widget.inRail
              ? AspectRatio(aspectRatio: 16 / 9, child: content)
              : ConstrainedBox(
                  constraints: BoxConstraints(
                    maxHeight: MediaQuery.sizeOf(context).height * .65,
                  ),
                  child: content,
                ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final item = widget.item;
    final value = controller?.value;
    final error = failed || value?.hasError == true;
    final player = value?.isInitialized == true && !error ? controller : null;
    final label = error
        ? context.tr('媒体无法播放，点击重试', 'Media unavailable. Tap to retry.')
        : item.name;
    final covered = !video && item.poster.isNotEmpty;
    final progress = MediaProgress(player: player, video: video, peaks: peaks);
    final controls = HorizontalMedia(
      child: Row(
        children: [
          if (covered) ...[
            ClipRRect(
              borderRadius: BorderRadius.circular(8),
              child: SizedBox.square(
                dimension: 48,
                child: _MediaPicture(
                  item.poster,
                  widget.assets,
                  width: 48,
                  height: 48,
                  failure: const SizedBox.shrink(),
                ),
              ),
            ),
            const SizedBox(width: 5),
          ],
          playButton(value?.isPlaying == true),
          SizedBox(width: video ? 6 : 5),
          Expanded(
            child: video
                ? progress
                : Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (label.isNotEmpty) caption(label, error: error),
                      progress,
                    ],
                  ),
          ),
          SizedBox(width: video ? 6 : 5),
          speedButton,
        ],
      ),
    );
    if (video) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          screen(player),
          const SizedBox(height: 4),
          controls,
          if (label.isNotEmpty) caption(label, error: error),
        ],
      );
    }
    if (!covered) return controls;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: context.wash,
        borderRadius: BorderRadius.circular(14),
      ),
      child: Padding(padding: const EdgeInsets.all(8), child: controls),
    );
  }
}
