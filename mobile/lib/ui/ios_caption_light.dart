import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'ios_surface.dart';
import 'style.dart';

/// Keep text layout, ellipsis and semantics in Flutter. A transparent Core
/// Animation strip follows the alpha of this one label, never the whole page.
class IosCaptionLight extends StatefulWidget {
  const IosCaptionLight({
    super.key,
    required this.label,
    required this.highlight,
    required this.duration,
  });

  final Text label;
  final Color highlight;
  final Duration duration;

  @override
  State<IosCaptionLight> createState() => _IosCaptionLightState();
}

class _IosCaptionLightState extends State<IosCaptionLight> {
  Uint8List? mask;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!TickerMode.of(context) || MaterialCapture.of(context)) mask = null;
  }

  @override
  void didUpdateWidget(IosCaptionLight oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.label.data != widget.label.data ||
        oldWidget.label.style != widget.label.style) {
      mask = null;
    }
  }

  void _ready(Uint8List bytes) {
    if (mounted) setState(() => mask = bytes);
  }

  @override
  Widget build(BuildContext context) {
    if (!TickerMode.of(context) || MaterialCapture.of(context)) {
      return widget.label;
    }
    return Stack(
      fit: StackFit.passthrough,
      children: [
        _GlyphBoundary(
          key: ValueKey(widget.label.data),
          ratio: MediaQuery.devicePixelRatioOf(context),
          onReady: _ready,
          child: widget.label,
        ),
        if (mask case final bytes?)
          Positioned.fill(
            child: IosSurface(
              kind: SurfaceKind.sweep,
              dark: context.dark,
              tint: widget.highlight,
              effect: {
                'mask': bytes,
                'durationMs': widget.duration.inMilliseconds,
              },
            ),
          ),
      ],
    );
  }
}

class _GlyphBoundary extends SingleChildRenderObjectWidget {
  const _GlyphBoundary({
    required super.key,
    required this.ratio,
    required this.onReady,
    required super.child,
  });
  final double ratio;
  final ValueChanged<Uint8List> onReady;

  @override
  _GlyphLayer createRenderObject(BuildContext context) =>
      _GlyphLayer(ratio, onReady);

  @override
  void updateRenderObject(BuildContext context, _GlyphLayer renderObject) {
    renderObject.onReady = onReady;
    if (renderObject.ratio != ratio) {
      renderObject.ratio = ratio;
      renderObject.markNeedsPaint();
    }
  }
}

/// Capture on actual glyph changes, including reflow and late font loads.
/// Moving or fading a cached paragraph does not repaint this boundary.
class _GlyphLayer extends RenderRepaintBoundary {
  _GlyphLayer(this.ratio, this.onReady);
  double ratio;
  ValueChanged<Uint8List> onReady;
  int _revision = 0;

  @override
  void paint(PaintingContext context, Offset offset) {
    super.paint(context, offset);
    final owner = ++_revision;
    if (size.isEmpty) return;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!attached || owner != _revision || layer == null) return;
      ui.Image? image;
      try {
        image = await toImage(pixelRatio: ratio);
        if (!attached || owner != _revision) return;
        final data = await image.toByteData(format: ui.ImageByteFormat.png);
        if (data != null && attached && owner == _revision) {
          onReady(
            data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
          );
        }
      } on Exception catch (error, stack) {
        // A lost surface must not take the underlying Flutter text with it.
        if (!attached || owner != _revision) return;
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: error,
            stack: stack,
            library: 'Astrion caption mask',
            silent: true,
          ),
        );
      } finally {
        image?.dispose();
      }
    });
  }

  @override
  void detach() {
    _revision++;
    super.detach();
  }
}
