import 'package:flutter/widgets.dart';

/// One composer and its currently presented picker. Keep the platform view
/// mounted so it can paint again on the first frame of the return animation.
class AttachmentCover extends ValueNotifier<bool> {
  AttachmentCover() : super(false);

  final glassKey = GlobalKey();
  Object? _owner;

  void bind(Object owner) {
    _owner = owner;
    value = false;
  }

  void update(Object owner, RRect panel) {
    if (_owner != owner) return;
    final box = glassKey.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) {
      value = false;
      return;
    }
    final rect = MatrixUtils.transformRect(
      box.getTransformTo(null),
      Offset.zero & box.size,
    );
    value =
        rect.isFinite &&
        !rect.isEmpty &&
        panel.contains(rect.topLeft) &&
        panel.contains(rect.topRight) &&
        panel.contains(rect.bottomLeft) &&
        panel.contains(rect.bottomRight);
  }

  void reveal(Object owner) {
    if (_owner == owner) value = false;
  }

  void release(Object owner) {
    if (_owner != owner) return;
    _owner = null;
    value = false;
  }

  @override
  void dispose() {
    _owner = null;
    super.dispose();
  }
}
