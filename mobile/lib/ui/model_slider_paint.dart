part of 'model_slider.dart';

const _railY = 22.0;

class _Spring {
  double value = 0, velocity = 0, target = 0;
  double _k = 380, _damping = 30;

  void snap(double x) {
    value = target = x;
    velocity = 0;
  }

  void aim(double x, double k, double damping) {
    target = x;
    _k = k;
    _damping = damping;
  }

  bool step(double dt) {
    if ((target - value).abs() < .0005 && velocity.abs() < .005) {
      snap(target);
      return false;
    }
    // Substeps keep the liquid bridge stable on a slower display.
    final h = dt / 4;
    for (var i = 0; i < 4; i++) {
      velocity += (_k * (target - value) - _damping * velocity) * h;
      value += velocity * h;
    }
    return true;
  }
}

// The track repaints directly from these values. A drag does not cause
// list layout or conversation updates until a new level is committed.
class _SliderMotion extends ChangeNotifier {
  final drop = _Spring(),
      lateral = _Spring(),
      rim = _Spring(),
      jiggle = _Spring();
  double position = 0;
  double _start = 0, _end = 0, _over = 0, _elapsed = 1;
  bool detached = false, _spreading = false;

  void moveTo(double x, double width) {
    if (position == x) {
      _elapsed = 1;
      return;
    }
    _start = position;
    _end = x;
    _over =
        x +
        (x - position).sign * math.min((x - position).abs() * .05, 3 / width);
    _elapsed = 0;
  }

  void follow(double x) {
    _elapsed = 1;
    position = x;
    notifyListeners();
  }

  void pull(Offset delta, bool enabled, bool armed) {
    _spreading = false;
    final depth = math.max(0.0, delta.dy);
    final distance = 64 * (1 - math.exp(-depth / 64));
    final progress = math.min(1.0, depth / 50);
    final reach = math.min(1.0, distance / 22);
    drop.aim(distance, 700, 50);
    lateral.aim(
      (delta.dx * .55).clamp(-38, 38) * reach * reach * (3 - 2 * reach),
      600,
      44,
    );
    if (enabled) rim.aim(1 - .3 * progress - (armed ? .06 : 0), 500, 40);
    if (armed && !detached) {
      detached = true;
      jiggle.velocity += 10;
    }
  }

  void release(bool enabled) {
    lateral.aim(0, 420, 20);
    drop.aim(0, 460, 19);
    rim.aim(enabled ? 1 : 0, 260, 18);
  }

  void wrap(bool selected) {
    _spreading = selected && drop.value > 6;
    if (_spreading) {
      drop.aim(12, 520, 22);
    } else {
      rim.aim(selected ? 1 : 0, selected ? 170 : 240, selected ? 19 : 26);
      drop.aim(0, 300, 24);
    }
    lateral.aim(0, 380, 24);
    jiggle.velocity += selected ? 7 : -6;
  }

  bool advance(double seconds) {
    final dt = math.min(seconds, 1 / 30);
    var moving = false;
    if (_elapsed < .34) {
      _elapsed += dt;
      position = _elapsed < .24
          ? ui.lerpDouble(
              _start,
              _over,
              Curves.easeOutCubic.transform(_elapsed / .24),
            )!
          : ui.lerpDouble(
              _over,
              _end,
              Curves.easeOut.transform(((_elapsed - .24) / .10).clamp(0, 1)),
            )!;
      moving = true;
    }
    for (final s in [drop, lateral, rim, jiggle]) {
      if (s.step(dt)) moving = true;
    }
    if (_spreading && drop.value < 15) {
      _spreading = false;
      rim.aim(1, 170, 19);
      drop.aim(0, 450, 25);
      jiggle.velocity -= 9;
      moving = true;
    }
    if (detached && drop.value < 20 && drop.target < 25) {
      detached = false;
      jiggle.velocity -= 6;
    }
    notifyListeners();
    return moving;
  }

  void finish() {
    if (_elapsed < .34) position = _end;
    _elapsed = 1;
    if (_spreading) {
      _spreading = false;
      rim.snap(1);
      drop.snap(0);
    }
    for (final s in [drop, lateral, rim, jiggle]) {
      s.snap(s.target);
    }
    if (drop.value < 1) detached = false;
    notifyListeners();
  }
}

class _EffortPainter extends CustomPainter {
  _EffortPainter({
    required this.motion,
    required this.color,
    required this.surface,
    required this.selected,
    required this.track,
    required this.dimmed,
    required this.levels,
    this.dropOnly = false,
  }) : super(repaint: motion);

  final _SliderMotion motion;
  final Color color, surface, selected, track;
  final bool dimmed, dropOnly;
  final int levels;

  @override
  void paint(Canvas canvas, Size size) {
    final width = (size.width - 6) / levels;
    final x = 3 + width * (.5 + motion.position * (levels - 1));
    final rect = Rect.fromLTWH(0, 0, size.width, _railY * 2);
    const radius = Radius.circular(_railY);
    final q = motion.rim.value.clamp(0.0, 1.0);
    final d = (motion.drop.value / 32).clamp(0.0, 1.0);
    final j = motion.jiggle.value.clamp(-1.0, 1.0);
    if (!dropOnly) {
      canvas.drawRRect(
        RRect.fromRectAndRadius(rect, radius),
        Paint()..color = track,
      );
    }
    if (motion.drop.value > 1 && q < .999) {
      _liquid(canvas, rect, Offset(x, _railY + 7), q);
    }
    // On iOS the real segmented control already paints the track and thumb.
    if (dropOnly) return;
    // Automatic effort is supplied by the Host and has no explicit stop.
    // Avoid falsely indicating the last manual value. Keep the thumb visible
    // until the downward gesture has returned to the rail.
    if (dimmed && d < .01) return;
    final bounds = Rect.fromCenter(
      center: Offset(x, _railY + 1.8 * d),
      width: width + 3 * j - 3 * d,
      height: 38 - 2 * j + 3 * d,
    );
    final thumb = RRect.fromRectAndRadius(bounds, radius);
    canvas.drawRRect(
      thumb.shift(const Offset(0, 1.4)),
      Paint()
        ..color = const Color(0x21000000)
        ..maskFilter = const MaskFilter.blur(BlurStyle.normal, 3.5),
    );
    canvas.drawRRect(thumb, Paint()..color = Color.lerp(surface, selected, q)!);
  }

  void _liquid(Canvas canvas, Rect rail, Offset top, double q) {
    final radius = 8 * math.sqrt(1 - q);
    final offset = Offset(
      (top.dx + motion.lateral.value).clamp(11.0, rail.width - 11.0),
      top.dy + math.min(29.0, motion.drop.value * .82),
    );
    final length = (offset - top).distance;
    final paint = Paint()..color = color;
    if (!motion.detached && length > .01) {
      final unit = (offset - top) / length;
      final normal = Offset(-unit.dy, unit.dx);
      final waist = radius * (1 - (length / 40).clamp(0.0, .95));
      final a = top + normal * 9;
      final b = offset + normal * (radius * .9);
      final c = offset - normal * (radius * .9);
      final d = top - normal * 9;
      final middle = Offset.lerp(top, offset, .54)!;
      final v = unit * length * .21;
      final left = middle + normal * waist;
      final right = middle - normal * waist;
      final bridge = Path()
        ..moveTo(a.dx, a.dy)
        ..cubicTo(
          (a + v).dx,
          (a + v).dy,
          (left - v).dx,
          (left - v).dy,
          left.dx,
          left.dy,
        )
        ..cubicTo(
          (left + v).dx,
          (left + v).dy,
          (b - v).dx,
          (b - v).dy,
          b.dx,
          b.dy,
        )
        ..lineTo(c.dx, c.dy)
        ..cubicTo(
          (c - v).dx,
          (c - v).dy,
          (right + v).dx,
          (right + v).dy,
          right.dx,
          right.dy,
        )
        ..cubicTo(
          (right - v).dx,
          (right - v).dy,
          (d + v).dx,
          (d + v).dy,
          d.dx,
          d.dy,
        )
        ..close();
      canvas.drawPath(bridge, paint);
    }
    canvas.drawCircle(offset, radius, paint);
  }

  @override
  bool shouldRepaint(_EffortPainter old) =>
      old.motion != motion ||
      old.color != color ||
      old.track != track ||
      old.dimmed != dimmed ||
      old.dropOnly != dropOnly ||
      old.surface != surface ||
      old.selected != selected ||
      old.levels != levels;
}
