import 'dart:math' as math;
import 'dart:ui' show lerpDouble;
import 'package:flutter/material.dart';
import 'style.dart';

// Normalized coordinates of the two independent axes of the launch. Smooth
// Hermite interpolation preserves the shallow start and the long settling tail
// on 60/90/120 Hz screens without quantizing frame times to 30 Hz.
const _horizontal = [
  0.0,
  .371,
  .70,
  .87,
  .934,
  .976,
  .99,
  .994,
  .996,
  .998,
  1.0,
  1.0,
  1.0,
  1.0,
  1.0,
  1.0,
];
const _vertical = [
  0.0,
  .063,
  .262,
  .489,
  .670,
  .790,
  .856,
  .902,
  .934,
  .953,
  .970,
  .981,
  .988,
  .993,
  .997,
  1.0,
];
double _travel(List<double> points, double t) {
  final at = (points.length - 1) * t;
  final index = at.floor();
  if (index >= points.length - 1) return 1;
  final next = points[index + 1];
  final start = points[index];
  final m = (next - points[math.max(index - 1, 0)]) * .5;
  final n = (points[math.min(index + 2, points.length - 1)] - start) * .5;
  final f = at - index;
  return (start +
          (next - start) * f * f * (3 - 2 * f) +
          m * f * (1 - f) * (1 - f) -
          n * f * f * (1 - f))
      .clamp(start, next);
}

/// The transcript has already laid out the real bubble, including wrapping.
/// Track its live destination as the keyboard and bottom dock move.
class MessageFlight extends StatefulWidget {
  const MessageFlight({
    super.key,
    required this.start,
    required this.end,
    required this.text,
    required this.settled,
  });
  final Rect start;
  final GlobalKey end;
  final String text;
  final VoidCallback settled;
  @override
  State<MessageFlight> createState() => _MessageFlightState();
}

class _MessageFlightState extends State<MessageFlight>
    with SingleTickerProviderStateMixin {
  late final AnimationController progress;
  Rect? destination;
  @override
  void initState() {
    super.initState();
    progress = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 500),
    );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      destination = bounds(widget.end);
      if (destination == null || context.still) {
        widget.settled();
        return;
      }
      progress.forward().whenComplete(() {
        if (mounted) widget.settled();
      });
    });
  }

  @override
  void dispose() {
    progress.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final start = widget.start;
    return Positioned.fill(
      child: IgnorePointer(
        child: AnimatedBuilder(
          animation: progress,
          builder: (context, _) {
            final t = progress.value;
            final aim = bounds(widget.end) ?? destination;
            final end = aim ?? start.inflate(10);
            final dx = _travel(_horizontal, t);
            final dy = _travel(_vertical, t);
            final fade = const Interval(
              .23,
              .62,
              curve: Curves.easeInOut,
            ).transform(t);
            final x = lerpDouble(start.left - 15, end.left, dx)!;
            final y = lerpDouble(start.top - 10, end.top, dy)!;
            final width = lerpDouble(
              math.min(
                start.width + 30,
                MediaQuery.sizeOf(context).width - x - 8,
              ),
              end.width,
              dx,
            )!;
            final height = lerpDouble(start.height + 20, end.height, dy)!;
            return Stack(
              children: [
                Positioned(
                  left: x,
                  top: y,
                  width: math.max(1, width),
                  height: height,
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(23),
                    child: ColoredBox(
                      color: context.bubble.withValues(alpha: fade),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 15,
                          vertical: 10,
                        ),
                        child: OverflowBox(
                          alignment: Alignment.topLeft,
                          maxHeight: double.infinity,
                          child: Text(
                            widget.text,
                            style: TextStyle(
                              fontSize: 16,
                              height: 1.42,
                              letterSpacing: -.17,
                              color: Color.lerp(
                                context.ink,
                                context.bubbleInk,
                                fade,
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}
