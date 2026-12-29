part of 'navigation.dart';

// These are the fixed, single-line cells inside each variable-height section.
const _headingHeight = 42.0;
const _threadHeight = 45.0;

String _historyIdentity(HistorySection section, ThreadInfo row) =>
    section.key == 'pinned'
    ? '${Uri.encodeComponent(row.workspaceId ?? '')}:${row.id}'
    : row.id;

typedef _HistoryAnchor = ({String section, String? thread, double dy});

/// Owned by the home route's PageStorage, keyed by the paired Host scope.
/// Retain only identifiers and geometry, never messages or widget instances.
class _HistoryMemory {
  final collapsed = <String>{};
  final limits = <String, int>{};
  double pixels = 0;
  _HistoryAnchor? anchor;

  int limit(HistorySection section, int count) =>
      limits[section.key] ?? (count == 1 ? 8 : 3);
}

class _HistoryScroll extends ScrollController {
  _HistoryScroll(this.memory) : super(keepScrollOffset: false);
  final _HistoryMemory memory;

  @override
  ScrollPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) => _HistoryPosition(
    physics: physics,
    context: context,
    oldPosition: oldPosition,
    memory: memory,
  );
}

class _HistoryPosition extends ScrollPositionWithSingleContext {
  _HistoryPosition({
    required super.physics,
    required super.context,
    required super.oldPosition,
    required this.memory,
  }) : super(initialPixels: memory.pixels, keepScrollOffset: false);

  final _HistoryMemory memory;

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    final bounded = pixels.clamp(minScrollExtent, maxScrollExtent);
    if (pixels != bounded && !isScrollingNotifier.value) {
      // A deleted group can leave the entire viewport past the new end.
      // Correct before paint without disabling native drag/bounce physics.
      correctPixels(bounded);
      return false;
    }
    final accepted = super.applyContentDimensions(
      minScrollExtent,
      maxScrollExtent,
    );
    if (accepted) {
      memory.pixels = bounded;
      if (bounded == 0 || bounded != pixels) memory.anchor = null;
    }
    return accepted;
  }
}

/// Search has its own short-lived scrollable. The regular list is still
/// released when the drawer reaches zero, including its lazy section widgets.
class _HistoryList extends ListView {
  _HistoryList({
    required super.key,
    required this.history,
    required this.sections,
    required super.padding,
    required super.physics,
    required super.keyboardDismissBehavior,
    required IndexedWidgetBuilder itemBuilder,
  }) : super.builder(
         controller: history,
         primary: false,
         itemCount: sections.length + 1,
         // Keep the expensive row contents cached. Only the mask outside
         // their repaint boundary needs the current viewport offset.
         addRepaintBoundaries: !_sectionFade,
         itemBuilder: !_sectionFade
             ? itemBuilder
             : (context, index) {
                 return _HistoryFadeSection(
                   top: MediaQuery.viewPaddingOf(context).top,
                   child: RepaintBoundary(child: itemBuilder(context, index)),
                 );
               },
       );

  final _HistoryScroll? history;
  final List<HistorySection> sections;

  @override
  Widget buildChildLayout(BuildContext context) {
    final child = super.buildChildLayout(context);
    final scroll = history;
    if (scroll == null) return child;
    return _HistorySliver(scroll, sections, child);
  }
}

class _HistoryFadeSection extends SingleChildRenderObjectWidget {
  const _HistoryFadeSection({required this.top, required super.child});
  final double top;

  @override
  _RenderHistoryFade createRenderObject(BuildContext context) =>
      _RenderHistoryFade(top);

  @override
  void updateRenderObject(
    BuildContext context,
    _RenderHistoryFade renderObject,
  ) {
    if (renderObject.top == top) return;
    renderObject.top = top;
    renderObject.markNeedsPaint();
  }
}

/// Read the actual sliver position during paint, including restored positions
/// and overscroll. No mask is allocated for sections below the status strip.
class _RenderHistoryFade extends RenderProxyBox {
  _RenderHistoryFade(this.top);
  double top;

  @override
  bool get alwaysNeedsCompositing => true;

  @override
  void paint(PaintingContext context, Offset offset) {
    final viewport = RenderAbstractViewport.of(this);
    final y = localToGlobal(Offset.zero, ancestor: viewport).dy;
    if (top <= 0 || y >= top + 24 || size.isEmpty) {
      layer = null;
      super.paint(context, offset);
      return;
    }
    if (y + size.height <= top - 4) {
      layer = null;
      return;
    }
    final mask = (layer ??= ShaderMaskLayer()) as ShaderMaskLayer;
    mask
      ..shader = _historyFade(top - y, size.width)
      ..maskRect = offset & size
      ..blendMode = BlendMode.dstIn;
    context.pushLayer(mask, super.paint, offset);
  }
}

class _HistorySliver extends SingleChildRenderObjectWidget {
  const _HistorySliver(this.scroll, this.sections, Widget child)
    : super(child: child);

  final _HistoryScroll scroll;
  final List<HistorySection> sections;

  @override
  _HistoryLayout createRenderObject(BuildContext context) =>
      _HistoryLayout(scroll, sections);

  @override
  void updateRenderObject(BuildContext context, _HistoryLayout renderObject) {
    renderObject.update(scroll, sections);
  }
}

/// Resolve against the actual section offsets before paint. This also handles
/// updates released when the opening animation finishes, without a jumpTo.
class _HistoryLayout extends RenderProxySliver {
  _HistoryLayout(this.scroll, this.sections);
  _HistoryScroll scroll;
  List<HistorySection> sections;
  bool _restore = true;

  void update(_HistoryScroll controller, List<HistorySection> next) {
    scroll = controller;
    sections = next;
    _restore = true;
    markNeedsLayout();
  }

  @override
  void performLayout() {
    super.performLayout();
    if (geometry!.scrollOffsetCorrection != null || !scroll.hasClients) return;
    final position = scroll.position;
    final pixels = position.pixels;
    final memory = scroll.memory;
    final anchor = _restore && !position.isScrollingNotifier.value
        ? memory.anchor
        : null;
    _restore = false;
    final list = child! as RenderSliverList;
    _HistoryAnchor? visible;
    for (var box = list.firstChild; box != null; box = list.childAfter(box)) {
      final i = list.indexOf(box) - 1;
      if (i < 0 || i >= sections.length) continue;
      final section = sections[i];
      // The line of interest is immediately below the top safe-area padding.
      final top = list.childScrollOffset(box)! - pixels;
      final count = memory.collapsed.contains(section.key)
          ? 0
          : math.min(
              memory.limit(section, sections.length),
              section.threads.length,
            );
      if (anchor != null && section.key == anchor.section) {
        final index = anchor.thread == null
            ? -1
            : section.threads.indexWhere(
                (row) => _historyIdentity(section, row) == anchor.thread,
              );
        if (anchor.thread == null || (index >= 0 && index < count)) {
          final dy = index < 0
              ? top
              : top + _headingHeight + index * _threadHeight;
          final delta = math.max(-pixels, dy - anchor.dy);
          if (delta.abs() > .01) {
            geometry = SliverGeometry(scrollOffsetCorrection: delta);
            return;
          }
        }
      }
      if (visible != null ||
          top + _headingHeight + count * _threadHeight <= 0) {
        continue;
      }
      if (top + _headingHeight > 0) {
        visible = (section: section.key, thread: null, dy: top);
      } else {
        final index = ((-top - _headingHeight) / _threadHeight).floor();
        if (index < count) {
          visible = (
            section: section.key,
            thread: _historyIdentity(section, section.threads[index]),
            dy: top + _headingHeight + index * _threadHeight,
          );
        }
      }
      if (anchor == null && visible != null) break;
    }
    memory.anchor = pixels > 0 ? visible : null;
  }
}
