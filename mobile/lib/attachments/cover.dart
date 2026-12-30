import 'package:flutter/widgets.dart';

/// Keep the composer mounted for the first frame of the return animation.
class AttachmentCover extends ValueNotifier<bool> {
  AttachmentCover() : super(false);

  final glassKey = GlobalKey();
  Object? _owner;

  void bind(Object owner) {
    _owner = owner;
    reveal(owner);
  }

  void update(Object owner, RRect panel) {
    if (_owner != owner) return;
    value = _contains(panel, glassKey);
  }

  static bool _contains(RRect panel, GlobalKey key) {
    final box = key.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return false;
    final rect = MatrixUtils.transformRect(
      box.getTransformTo(null),
      Offset.zero & box.size,
    );
    return rect.isFinite &&
        !rect.isEmpty &&
        panel.contains(rect.topLeft) &&
        panel.contains(rect.topRight) &&
        panel.contains(rect.bottomLeft) &&
        panel.contains(rect.bottomRight);
  }

  void reveal(Object owner) {
    if (_owner != owner) return;
    value = false;
  }

  void release(Object owner) {
    if (_owner != owner) return;
    reveal(owner);
    _owner = null;
  }

  @override
  void dispose() {
    _owner = null;
    super.dispose();
  }
}
