part of 'transcript.dart';

class _ReplyPlayer extends StatefulWidget {
  const _ReplyPlayer({super.key, required this.item, required this.assets});
  final ReplyMedia item;
  final _ReplyAssets? assets;
  @override
  State<_ReplyPlayer> createState() => _ReplyPlayerState();
}

class _ReplyPlayerState extends State<_ReplyPlayer>
    with AutomaticKeepAliveClientMixin {
  static _ReplyPlayerState? active;
  VideoPlayerController? controller;
  MediaStreamSource? stream;
  bool busy = false, failed = false, expanded = false;
  bool get video => widget.item.kind == MediaKind.video;
  @override
  bool get wantKeepAlive => expanded || active == this;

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
        player.addListener(completed);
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

  void completed() {
    final value = controller?.value;
    if (active == this &&
        (value?.isCompleted == true || value?.hasError == true)) {
      active = null;
      updateKeepAlive();
    }
  }

  @override
  void dispose() {
    if (active == this) active = null;
    controller?.removeListener(completed);
    controller?.dispose();
    stream?.close();
    previewStream?.close();
    super.dispose();
  }

  String time(Duration value) =>
      '${value.inMinutes}:${(value.inSeconds % 60).toString().padLeft(2, '0')}';
  Future<void> fullscreen() async {
    if (expanded) return;
    setState(() => expanded = true);
    updateKeepAlive();
    await Navigator.push(
      context,
      CupertinoPageRoute<void>(
        fullscreenDialog: true,
        builder: (ctx) => Scaffold(
          backgroundColor: ctx.paper,
          appBar: AppBar(),
          body: SafeArea(child: Center(child: content(ctx, true))),
        ),
      ),
    );
    if (mounted) {
      setState(() => expanded = false);
      updateKeepAlive();
    }
  }

  Widget playButton(BuildContext ctx, bool playing, {bool overlay = false}) =>
      Tap(
        size: 44,
        label: playing ? ctx.tr('暂停', 'Pause') : ctx.tr('播放', 'Play'),
        onTap: toggle,
        child: busy
            ? const WaitPulse()
            : Icon(
                playing ? CupertinoIcons.pause_fill : CupertinoIcons.play_fill,
                color: overlay ? Colors.white : ctx.ink,
                size: overlay ? 24 : 20,
              ),
      );
  Widget controls(BuildContext ctx, VideoPlayerValue? value, bool full) {
    final ready = value?.isInitialized == true && value?.hasError == false;
    final duration = value?.duration ?? Duration.zero;
    final position = value?.position ?? Duration.zero;
    final speed = value?.playbackSpeed ?? 1;
    return HorizontalMedia(
      child: Row(
        children: [
          playButton(ctx, value?.isPlaying == true),
          Expanded(
            child: CustomPaint(
              painter: PeakPainter(
                peaks,
                duration.inMilliseconds > 0
                    ? position.inMilliseconds / duration.inMilliseconds
                    : 0,
                ctx.tint,
              ),
              child: Opacity(
                opacity: peaks.isEmpty ? 1 : 0,
                alwaysIncludeSemantics: true,
                child: SliderTheme(
                  data: SliderTheme.of(ctx).copyWith(
                    trackHeight: 3,
                    overlayShape: SliderComponentShape.noOverlay,
                    thumbShape: const RoundSliderThumbShape(
                      enabledThumbRadius: 5,
                    ),
                    activeTrackColor: ctx.tint,
                    thumbColor: ctx.tint,
                    inactiveTrackColor: ctx.wash,
                  ),
                  child: Slider(
                    value: duration.inMilliseconds > 0
                        ? (position.inMilliseconds / duration.inMilliseconds)
                              .clamp(0.0, 1.0)
                        : 0,
                    onChanged: ready
                        ? (v) => controller?.seekTo(duration * v)
                        : null,
                  ),
                ),
              ),
            ),
          ),
          const SizedBox(width: 8),
          if (ready)
            Text(
              '${time(position)} / ${time(duration)}',
              style: TextStyle(
                fontSize: 11,
                color: ctx.secondary,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          if (ready)
            Tap(
              size: 44,
              label: ctx.tr('播放速度', 'Playback speed'),
              onTap: () {
                const rates = [1.0, 1.25, 1.5, 2.0, .75];
                controller?.setPlaybackSpeed(
                  rates[(rates.indexOf(speed) + 1) % rates.length],
                );
              },
              child: Text(
                '${speed == speed.round() ? speed.toInt() : speed}×',
                style: TextStyle(color: ctx.ink, fontSize: 12),
              ),
            ),
          if (video && ready && !full)
            Tap(
              size: 44,
              label: ctx.tr('全屏', 'Fullscreen'),
              onTap: fullscreen,
              child: Icon(CupertinoIcons.fullscreen, color: ctx.ink, size: 18),
            ),
        ],
      ),
    );
  }

  Widget content(BuildContext ctx, bool full) {
    final item = widget.item;
    final player = controller;
    Widget draw(VideoPlayerValue? value) {
      final error = failed || value?.hasError == true;
      final ready = value?.isInitialized == true && !error;
      final label = error
          ? ctx.tr('媒体无法播放，点击重试', 'Media unavailable. Tap to retry.')
          : item.name;
      final row = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (label.isNotEmpty)
            Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                color: error ? ctx.danger : ctx.ink,
                fontSize: 13,
              ),
            ),
          controls(ctx, value, full),
        ],
      );
      if (!video) {
        if (item.poster.isEmpty) return row;
        return DecoratedBox(
          decoration: BoxDecoration(
            color: ctx.wash,
            borderRadius: BorderRadius.circular(14),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
            child: Row(
              children: [
                ClipRRect(
                  borderRadius: BorderRadius.circular(8),
                  child: _MediaPicture(
                    item.poster,
                    widget.assets,
                    width: 48,
                    height: 48,
                    failure: const SizedBox.shrink(),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(child: row),
              ],
            ),
          ),
        );
      }
      final screen = ClipRRect(
        borderRadius: BorderRadius.circular(14),
        child: ColoredBox(
          color: ctx.wash,
          child: Stack(
            alignment: Alignment.center,
            fit: StackFit.expand,
            children: [
              if (ready && (full || !expanded))
                Center(
                  child: AspectRatio(
                    aspectRatio: value!.aspectRatio,
                    child: VideoPlayer(player!),
                  ),
                )
              else if (poster != null)
                Image.memory(poster!, fit: BoxFit.contain)
              else if (item.poster.isNotEmpty)
                _MediaPicture(
                  item.poster,
                  widget.assets,
                  failure: const SizedBox.shrink(),
                ),
              GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: toggle,
                child: Center(
                  child: value?.isPlaying == true
                      ? const SizedBox.shrink()
                      : DecoratedBox(
                          decoration: const BoxDecoration(
                            color: Colors.black45,
                            shape: BoxShape.circle,
                          ),
                          child: playButton(ctx, false, overlay: true),
                        ),
                ),
              ),
            ],
          ),
        ),
      );
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (full)
            Expanded(child: screen)
          else
            AspectRatio(aspectRatio: 16 / 9, child: screen),
          row,
        ],
      );
    }

    if (player == null || busy && !full) return draw(null);
    return ValueListenableBuilder<VideoPlayerValue>(
      valueListenable: player,
      builder: (_, value, _) => draw(value),
    );
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return content(context, false);
  }
}
