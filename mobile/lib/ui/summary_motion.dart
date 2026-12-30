import 'dart:async';
import 'package:flutter/material.dart';
import '../data/conversations.dart';
import 'ios_caption_light.dart';
import 'ios_surface.dart';
import 'style.dart';

/// Stationary text with a single band of changing brightness.
class CaptionSweep extends StatelessWidget {
  const CaptionSweep({
    super.key,
    required this.position,
    required this.ink,
    required this.highlight,
    required this.child,
  });
  final double position;
  final Color ink, highlight;
  final Widget child;

  @override
  Widget build(BuildContext context) => ShaderMask(
    key: const ValueKey('summary-sweep'),
    blendMode: BlendMode.srcIn,
    shaderCallback: (rect) {
      final x = (rect.width + 118) * position - 59;
      return LinearGradient(
        colors: [ink, highlight, ink],
      ).createShader(Rect.fromLTWH(x - 48, 0, 96, rect.height));
    },
    child: child,
  );
}

/// An active tool keeps its place when it acquires a result or becomes a
/// group. Only the caption rolls. Historical rows start in their final state.
class SummaryMotion extends StatefulWidget {
  const SummaryMotion({
    super.key,
    required this.item,
    required this.label,
    required this.live,
    required this.accessory,
  });
  final ChatItem item;
  final String label;
  final bool live;
  final Widget accessory;
  @override
  State<SummaryMotion> createState() => _SummaryMotionState();
}

class _SummaryMotionState extends State<SummaryMotion>
    with TickerProviderStateMixin {
  // Same cadence as static/src/composables/useSummaryToolReel.ts.
  static const cadence = Duration(milliseconds: 1450);
  late final sweep = AnimationController(vsync: this, duration: cadence);
  late final roll = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 690),
    value: 1,
  );
  late final enter = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 245),
    value: 1,
  );
  late final running = AnimationController(vsync: this, duration: quick);
  int index = 0;
  String previous = '', caption = '';
  bool muted = false, initialized = false;
  Timer? reel;
  List<ChatItem> batch = const [];
  ChatItem? get current => batch.isEmpty ? null : batch[index % batch.length];

  // A group can include completed tools and earlier reasoning. Only cycle
  // through the current parallel calls, never replay the earlier steps.
  void refreshBatch() {
    final steps = widget.item.children;
    final last = steps.lastOrNull;
    final prior = current?.id;
    final end = batch.lastOrNull?.id;
    if (!widget.live || widget.item.role != 'toolGroup' || last == null) {
      batch = const [];
    } else if (last.role == 'thinking') {
      batch = [last];
    } else {
      batch = steps.reversed
          .takeWhile((s) => s.role == 'tool')
          .where((s) => s.streaming)
          .toList()
          .reversed
          .toList();
    }
    final i = batch.indexWhere((s) => s.id == prior);
    if (end != batch.lastOrNull?.id || i < 0) {
      index = batch.isEmpty ? 0 : batch.length - 1;
      reel?.cancel();
      reel = null;
    } else {
      index = i;
    }
  }

  String get title {
    // Completed calls can stay live until the first visible answer block.
    // Keep a caption through that gap, including with reduced motion.
    if (!widget.live || widget.item.role != 'toolGroup') return widget.label;
    final child = current ?? widget.item.children.lastOrNull;
    if (child == null) return widget.label;
    if (child.label?.isNotEmpty == true) return child.label!;
    if (child.role == 'thinking') return context.tr('思考过程', 'Reasoning');
    return context.tr('工具调用', 'Tool');
  }

  void updateCaption() {
    final next = title;
    if (next == caption) return;
    previous = caption;
    caption = next;
    if (muted || previous.isEmpty) {
      roll.value = 1;
    } else {
      roll.forward(from: 0);
    }
  }

  void reconcile() {
    refreshBatch();
    if (!widget.live || muted) {
      reel?.cancel();
      reel = null;
      if (muted) {
        running.value = 0;
        enter.value = 1;
        roll.value = 1;
        sweep.stop();
      } else if (running.status != AnimationStatus.reverse &&
          !running.isDismissed) {
        running.reverse();
      }
    } else {
      if (!initialized) enter.forward(from: 0);
      if (!IosSurface.available && !sweep.isAnimating) sweep.repeat();
      if (running.status != AnimationStatus.forward && !running.isCompleted) {
        running.forward();
      }
      if (batch.length > 1) {
        reel ??= Timer.periodic(cadence, (_) {
          if (!mounted || batch.isEmpty || !TickerMode.of(context)) return;
          setState(() {
            index = (index + 1) % batch.length;
            updateCaption();
          });
        });
      } else {
        reel?.cancel();
        reel = null;
      }
    }
    updateCaption();
    initialized = true;
  }

  @override
  void initState() {
    super.initState();
    running.addStatusListener((status) {
      if (status == AnimationStatus.dismissed) sweep.stop();
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    muted = context.still;
    reconcile();
  }

  @override
  void didUpdateWidget(SummaryMotion oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.id != widget.item.id) {
      previous = caption = '';
      index = 0;
      initialized = false;
    }
    reconcile();
  }

  @override
  void dispose() {
    reel?.cancel();
    enter.dispose();
    roll.dispose();
    running.dispose();
    sweep.dispose();
    super.dispose();
  }

  Widget rolling(BuildContext context, Color ink) {
    final textStyle = TextStyle(
      color: ink,
      fontSize: 15.5,
      height: 1.38,
      fontWeight: FontWeight.w400,
    );
    Text single(String text) => Text(
      text,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: textStyle,
    );
    final light = IosSurface.available && widget.live && !muted;
    final title = single(caption);
    return ClipRect(
      child: AnimatedBuilder(
        animation: roll,
        child: light
            ? IosCaptionLight(
                label: title,
                highlight: context.ink,
                duration: cadence,
              )
            : title,
        builder: (context, child) {
          if (roll.isCompleted && !light) return child!;
          final t = roll.value;
          const peak = 520 / 690;
          final y = t < peak
              ? 28 * settle.transform(t / peak)
              : 28 - 2 * Curves.easeOut.transform((t - peak) / (1 - peak));
          return Stack(
            alignment: Alignment.centerLeft,
            clipBehavior: Clip.none,
            children: [
              if (!roll.isCompleted)
                Opacity(
                  opacity: (1 - t * 2.6).clamp(0, 1).toDouble(),
                  child: Transform.translate(
                    offset: Offset(0, -y),
                    child: single(previous),
                  ),
                ),
              Transform.translate(
                key: const ValueKey('current-caption'),
                offset: Offset(0, 26 - y),
                child: Opacity(
                  opacity: (t * 2.8).clamp(0, 1).toDouble(),
                  child: child,
                ),
              ),
            ],
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ink = context.secondary;
    final label = rolling(context, ink);
    return Semantics(
      label: caption,
      child: ExcludeSemantics(
        child: AnimatedBuilder(
          animation: enter,
          builder: (context, body) {
            final p = settle.transform(enter.value);
            return Transform.translate(
              offset: Offset(0, (1 - p) * 7),
              child: Opacity(opacity: p, child: body),
            );
          },
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: IosSurface.available
                    ? label
                    : AnimatedBuilder(
                        animation: Listenable.merge([sweep, running]),
                        child: label,
                        builder: (ctx, content) {
                          if (running.isDismissed) return content!;
                          final position = sweep.value;
                          final highlight = Color.lerp(
                            ink,
                            context.ink,
                            running.value,
                          )!;
                          return CaptionSweep(
                            position: position,
                            ink: ink,
                            highlight: highlight,
                            child: content!,
                          );
                        },
                      ),
              ),
              if (!widget.live) ...[const SizedBox(width: 5), widget.accessory],
            ],
          ),
        ),
      ),
    );
  }
}
