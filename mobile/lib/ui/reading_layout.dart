import 'dart:math' as math;

import 'package:flutter/foundation.dart' show precisionErrorTolerance;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

/// Only layout hints are retained. A conversation switch drops all entries.
class ReadingSizes {
  final _values = <Object, double>{};

  double? lookup(Object key) {
    final height = _values.remove(key);
    if (height != null) _values[key] = height;
    return height;
  }

  void remember(Object key, double height) {
    if (!height.isFinite || height <= 0) return;
    _values.remove(key);
    _values[key] = height;
    if (_values.length > 256) _values.remove(_values.keys.first);
  }

  void clear() => _values.clear();
}

/// Keep the normal ListView delegate, recycling, scroll physics and padding.
/// Correct the viewport in the same layout pass, before it can paint a jump.
class ReadingList extends ListView {
  ReadingList({
    super.key,
    required super.controller,
    required super.keyboardDismissBehavior,
    required super.physics,
    required super.cacheExtent,
    required super.padding,
    required super.itemCount,
    required super.findChildIndexCallback,
    required super.itemBuilder,
    required this.sizes,
    required this.preservePosition,
  }) : super.builder();

  final ReadingSizes sizes;
  final bool Function() preservePosition;

  static ReadingSizes? sizesOf(BuildContext context) =>
      context.findAncestorWidgetOfExactType<ReadingList>()?.sizes;

  @override
  Widget buildChildLayout(BuildContext context) => _ReadingSliver(
    preserve: preservePosition,
    inset: padding!.resolve(Directionality.of(context)).top,
    child: super.buildChildLayout(context),
  );
}

class _ReadingSliver extends SingleChildRenderObjectWidget {
  const _ReadingSliver({
    required this.preserve,
    required this.inset,
    required super.child,
  });
  final bool Function() preserve;
  final double inset;

  @override
  _RenderReadingSliver createRenderObject(BuildContext context) =>
      _RenderReadingSliver(preserve, inset);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderReadingSliver renderObject,
  ) {
    renderObject
      ..preserve = preserve
      ..inset = inset
      ..positionsDirty = true;
  }
}

class _RenderReadingSliver extends RenderProxySliver {
  _RenderReadingSliver(this.preserve, this.inset);
  bool Function() preserve;
  double inset;
  final blocks = <_RenderReadingBlock>{};
  bool positionsDirty = true;
  double _delta = 0;
  double? _readingLine;

  void changed(_RenderReadingBlock block, double delta) {
    final line = _readingLine;
    if (line == null || !block.above(line)) return;
    // When the whole message is above the reader, its change already
    // includes its images and canvases. Count each pixel only once.
    if (block.enclosing?.above(line) ?? false) return;
    _delta += delta;
  }

  @override
  void performLayout() {
    final offset = constraints.scrollOffset;
    _delta = 0;
    _readingLine = preserve() && offset > 0 ? offset + inset : null;
    super.performLayout();
    _readingLine = null;
    // Let the list resolve its own leading offset before taking a snapshot.
    if (geometry!.scrollOffsetCorrection != null) {
      positionsDirty = true;
      return;
    }
    // Scrolling alone does not change content coordinates. Avoid walking
    // every mounted row and computing transforms on each drag frame.
    if (positionsDirty) {
      positionsDirty = false;
      for (final block in blocks) {
        if (!block.hasSize) continue;
        final end = block
            .localToGlobal(Offset(0, block.height), ancestor: this)
            .dy;
        block.contentEnd = end.isFinite ? end + offset : null;
      }
    }
    if (_delta.abs() > precisionErrorTolerance) {
      geometry = SliverGeometry(
        scrollOffsetCorrection: math.max(-offset, _delta),
      );
    }
  }
}

/// Mark a row, or an independently resizing part of a long answer. Keep the
/// previous end in content coordinates so user motion is never compensated.
class ReadingBlock extends SingleChildRenderObjectWidget {
  const ReadingBlock({super.key, required super.child});

  @override
  RenderProxyBox createRenderObject(BuildContext context) =>
      _RenderReadingBlock();
}

class _RenderReadingBlock extends RenderProxyBox {
  _RenderReadingSliver? _list;
  _RenderReadingBlock? enclosing;
  double? contentEnd;
  double height = 0;

  bool above(double line) => contentEnd != null && contentEnd! <= line;

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    for (var node = parent; node != null; node = node.parent) {
      if (node is _RenderReadingBlock) enclosing = node;
      if (node is _RenderReadingSliver) {
        _list = node;
        node.blocks.add(this);
        node.positionsDirty = true;
        break;
      }
    }
  }

  @override
  void detach() {
    _list?.blocks.remove(this);
    _list = null;
    enclosing = null;
    contentEnd = null;
    super.detach();
  }

  @override
  void performLayout() {
    final previous = height;
    super.performLayout();
    _list?.positionsDirty = true;
    height = size.height;
    if (height != previous && contentEnd != null) {
      _list?.changed(this, height - previous);
    }
  }
}

/// A Markdown image can also be laid out inline. Use the constraints of the
/// image itself for both placeholders (fetch and decode) and the final frame.
class ImageExtent extends SingleChildRenderObjectWidget {
  const ImageExtent({
    super.key,
    required this.source,
    required this.pending,
    required super.child,
  });
  final Object source;
  final bool pending;

  @override
  RenderImageExtent createRenderObject(BuildContext context) =>
      RenderImageExtent(ReadingList.sizesOf(context), source, pending);

  @override
  void updateRenderObject(
    BuildContext context,
    RenderImageExtent renderObject,
  ) {
    renderObject.update(ReadingList.sizesOf(context), source, pending);
  }
}

class RenderImageExtent extends RenderProxyBox {
  RenderImageExtent(this.sizes, this.source, this.pending);
  ReadingSizes? sizes;
  Object source;
  bool pending;

  void update(ReadingSizes? cache, Object key, bool loading) {
    if (cache == sizes && source == key && pending == loading) return;
    sizes = cache;
    source = key;
    pending = loading;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    final key = (source, constraints.maxWidth);
    if (pending) {
      final height = sizes?.lookup(key) ?? 104;
      child!.layout(constraints.tighten(height: height), parentUsesSize: true);
      size = child!.size;
    } else {
      super.performLayout();
      sizes?.remember(key, size.height);
    }
  }
}
