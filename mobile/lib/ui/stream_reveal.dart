import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

/// Fade the newly rendered glyphs without rewriting the Markdown source,
/// scheduling fake tokens, or running the parser on each animation frame.
class StreamReveal extends StatefulWidget {
  const StreamReveal({
    super.key,
    required this.source,
    required this.paper,
    required this.child,
  });

  final String source;
  final Color paper;
  final Widget child;

  @override
  State<StreamReveal> createState() => _StreamRevealState();
}

class _StreamRevealState extends State<StreamReveal>
    with SingleTickerProviderStateMixin {
  final _body = GlobalKey();
  final _runs = _TextRuns();
  late final _fade = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 170),
    value: 1,
  );

  @override
  void didUpdateWidget(StreamReveal oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.source == oldWidget.source) return;
    _runs.changed = true;
    if (widget.source.startsWith(oldWidget.source)) {
      _fade.forward(from: 0);
    } else {
      _fade.value = 1;
    }
  }

  @override
  void dispose() {
    _fade.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => CustomPaint(
    foregroundPainter: _RevealPainter(_body, _runs, _fade, widget.paper),
    child: RepaintBoundary(key: _body, child: widget.child),
  );
}

class _TextRuns {
  bool changed = true;
  String? previous;
  final boxes = <Rect>[];

  // Compare the text after Markdown layout. A closing delimiter can restyle
  // an earlier line or remove syntax without inserting any visible glyphs.
  void measure(RenderBox root) {
    final paragraphs = <({int start, int end, RenderParagraph node})>[];
    final text = StringBuffer();
    void scan(RenderObject node) {
      // Code has its own horizontal viewport and animates in its own coordinates.
      if (node is RenderAbstractViewport) return;
      if (node is RenderParagraph) {
        final start = text.length;
        text.write(node.text.toPlainText(includeSemanticsLabels: false));
        paragraphs.add((start: start, end: text.length, node: node));
        return;
      }
      node.visitChildren(scan);
    }

    root.visitChildren(scan);
    final old = previous;
    final next = text.toString();
    previous = next;
    changed = false;
    boxes.clear();
    if (old == null || !next.startsWith(old) || old == next) return;
    for (final run in paragraphs) {
      if (run.end <= old.length || !run.node.hasSize) continue;
      final range = TextSelection(
        baseOffset: (old.length - run.start).clamp(0, run.end - run.start),
        extentOffset: run.end - run.start,
      );
      final transform = run.node.getTransformTo(root);
      for (final box in run.node.getBoxesForSelection(range)) {
        final rect = MatrixUtils.transformRect(transform, box.toRect());
        if (rect.isFinite && !rect.isEmpty) boxes.add(rect);
      }
    }
  }
}

class _RevealPainter extends CustomPainter {
  _RevealPainter(this.body, this.runs, this.fade, this.paper)
    : super(repaint: fade);
  final GlobalKey body;
  final _TextRuns runs;
  final Animation<double> fade;
  final Color paper;

  @override
  bool shouldRepaint(_RevealPainter oldDelegate) =>
      runs.changed || oldDelegate.paper != paper;

  @override
  void paint(Canvas canvas, Size size) {
    if (runs.changed) {
      final root = body.currentContext?.findRenderObject();
      if (root is! RenderBox || !root.hasSize) return;
      runs.measure(root);
    }
    if (fade.isCompleted || runs.boxes.isEmpty) return;
    final paint = Paint()
      ..color = paper.withValues(
        alpha: .65 * (1 - Curves.easeOut.transform(fade.value)),
      );
    for (final box in runs.boxes) {
      canvas.drawRect(box.intersect(Offset.zero & size), paint);
    }
  }
}
