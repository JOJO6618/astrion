import 'dart:math' as math;

import 'package:flutter/widgets.dart';

/// The glass and its backdrop must agree on the horizontal bounds.
const composerSideInset = 22.0;

/// Let the glass sample the transcript down to its rounded lower edge.
class ComposerEdge extends CustomClipper<Path> {
  ComposerEdge(this.geometry, this.bottom, this.blocked, {this.reveal = 1})
    : super(reclip: geometry);

  final double reveal;
  final ValueNotifier<(double, double)> geometry;
  final double bottom;
  final double blocked;

  @override
  Path getClip(Size size) {
    final (height, radius) = geometry.value;
    final base = size.height - bottom;
    final clip = Path();
    if (base <= 0 || size.isEmpty) return clip;
    final side = math.min(composerSideInset, size.width / 2);
    final field = Rect.fromLTRB(
      side,
      base - height * reveal,
      size.width - side,
      base,
    );
    final r = math.min(radius, field.shortestSide / 2);
    // Full-width paint ends at the lower arcs' vertical tangents. While an
    // approval is visible, leave its strip clear without blanking the glass.
    final limit = blocked > 0 ? field.top - blocked : base - r;
    if (limit > 0) clip.addRect(Rect.fromLTWH(0, 0, size.width, limit));
    // The default non-zero fill joins the two clockwise contours. Only the
    // lower corners and the horizontal bottom edge extend below the gutters.
    if (!field.isEmpty) {
      clip.addRRect(RRect.fromRectAndRadius(field, Radius.circular(r)));
    }
    return clip;
  }

  @override
  bool shouldReclip(ComposerEdge oldClipper) =>
      oldClipper.bottom != bottom ||
      oldClipper.reveal != reveal ||
      oldClipper.blocked != blocked ||
      oldClipper.geometry != geometry;
}
