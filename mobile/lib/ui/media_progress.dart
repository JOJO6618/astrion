import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:video_player/video_player.dart';

import 'media_preview.dart';
import 'style.dart';

/// The decoder reports samples; only the track repaints at display cadence.
class MediaProgress extends StatefulWidget {
  const MediaProgress({
    super.key,
    required this.player,
    required this.video,
    required this.peaks,
  });

  final VideoPlayerController? player;
  final bool video;
  final List<double> peaks;

  @override
  State<MediaProgress> createState() => _MediaProgressState();
}

class _MediaProgressState extends State<MediaProgress>
    with SingleTickerProviderStateMixin {
  final fraction = ValueNotifier<double>(0);
  late final Ticker ticker = createTicker(_tick);
  Duration _frame = Duration.zero, _sampleFrame = Duration.zero;
  Duration _sample = Duration.zero, _anchor = Duration.zero;
  double _rate = 1;
  double _correction = 0;
  int _second = 0;
  int _seekId = 0;
  bool _scrubbing = false;
  bool _enabled = false;
  bool _active = true;
  Size _viewport = Size.zero;

  VideoPlayerValue? get value => widget.player?.value;
  Duration get duration => value?.duration ?? Duration.zero;

  @override
  void initState() {
    super.initState();
    widget.player?.addListener(_sync);
  }

  @override
  void didUpdateWidget(MediaProgress oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.player == widget.player) return;
    oldWidget.player?.removeListener(_sync);
    widget.player?.addListener(_sync);
    _seekId++;
    _scrubbing = false;
    _stop();
    _sample = value?.position ?? Duration.zero;
    _second = _sample.inSeconds;
    fraction.value = _ratio(_sample);
    _afterLayout();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _enabled = TickerMode.of(context);
    _viewport = MediaQuery.sizeOf(context);
    _afterLayout();
  }

  void _afterLayout() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _active) _sync();
    });
  }

  @override
  void deactivate() {
    _active = false;
    _stop();
    super.deactivate();
  }

  @override
  void activate() {
    super.activate();
    _active = true;
    _afterLayout();
  }

  bool get _visible {
    if (!_active || !_enabled) return false;
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return false;
    return (box.localToGlobal(Offset.zero) & box.size).overlaps(
      Offset.zero & _viewport,
    );
  }

  double _ratio(Duration position) => duration.inMicroseconds > 0
      ? (position.inMicroseconds / duration.inMicroseconds).clamp(0.0, 1.0)
      : 0;

  void _display(double ratio) {
    fraction.value = ratio.clamp(0.0, 1.0);
    final next = (duration * fraction.value).inSeconds;
    if (next != _second) setState(() => _second = next);
  }

  void _stop() {
    if (ticker.isActive) ticker.stop();
    _frame = Duration.zero;
    _sampleFrame = Duration.zero;
    _correction = 0;
  }

  void _sync() {
    if (!mounted || !_active || _scrubbing) return;
    final current = value;
    if (current == null ||
        !current.isPlaying ||
        current.isBuffering ||
        current.isCompleted ||
        current.hasError ||
        duration <= Duration.zero ||
        !_visible) {
      _stop();
      _sample = current?.position ?? Duration.zero;
      _display(_ratio(_sample));
      return;
    }
    if (ticker.isActive && current.position == _sample) {
      if (current.playbackSpeed != _rate) {
        // A rate change only applies to future frames, not the whole sample interval.
        _anchor = duration * fraction.value;
        _sampleFrame = _frame;
        _correction = 0;
        _rate = current.playbackSpeed;
      }
      return;
    }
    _sampleFrame = _frame;
    _rate = current.playbackSpeed;
    _anchor = _sample = current.position;
    final actual = _ratio(_sample);
    // Ease out small clock discrepancies over one sample. A seek snaps immediately.
    final difference = fraction.value - actual;
    if (!ticker.isActive ||
        (difference * duration.inMilliseconds).abs() > 160) {
      _display(actual);
      _correction = 0;
    } else {
      _correction = difference;
    }
    if (!ticker.isActive) ticker.start();
  }

  void _tick(Duration elapsed) {
    _frame = elapsed;
    final age = elapsed - _sampleFrame;
    // Never let a stalled platform clock drift indefinitely.
    if (age > const Duration(milliseconds: 250)) {
      _stop();
      return;
    }
    final predicted = _anchor + age * _rate;
    final weight = (1 - age.inMicroseconds / 100000).clamp(0.0, 1.0);
    _display(
      math.max(fraction.value, _ratio(predicted) + _correction * weight),
    );
  }

  void _drag(double position) {
    _stop();
    _scrubbing = true;
    _seekId++;
    _display(position);
  }

  Future<void> _seek(double position) async {
    final player = widget.player;
    if (player == null) return;
    _drag(position);
    final id = _seekId;
    try {
      await player.seekTo(duration * position);
    } finally {
      if (mounted && id == _seekId) {
        _scrubbing = false;
        _sync();
      }
    }
  }

  @override
  void dispose() {
    widget.player?.removeListener(_sync);
    ticker.dispose();
    fraction.dispose();
    super.dispose();
  }

  String _clock(int seconds) =>
      '${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, '0')}';

  @override
  Widget build(BuildContext context) {
    final ready =
        value?.isInitialized == true &&
        duration > Duration.zero &&
        value?.hasError == false;
    final style = TextStyle(
      fontSize: 12,
      height: 1.2,
      color: context.secondary,
      fontFeatures: const [FontFeature.tabularFigures()],
    );
    final time = _clock(_second);
    final total = ready ? _clock(duration.inSeconds) : '';
    final track = RepaintBoundary(
      child: SizedBox(
        height: widget.video ? 44 : 30,
        child: CustomPaint(
          painter: PeakPainter(widget.peaks, fraction, context.ink),
          // Keep the platform slider's gestures and semantics, with no native chrome.
          child: Opacity(
            opacity: 0,
            alwaysIncludeSemantics: true,
            child: SliderTheme(
              data: SliderTheme.of(context).copyWith(
                thumbShape: SliderComponentShape.noThumb,
                overlayShape: SliderComponentShape.noOverlay,
              ),
              child: Slider(
                padding: EdgeInsets.zero,
                value: fraction.value,
                label: context.tr('播放进度', 'Playback position'),
                semanticFormatterCallback: (v) =>
                    _clock((duration * v).inSeconds),
                onChangeStart: ready ? _drag : null,
                onChanged: ready ? _drag : null,
                onChangeEnd: ready ? _seek : null,
              ),
            ),
          ),
        ),
      ),
    );
    if (widget.video) {
      return LayoutBuilder(
        builder: (context, constraints) {
          final timeWidth = math.min(constraints.maxWidth * .54, 78.0);
          return Row(
            children: [
              Expanded(child: track),
              const SizedBox(width: 8),
              SizedBox(
                width: timeWidth,
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    ready ? '$time / $total' : time,
                    style: style,
                    maxLines: 1,
                  ),
                ),
              ),
            ],
          );
        },
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        track,
        SizedBox(
          height: 19,
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Flexible(
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(time, style: style),
                ),
              ),
              Flexible(
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(total, style: style),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
