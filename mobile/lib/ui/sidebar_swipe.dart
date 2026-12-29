import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

/// Descendant listeners see pointer-down before the enclosing sidebar.
class HorizontalMedia extends StatelessWidget {
  const HorizontalMedia({super.key, required this.child});
  final Widget child;
  static final _pointers = <int>{};
  @override
  Widget build(BuildContext context) => Listener(
    behavior: HitTestBehavior.opaque,
    onPointerDown: (event) => _pointers.add(event.pointer),
    onPointerCancel: (event) => _pointers.remove(event.pointer),
    onPointerUp: (event) => _pointers.remove(event.pointer),
    child: child,
  );
}

/// The horizontal drag callbacks discard dy. Check the original pointer path
/// before claiming the gesture, then keep checking even during a fast fling.
class _SidebarDrag extends HorizontalDragGestureRecognizer {
  late bool Function(Offset position) canStart;
  late VoidCallback restore;
  Offset? _origin;
  bool _rejected = false;

  @override
  bool isPointerAllowed(PointerEvent event) =>
      _origin == null &&
      !HorizontalMedia._pointers.contains(event.pointer) &&
      canStart(event.localPosition) &&
      super.isPointerAllowed(event);

  @override
  void addAllowedPointer(PointerDownEvent event) {
    _origin = event.position;
    _rejected = false;
    super.addAllowedPointer(event);
  }

  @override
  void handleEvent(PointerEvent event) {
    final start = _origin;
    if (!_rejected &&
        start != null &&
        (event is PointerMoveEvent || event is PointerUpEvent)) {
      final delta = event.position - start;
      if (delta.distance >= 10 && delta.dy.abs() * 2 > delta.dx.abs()) {
        _rejected = true;
        restore();
        // Before acceptance the vertical scrollable can still win. Once
        // accepted, the owner ignores further updates through pointer-up.
        resolve(GestureDisposition.rejected);
        if (_origin == null) return;
      }
    }
    super.handleEvent(event);
  }

  @override
  void didStopTrackingLastPointer(int pointer) {
    _origin = null;
    super.didStopTrackingLastPointer(pointer);
  }
}

class SidebarSwipe extends StatefulWidget {
  const SidebarSwipe({
    super.key,
    required this.progress,
    required this.enabled,
    required this.onStart,
    required this.open,
    required this.close,
    required this.child,
  });

  final AnimationController progress;
  final bool enabled;
  final VoidCallback onStart, open, close;
  final Widget child;

  @override
  State<SidebarSwipe> createState() => _SidebarSwipeState();
}

class _SidebarSwipeState extends State<SidebarSwipe> {
  bool? _startedOpen;

  void _restore() {
    final open = _startedOpen;
    if (open == null) return;
    _startedOpen = null;
    if (open) {
      widget.open();
    } else {
      widget.close();
    }
  }

  @override
  Widget build(BuildContext context) {
    final width = MediaQuery.sizeOf(context).width;
    final progress = widget.progress;
    return RawGestureDetector(
      behavior: HitTestBehavior.translucent,
      gestures: {
        _SidebarDrag: GestureRecognizerFactoryWithHandlers<_SidebarDrag>(
          _SidebarDrag.new,
          (drag) {
            drag
              ..onlyAcceptDragOnThreshold = true
              ..canStart = ((point) =>
                  progress.value > 0 ||
                  (widget.enabled && point.dx < width * .6))
              ..restore = _restore
              ..onStart = (_) {
                if (drag._rejected) return;
                _startedOpen = progress.value >= .5;
                widget.onStart();
                progress.stop();
              }
              ..onUpdate = (details) {
                if (_startedOpen == null) return;
                progress.value =
                    (progress.value + details.delta.dx / (width * .74)).clamp(
                      0,
                      1,
                    );
              }
              ..onEnd = (details) {
                if (_startedOpen == null) return;
                _startedOpen = null;
                final v = details.primaryVelocity ?? 0;
                if (v > 320 || (v >= -320 && progress.value > .4)) {
                  widget.open();
                } else {
                  widget.close();
                }
              }
              ..onCancel = _restore;
          },
        ),
      },
      child: widget.child,
    );
  }
}
