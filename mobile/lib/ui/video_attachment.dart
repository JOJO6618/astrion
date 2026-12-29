import '../network/media_stream.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:video_player/video_player.dart';
import '../attachments/video_cover.dart';
import '../data/conversations.dart';
import 'style.dart';

String _duration(int seconds) =>
    '${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, '0')}';

class VideoTile extends StatelessWidget {
  const VideoTile({super.key, this.poster});
  final Future<VideoPoster?>? poster;
  @override
  Widget build(BuildContext context) => FutureBuilder<VideoPoster?>(
    key: ObjectKey(poster),
    future: poster,
    builder: (context, result) {
      final cover = result.data;
      return Stack(
        fit: StackFit.expand,
        children: [
          if (cover != null)
            Image.memory(cover.jpeg, fit: BoxFit.cover, gaplessPlayback: true),
          Center(
            child: DecoratedBox(
              decoration: const BoxDecoration(
                shape: BoxShape.circle,
                color: Colors.black45,
              ),
              child: Padding(
                padding: const EdgeInsets.all(7),
                child: WebIcon.named('play', color: Colors.white, size: 16),
              ),
            ),
          ),
          if (cover != null)
            Positioned(
              right: 5,
              bottom: 4,
              child: Text(
                _duration(cover.seconds.clamp(1, 999999)),
                style: const TextStyle(
                  fontSize: 11,
                  fontWeight: FontWeight.w600,
                  color: Colors.white,
                  shadows: [Shadow(blurRadius: 3, color: Colors.black87)],
                ),
              ),
            ),
        ],
      );
    },
  );
}

Future<void> playVideo(
  BuildContext context,
  Conversations data,
  ChatFile file,
) async {
  try {
    final owner = data.modelOwner;
    bool current() => context.mounted && identical(data.modelOwner, owner);
    Future<void> show(VideoPlayerController player) async {
      if (!current()) {
        await player.dispose();
        return;
      }
      await Navigator.of(context).push<void>(
        CupertinoPageRoute<void>(
          fullscreenDialog: true,
          builder: (_) => _Player(player),
        ),
      );
    }

    if (file.bytes != null) {
      await data.withAttachmentFile(
        file,
        (saved) => show(VideoPlayerController.file(saved)),
      );
    } else if (file.url != null && !data.cached && !data.offline) {
      final source = await MediaStreamSource.open(
        (start, end) => data.remote.mediaSlice(
          file.url!,
          start,
          end,
          workspace: file.workspaceId,
        ),
        () => current() && !data.cached && !data.offline,
        file.mime,
      );
      try {
        await show(VideoPlayerController.networkUrl(source.uri));
      } finally {
        await source.close();
      }
    } else if (context.mounted) {
      hint(context, context.tr('连接电脑后可播放视频', 'Reconnect to play this video'));
    }
  } catch (error) {
    if (context.mounted) hint(context, error.toString());
  }
}

class _Player extends StatefulWidget {
  const _Player(this.controller);
  final VideoPlayerController controller;
  @override
  State<_Player> createState() => _PlayerState();
}

class _PlayerState extends State<_Player> {
  VideoPlayerController get _controller => widget.controller;
  bool failed = false;
  @override
  void initState() {
    super.initState();
    _start();
  }

  Future<void> _start() async {
    try {
      await _controller.initialize();
      if (mounted) await _controller.play();
    } catch (_) {
      if (mounted) setState(() => failed = true);
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    backgroundColor: context.paper,
    body: SafeArea(
      child: Column(
        children: [
          Align(
            alignment: Alignment.centerRight,
            child: CloseButton(onPressed: () => Navigator.pop(context)),
          ),
          Expanded(
            child: ValueListenableBuilder<VideoPlayerValue>(
              valueListenable: _controller,
              builder: (context, value, _) {
                if (failed || value.hasError) {
                  return Center(
                    child: Text(
                      context.tr('无法播放此视频', 'Cannot play this video'),
                    ),
                  );
                }
                if (!value.isInitialized) {
                  return const Center(child: WaitPulse());
                }
                return Column(
                  children: [
                    Expanded(
                      child: Center(
                        child: AspectRatio(
                          aspectRatio: value.aspectRatio,
                          child: VideoPlayer(_controller),
                        ),
                      ),
                    ),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(8, 12, 18, 12),
                      child: Row(
                        children: [
                          IconButton(
                            tooltip: value.isPlaying
                                ? context.tr('暂停', 'Pause')
                                : context.tr('播放', 'Play'),
                            onPressed: value.isPlaying
                                ? _controller.pause
                                : _controller.play,
                            icon: Icon(
                              value.isPlaying
                                  ? CupertinoIcons.pause_fill
                                  : CupertinoIcons.play_fill,
                            ),
                          ),
                          Text(_duration(value.position.inSeconds)),
                          Expanded(
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 12,
                              ),
                              child: VideoProgressIndicator(
                                _controller,
                                allowScrubbing: true,
                                padding: const EdgeInsets.symmetric(
                                  vertical: 20,
                                ),
                                colors: VideoProgressColors(
                                  playedColor: context.tint,
                                  bufferedColor: context.quiet,
                                  backgroundColor: context.wash,
                                ),
                              ),
                            ),
                          ),
                          Text(_duration(value.duration.inSeconds)),
                        ],
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ],
      ),
    ),
  );
}
