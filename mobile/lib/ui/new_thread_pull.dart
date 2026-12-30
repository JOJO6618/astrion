import 'dart:async';
import 'dart:math' as math;
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'style.dart';

/// Observe the transcript's own scrollable. Nested tool output, the welcome
/// wheel, programmatic jumps and ballistic updates cannot arm this action.
class NewThreadPull extends StatefulWidget {
  const NewThreadPull({
    super.key,
    required this.child,
    required this.controller,
    required this.owner,
    required this.bottom,
    required this.onCreate,
  });
  final Widget child;
  final ScrollController controller;
  final Object owner;
  final double bottom;
  final VoidCallback? onCreate;
  @override
  State<NewThreadPull> createState() => _NewThreadPullState();
}

class _NewThreadPullState extends State<NewThreadPull> {
  static const threshold = 112.0;
  int? pointer;
  double pull = 0;
  double get visiblePull => math.min(pull, threshold * 1.5);
  bool armed = false, committing = false;
  Timer? transition;
  ScrollHoldController? hold;

  @override
  void didUpdateWidget(NewThreadPull oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.owner != widget.owner || widget.onCreate == null) reset();
  }

  void reset() {
    transition?.cancel();
    hold?.cancel();
    hold = null;
    pointer = null;
    pull = 0;
    armed = committing = false;
  }

  @override
  void dispose() {
    reset();
    super.dispose();
  }

  bool observe(ScrollNotification event) {
    if (pointer == null ||
        event.depth != 0 ||
        event.metrics.axis != Axis.vertical ||
        committing ||
        event is! ScrollUpdateNotification ||
        event.dragDetails == null) {
      return false;
    }
    final metrics = event.metrics;
    final extra = math.max(0.0, metrics.pixels - metrics.maxScrollExtent);
    // A retreating keyboard can move the end of the list by hundreds of
    // points between two drag updates. Only credit actual upward drag motion.
    // The current overhang limits that credit, but cannot add to it.
    final finger = math.max(0.0, -event.dragDetails!.delta.dy);
    final delta = math.min(event.scrollDelta ?? 0.0, finger);
    final next = (pull + delta).clamp(0.0, extra);
    if (next == pull) return false;
    final ready = next >= (armed ? threshold - 14 : threshold);
    if (ready && !armed && context.vibrates) HapticFeedback.mediumImpact();
    setState(() {
      pull = next;
      armed = ready;
    });
    return false;
  }

  void release(PointerEvent event) {
    if (pointer != event.pointer) return;
    pointer = null;
    if (!armed ||
        event is PointerCancelEvent ||
        !widget.controller.hasClients ||
        widget.controller.offset - widget.controller.position.maxScrollExtent <
            threshold - 14) {
      if (pull > 0) {
        setState(() => armed = false);
        transition = Timer(
          context.motion(const Duration(milliseconds: 125)),
          () {
            if (mounted && pointer == null) setState(reset);
          },
        );
      }
      return;
    }
    final owner = widget.owner;
    setState(() => committing = true);
    // Let Scrollable finish its pointer-up dispatch before holding the spring.
    scheduleMicrotask(() {
      if (!mounted ||
          !committing ||
          widget.owner != owner ||
          !widget.controller.hasClients) {
        return;
      }
      hold = widget.controller.position.hold(() => hold = null);
    });
    transition = Timer(context.motion(const Duration(milliseconds: 190)), () {
      if (!mounted || !committing || widget.owner != owner) return;
      final create = widget.onCreate;
      setState(reset);
      if (ModalRoute.of(context)?.isCurrent != false) create?.call();
    });
  }

  @override
  Widget build(BuildContext context) {
    final progress = ((pull - 16) / (threshold - 16)).clamp(0.0, 1.0);
    return Stack(
      fit: StackFit.expand,
      children: [
        Listener(
          onPointerDown: (event) {
            if (committing || widget.onCreate == null) return;
            if (pointer == null) {
              if (pull > 0) setState(reset);
              // A gesture that started with onCreate disabled stays ineligible
              // after the keyboard finishes dismissing, until a new down.
              pointer = event.pointer;
            } else {
              setState(reset);
            }
          },
          onPointerCancel: release,
          onPointerUp: release,
          child: NotificationListener<ScrollNotification>(
            onNotification: observe,
            child: widget.child,
          ),
        ),
        if (pull > 16 || committing)
          Positioned(
            left: 0,
            right: 0,
            bottom: widget.bottom + 3,
            child: IgnorePointer(
              child: AnimatedOpacity(
                opacity: committing || pointer == null
                    ? 0
                    : (progress * 2.6).clamp(0, 1),
                duration: context.motion(
                  Duration(
                    milliseconds: committing
                        ? 165
                        : pointer == null
                        ? 115
                        : 0,
                  ),
                ),
                child: Transform.translate(
                  offset: Offset(
                    0,
                    24 * (1 - progress) -
                        math.max(0, visiblePull - threshold) * .35,
                  ),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      SizedBox.square(
                        dimension: 44,
                        child: Center(
                          child: AnimatedSwitcher(
                            duration: context.motion(
                              const Duration(milliseconds: 125),
                            ),
                            transitionBuilder: (child, a) => FadeTransition(
                              opacity: a,
                              child: ScaleTransition(
                                scale: Tween<double>(
                                  begin: .77,
                                  end: 1,
                                ).animate(a),
                                child: child,
                              ),
                            ),
                            child: armed
                                ? DecoratedBox(
                                    key: const ValueKey('pull-new-armed'),
                                    decoration: BoxDecoration(
                                      color: context.tint,
                                      shape: BoxShape.circle,
                                    ),
                                    child: const SizedBox.square(
                                      dimension: 44,
                                      child: Center(
                                        child: WebIcon(
                                          CupertinoIcons.square_pencil,
                                          color: Colors.white,
                                          size: 20,
                                        ),
                                      ),
                                    ),
                                  )
                                : SizedBox.square(
                                    key: const ValueKey('pull-new-ring'),
                                    dimension: 22 + progress * 12,
                                    child: CircularProgressIndicator(
                                      value: progress,
                                      strokeWidth: 2.5,
                                      strokeCap: StrokeCap.round,
                                      color: context.tint,
                                      backgroundColor: context.tint.withValues(
                                        alpha: .2,
                                      ),
                                    ),
                                  ),
                          ),
                        ),
                      ),
                      const SizedBox(height: 5),
                      Text(
                        context.tr('新对话', 'New chat'),
                        style: TextStyle(
                          fontSize: 12,
                          color: context.secondary,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}
