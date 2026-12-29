import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';

import 'web_glyphs.g.dart';
import 'web_icon.dart';

// Inverse sampling in logical pixels, shared geometry with iOS DockMask.
Offset dockSample(Offset point, Rect lens) {
  final d = point - lens.center;
  final radius = lens.height / 2;
  if (radius <= 0) return point;
  final x = math.max(0.0, d.dx.abs() - math.max(0, lens.width / 2 - radius));
  final r2 = (x * x + d.dy * d.dy) / (radius * radius);
  if (r2 >= 1) return point;
  final r = math.sqrt(r2);
  final t = math.min(1.0, (1 - r) / .52);
  final progress = math.min(1.0, lens.center.dx.abs() / 14);
  final strength = progress * progress * (3 - 2 * progress);
  final k = strength * (.115 + .14 * r) * t * t * (3 - 2 * t);
  return point - Offset(d.dx * k, d.dy * k * 1.25);
}

/// Cache the small monochrome vector templates for this button's lifetime.
/// Movement only changes texture coordinates, not layout or the touch target.
class DockGlyph extends StatefulWidget {
  const DockGlyph({
    super.key,
    required this.name,
    required this.size,
    required this.color,
    required this.lens,
  });
  final String name;
  final double size;
  final Color color;
  final Rect lens;

  @override
  State<DockGlyph> createState() => _DockGlyphState();
}

class _DockGlyphState extends State<DockGlyph> {
  final _pictures = <String, ui.Image?>{};
  @override
  void initState() {
    super.initState();
    _prepare(widget.name);
    if (widget.name.startsWith('mobile-home')) {
      _prepare(
        widget.name == 'mobile-home' ? 'mobile-home-fill' : 'mobile-home',
      );
    }
  }

  @override
  void didUpdateWidget(DockGlyph oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.name != oldWidget.name) _prepare(widget.name);
  }

  Future<void> _prepare(String name) async {
    if (_pictures.containsKey(name)) return;
    _pictures[name] = null;
    final info = await vg.loadPicture(SvgStringLoader(webGlyphs[name]!), null);
    try {
      if (!mounted) return;
      const width = 96;
      final scale = width / math.max(info.size.width, info.size.height);
      final recorder = ui.PictureRecorder();
      Canvas(recorder)
        ..translate(
          (width - info.size.width * scale) / 2,
          (width - info.size.height * scale) / 2,
        )
        ..scale(scale)
        ..drawPicture(info.picture);
      final picture = recorder.endRecording();
      final image = picture.toImageSync(width, width);
      picture.dispose();
      setState(() => _pictures[name] = image);
    } finally {
      info.picture.dispose();
    }
  }

  @override
  void dispose() {
    for (final image in _pictures.values) {
      image?.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final image = _pictures[widget.name];
    if (image == null ||
        widget.lens.center.dx.abs() <= .25 ||
        !widget.lens.overlaps(
          Rect.fromCenter(
            center: Offset.zero,
            width: widget.size + 14,
            height: widget.size + 14,
          ),
        )) {
      return WebIcon.named(widget.name, size: widget.size, color: widget.color);
    }
    return CustomPaint(
      size: Size.square(widget.size),
      painter: _GlyphMesh(image, widget.lens, widget.color),
    );
  }
}

class _GlyphMesh extends CustomPainter {
  const _GlyphMesh(this.image, this.lens, this.color);
  final ui.Image image;
  final Rect lens;
  final Color color;
  static const steps = 24;
  static final _triangles = Uint16List.fromList([
    for (var y = 0; y < steps; y++)
      for (var x = 0; x < steps; x++) ..._cell(y * (steps + 1) + x),
  ]);
  static List<int> _cell(int i) => [
    i,
    i + 1,
    i + steps + 1,
    i + 1,
    i + steps + 2,
    i + steps + 1,
  ];

  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final unit = (size.width + 14) / steps;
    final positions = Float32List((steps + 1) * (steps + 1) * 2);
    final uv = Float32List(positions.length);
    final scale = image.width / size.width;
    var i = 0;
    for (var y = 0; y <= steps; y++) {
      for (var x = 0; x <= steps; x++) {
        final point = Offset(x * unit - 7, y * unit - 7);
        final sample = dockSample(point - center, lens) + center;
        positions[i] = point.dx;
        uv[i++] = sample.dx * scale;
        positions[i] = point.dy;
        uv[i++] = sample.dy * scale;
      }
    }
    final vertices = ui.Vertices.raw(
      ui.VertexMode.triangles,
      positions,
      textureCoordinates: uv,
      indices: _triangles,
    );
    final shader = ui.ImageShader(
      image,
      TileMode.decal,
      TileMode.decal,
      Matrix4.identity().storage,
      filterQuality: FilterQuality.low,
    );
    canvas.drawVertices(
      vertices,
      BlendMode.srcOver,
      Paint()
        ..shader = shader
        ..colorFilter = ColorFilter.mode(color, BlendMode.srcIn),
    );
    vertices.dispose();
    shader.dispose();
  }

  @override
  bool shouldRepaint(_GlyphMesh oldDelegate) =>
      oldDelegate.lens != lens ||
      oldDelegate.image != image ||
      oldDelegate.color != color;
}
