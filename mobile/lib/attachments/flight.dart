import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:cross_file/cross_file.dart';
import 'package:flutter/widgets.dart';

import '../data/entities.dart';

const uploadPhotoSize = 71.0;

/// Read the source after validation, while the picker is still mounted.
typedef ImportMedia =
    Future<void> Function(
      Future<List<XFile>> Function() choose, {
      List<GlobalKey> sources,
    });

Rect? _frame(GlobalKey? key) {
  final box = key?.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached || !box.hasSize) return null;
  final rect = MatrixUtils.transformRect(
    box.getTransformTo(null),
    Offset.zero & box.size,
  );
  return rect.isFinite && !rect.isEmpty ? rect : null;
}

class _Photo {
  _Photo(this.start, this.image, this.visible);
  final Rect start;
  final ImageProvider image;
  final bool visible;
  final target = GlobalKey();
  double? _y;
  double _progress = 0;

  // Re-aim only the remaining distance when an IME changes height.
  double advance(double goal, double progress, double lowestCenter) {
    if (progress >= 1) return goal;
    final y = _y ?? start.center.dy;
    final fraction = (progress - _progress) / (1 - _progress);
    _progress = progress;
    final next = y + (goal - y) * fraction;
    // A rapidly rising keyboard can reach a lower tile during the scale lead.
    // Carry its center forward from the visible position, never back down.
    return _y = math.min(next, math.max(goal, lowestCenter));
  }
}

/// Owned by the closing picker. Keys only live for this one selection.
class AttachmentFlight {
  AttachmentFlight({
    required List<PickedFile> files,
    required List<GlobalKey> sources,
    required this.panel,
    required this.camera,
    this.coveredComposer = false,
    this.coveredTask = false,
    required this.animation,
    required this.finished,
  }) {
    for (final (index, file) in files.indexed) {
      final key = sources[index];
      final frame = _frame(key);
      final source = key.currentWidget;
      if (!file.image && !(file.video && source is Image)) continue;
      final visible = frame != null && frame.overlaps(panel);
      // A previously selected cell may have scrolled out of the lazy grid.
      // Bring it through the tray edge instead of inventing an on-screen tile.
      _photos[file] = _Photo(
        visible
            ? frame
            : Rect.fromCenter(
                center: panel.topCenter,
                width: uploadPhotoSize,
                height: uploadPhotoSize,
              ),
        source is Image
            ? source.image
            : ResizeImage(MemoryImage(file.bytes), width: 216),
        visible,
      );
    }
  }

  // The native controller owns the images and display link. Only reserve the
  // matching composer tiles until UIKit acknowledges the handoff.
  AttachmentFlight.native(List<PickedFile> files, this.finished)
    : panel = Rect.zero,
      camera = false,
      coveredComposer = false,
      coveredTask = false,
      animation = const AlwaysStoppedAnimation<double>(1) {
    for (final file in files) {
      if (file.image || file.video) _nativeTargets[file] = GlobalKey();
    }
  }

  final Rect panel;
  final bool camera;
  final bool coveredComposer, coveredTask;
  final Animation<double> animation;
  final Future<void> finished;
  GlobalKey? strip;
  final _photos = <PickedFile, _Photo>{};
  final _nativeTargets = <PickedFile, GlobalKey>{};
  GlobalKey? target(PickedFile file) =>
      _nativeTargets[file] ?? _photos[file]?.target;

  // The page owns dock/keyboard travel. The composer owns its expanding rows.
  double keyboardLift = 0, composerGrowth = 0;
  double keyboardTop = double.infinity;
  bool hasKeyboard = false;
  static const _lead = 70 / 410;
  static const _landing = .95;
  double? _verticalStart;
  double _lastFrame = 0;
  double? _previousTop;

  // The system keyboard keeps moving while Flutter composites the frame.
  // After the scale lead, reserve one observed step, bounded by the target.
  double _visibleBottom(double t) {
    final top = keyboardTop;
    final previous = _previousTop;
    _previousTop = top.isFinite ? top : null;
    if (previous == null || !hasKeyboard || t <= _lead) return top - 4;
    final rise = (previous - top).clamp(0.0, math.max(0.0, keyboardLift));
    return top - 4 - rise;
  }

  Simulation transition() => _FlightClock(this);

  // Keep an already covered UIKit surface out of the initial composite
  // while the camera still shrinks or the gallery fades underneath it.
  bool get keepComposerCovered => coveredComposer && galleryOpacity > 0;
  bool get keepTaskCovered => coveredTask && galleryOpacity > 0;
  double get galleryOpacity =>
      (1 - (1 - animation.value) / (110 / 410)).clamp(0.0, 1.0);

  // Leave room to adjust before a candidate bar changes the destination.
  double _travel(double t, double begin) => const Cubic(
    .42,
    0,
    .40,
    1,
  ).transform(((t - begin) / (_landing - begin)).clamp(0.0, 1.0));

  double _verticalTravel(double t) {
    // Start horizontally first if no keyboard destination has arrived.
    // A hardware keyboard must still land without waiting for an IME event.
    const latest = 160 / 410;
    if (hasKeyboard || t >= latest) {
      _verticalStart ??= hasKeyboard ? _lastFrame.clamp(_lead, latest) : latest;
    }
    _lastFrame = t;
    return _verticalStart == null ? 0 : _travel(t, _verticalStart!);
  }

  // The projected center stays fixed even when the keyboard is still moving
  // after the photo has landed. A cancelled keyboard must relinquish the
  // projection gradually before the route's hard deadline.
  double _timeoutProgress = 0;
  Offset _projection(double t) {
    final settle = const Interval(_landing, 1).transform(t);
    final release = math.max(settle, _timeoutProgress);
    return Offset(0, -(keyboardLift + composerGrowth) * (1 - release));
  }

  Widget build(BuildContext context) => IgnorePointer(
    child: AnimatedBuilder(
      animation: animation,
      builder: (_, _) {
        final t = 1 - animation.value;
        final progress = const Cubic(.28, .74, .22, 1).transform(t);
        return ClipRect(
          clipper: _Bounds(this, t),
          child: Flow(
            delegate: _Positions(this, t),
            children: [
              for (final (i, photo) in _photos.values.indexed)
                SizedBox.fromSize(
                  size: Size.lerp(
                    photo.start.size,
                    const Size.square(uploadPhotoSize),
                    progress,
                  ),
                  child: Opacity(
                    opacity: photo.visible ? 1 : (t * 5).clamp(0, 1),
                    child: ClipRRect(
                      key: ValueKey('attachment-flight-$i'),
                      borderRadius: BorderRadius.circular(
                        lerpDouble(camera ? 40 : 2, 14, progress)!,
                      ),
                      child: Image(
                        image: photo.image,
                        fit: BoxFit.cover,
                        errorBuilder: (_, _, _) => const SizedBox.shrink(),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        );
      },
    ),
  );
}

// During keyboard movement the two routes can lay out in either order.
// Resolve positions at paint time, after both have their current geometry.
class _Positions extends FlowDelegate {
  _Positions(this.flight, this.t);
  final AttachmentFlight flight;
  final double t;

  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints constraints) =>
      constraints.loosen();

  @override
  void paintChildren(FlowPaintingContext context) {
    final horizontal = flight._travel(t, AttachmentFlight._lead);
    final vertical = flight._verticalTravel(t);
    final projection = flight._projection(t);
    final bottom = flight._visibleBottom(t);
    for (final (i, photo) in flight._photos.values.indexed) {
      final end = _frame(photo.target);
      if (end == null && t > 0) continue;
      final goal = (end?.center ?? photo.start.center) + projection;
      final size = context.getChildSize(i)!;
      // Keep the entire picture above the system keyboard. A full-size camera
      // preview can require additional shrinkage to avoid passing its goal.
      final scale = ((bottom - goal.dy) * 2 / size.height)
          .clamp(math.min(1.0, uploadPhotoSize / size.height), 1.0)
          .toDouble();
      final center = Offset(
        lerpDouble(photo.start.center.dx, goal.dx, horizontal)!,
        photo.advance(goal.dy, vertical, bottom - size.height * scale / 2),
      );
      final offset = center - size.center(Offset.zero) * scale;
      context.paintChild(
        i,
        transform: Matrix4.translationValues(offset.dx, offset.dy, 0)
          ..scaleByDouble(scale, scale, 1, 1),
      );
    }
  }

  @override
  bool shouldRepaint(_Positions oldDelegate) => true;
}

class _Bounds extends CustomClipper<Rect> {
  const _Bounds(this.flight, this.t);
  final AttachmentFlight flight;
  final double t;
  @override
  Rect getClip(Size size) {
    final screen = Offset.zero & size;
    return t < .5
        ? Rect.lerp(flight.panel, screen, (t * 6).clamp(0, 1))!
        : Rect.lerp(
            screen,
            _frame(flight.strip)?.shift(flight._projection(t)) ?? screen,
            ((t - .55) / .4).clamp(0, 1),
          )!;
  }

  @override
  bool shouldReclip(_Bounds oldClipper) => true;
}

/// Normally 410 ms. Hold the final handoff for a slow keyboard, with a hard
/// deadline so a cancelled IME cannot keep the popup alive.
class _FlightClock extends Simulation {
  _FlightClock(this.flight);
  final AttachmentFlight flight;
  static const _duration = .410;
  double _last = 0, _elapsed = 0;

  // Hold only after both travel curves have ended. Braking before that
  // point and resuming at full speed causes a second, visible movement.
  static const _handoff = _duration * AttachmentFlight._landing;
  static const _deadline = _duration + .250;
  bool get _waiting => flight.keyboardLift.abs() > .01 && _elapsed <= _handoff;

  @override
  double x(double time) {
    if (time > _last) {
      // A cold keyboard can consume a whole frame before the first paint.
      // Never spend the scale-only lead on invisible layout work.
      final step = (time - _last).clamp(0.0, _last == 0 ? 1 / 60 : 1 / 30);
      _last = time;
      flight._timeoutProgress = Curves.easeInOut.transform(
        ((time - (_deadline - .100)) / .100).clamp(0.0, 1.0),
      );
      final next = math.min(_elapsed + step, _waiting ? _handoff : _duration);
      _elapsed = math.max(next, (time - .250).clamp(0.0, _duration));
    }
    return 1 - _elapsed / _duration;
  }

  @override
  double dx(double time) =>
      _elapsed >= _duration || (_waiting && _elapsed == _handoff)
      ? 0
      : -1 / _duration;

  @override
  bool isDone(double time) => x(time) <= 0;
}
