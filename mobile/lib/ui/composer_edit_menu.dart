import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/gestures.dart' show kTouchSlop;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

bool _allSelected(TextEditingValue value) =>
    value.text.isNotEmpty &&
    value.selection.start == 0 &&
    value.selection.end == value.text.length &&
    value.composing.isCollapsed;

bool _active(EditableTextState field) =>
    field.mounted &&
    field.widget.focusNode.hasPrimaryFocus &&
    ModalRoute.isCurrentOf(field.context) != false;

/// Keep native edit commands and the platform's paste permission handling.
class ComposerEditMenu {
  EditableTextState? _field;
  ({int pointer, Offset origin, TextEditingValue value})? _press;

  Widget build(BuildContext context, EditableTextState field) {
    if (defaultTargetPlatform != TargetPlatform.iOS ||
        !SystemContextMenu.isSupported(context)) {
      return AdaptiveTextSelectionToolbar.editableText(
        editableTextState: field,
      );
    }
    _field = field;
    return _NativeMenu(field: field);
  }

  void down(PointerDownEvent event) {
    final field = _field;
    if (_press != null) {
      _press = null;
      return;
    }
    if (field == null || !_active(field)) return;
    final value = field.textEditingValue;
    if (!_allSelected(value)) return;
    final render = field.renderEditable;
    final local = render.globalToLocal(event.position);
    if (render
        .getBoxesForSelection(value.selection)
        .any((box) => box.toRect().contains(local))) {
      _press = (pointer: event.pointer, origin: event.position, value: value);
    }
  }

  void move(PointerMoveEvent event) {
    final press = _press;
    if (press != null &&
        (event.position - press.origin).distance > kTouchSlop) {
      _press = null;
    }
  }

  void cancel(PointerCancelEvent event) => _press = null;

  void up(PointerUpEvent event) {
    final press = _press;
    _press = null;
    final field = _field;
    if (press == null || press.pointer != event.pointer || field == null) {
      return;
    }
    // iOS long press places a caret even inside a full selection. Restore it
    // only for a stationary touch on selected glyphs, never for cursor drags.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_active(field) || field != _field) return;
      final current = field.textEditingValue;
      if (current.text != press.value.text || !current.composing.isCollapsed) {
        return;
      }
      if (current.selection.isCollapsed) {
        field.userUpdateTextEditingValue(
          press.value,
          SelectionChangedCause.tap,
        );
      }
      if (_allSelected(field.textEditingValue)) field.showToolbar();
    });
    WidgetsBinding.instance.scheduleFrame();
  }
}

class _NativeMenu extends StatefulWidget {
  const _NativeMenu({required this.field});
  final EditableTextState field;

  @override
  State<_NativeMenu> createState() => _NativeMenuState();
}

class _NativeMenuState extends State<_NativeMenu> {
  late final menu = SystemContextMenuController(onSystemHide: _hidden);
  late final TextEditingValue initial;

  @override
  void initState() {
    super.initState();
    initial = widget.field.textEditingValue;
  }

  void _hidden() {
    final field = widget.field;
    if (!field.mounted) return;
    final before = initial;
    field.hideToolbar(false);
    // UIKit dismisses the caret menu when Select All is chosen. Its selection
    // update and the dismissal callback can arrive in either order.
    if (!before.selection.isCollapsed) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_active(field)) return;
      final value = field.textEditingValue;
      if (value.text == before.text && _allSelected(value)) field.showToolbar();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  @override
  Widget build(BuildContext context) {
    final field = widget.field;
    final native = SystemContextMenu.editableText(editableTextState: field);
    final render = field.renderEditable;
    final viewport = render.localToGlobal(Offset.zero) & render.size;
    final anchor = native.anchor.intersect(viewport);
    final labels = WidgetsLocalizations.of(context);
    if (native.items.isNotEmpty) {
      menu.showWithItems(anchor.isEmpty ? native.anchor : anchor, [
        for (final item in native.items) item.getData(labels),
      ]);
    }
    return const SizedBox.shrink();
  }

  @override
  void dispose() {
    menu.dispose();
    super.dispose();
  }
}
