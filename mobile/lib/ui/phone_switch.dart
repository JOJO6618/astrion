import 'dart:async';
import 'dart:ui' show SceneBuilder;

import 'package:flutter/cupertino.dart';
import 'package:flutter/rendering.dart'
    show ContainerLayer, FollowerLayer, RenderFollowerLayer, RenderProxyBox;

import 'ios_surface.dart';
import 'style.dart';

/// Keep each route's hit testing and scrolling local. Only the final UIKit
/// submission is shared: both pages must finish drawing before any switch.
class PanelSwitchLayer extends SingleChildRenderObjectWidget {
  const PanelSwitchLayer({super.key, required super.child});

  @override
  RenderProxyBox createRenderObject(BuildContext context) => _RenderPanel();
}

class _RenderPanel extends RenderProxyBox {
  @override
  bool get alwaysNeedsCompositing => IosSurface.available;

  @override
  void paint(PaintingContext context, Offset offset) {
    if (!IosSurface.available) return super.paint(context, offset);
    layer ??= _PanelLayer();
    final panel = layer! as _PanelLayer;
    panel.bounds = offset & size;
    context.pushLayer(panel, super.paint, offset);
  }
}

class _PanelLayer extends ContainerLayer {
  late Rect bounds;
  final switches = <_SwitchFollowerLayer>[];

  @override
  void addToScene(SceneBuilder builder) {
    try {
      super.addToScene(builder);
      for (final follower in switches) {
        follower.submit(builder, this);
      }
    } finally {
      switches.clear();
    }
  }
}

/// Paint all switches after the list's Flutter content. Interleaving UIKit
/// views and Flutter rows can lose the rows between two native views on iOS.
class SwitchLayer extends StatelessWidget {
  const SwitchLayer({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (!IosSurface.available) return child;
    return ClipRect(child: Overlay.wrap(child: child));
  }
}

class _SwitchAnchor extends StatefulWidget {
  const _SwitchAnchor({required this.child});
  final Widget child;

  @override
  State<_SwitchAnchor> createState() => _SwitchAnchorState();
}

class _SwitchAnchorState extends State<_SwitchAnchor> {
  final _link = LayerLink();
  final _portal = OverlayPortalController()..show();

  @override
  Widget build(BuildContext context) => OverlayPortal(
    controller: _portal,
    overlayChildBuilder: (_) => Align(
      alignment: Alignment.topLeft,
      child: _SwitchFollower(link: _link, child: widget.child),
    ),
    child: CompositedTransformTarget(
      link: _link,
      child: const SizedBox(width: 64, height: 36),
    ),
  );
}

// The top-left Align passes the full overlay bounds as loose constraints.
// Keep Flutter's follower transform and hit testing, including on scroll frames
// that reuse the entire list without running layout or paint again.
class _SwitchFollower extends CompositedTransformFollower {
  const _SwitchFollower({required super.link, required super.child})
    : super(showWhenUnlinked: false);

  @override
  RenderFollowerLayer createRenderObject(BuildContext context) =>
      _RenderSwitchFollower(link: link);
}

class _RenderSwitchFollower extends RenderFollowerLayer {
  _RenderSwitchFollower({required super.link}) : super(showWhenUnlinked: false);

  @override
  void paint(PaintingContext context, Offset offset) {
    layer ??= _SwitchFollowerLayer(link: link);
    (layer! as _SwitchFollowerLayer)
      ..viewport = Offset.zero & constraints.biggest
      ..control = Offset.zero & size;
    super.paint(context, offset);
  }
}

class _SwitchFollowerLayer extends FollowerLayer {
  _SwitchFollowerLayer({required super.link});
  late Rect viewport;
  late Rect control;

  @override
  void addChildrenToScene(SceneBuilder builder) {
    // FollowerLayer has just resolved this frame's transform. A clip alone
    // still submits offscreen platform views to the iOS compositor.
    final transform = getLastTransform();
    if (transform != null &&
        !viewport.overlaps(MatrixUtils.transformRect(transform, control))) {
      return;
    }
    for (var node = parent; node != null; node = node.parent) {
      if (node is _PanelLayer) {
        node.switches.add(this);
        return;
      }
    }
    super.addChildrenToScene(builder);
  }

  void submit(SceneBuilder builder, _PanelLayer panel) {
    // Replay the route translation and list viewport in panel coordinates.
    // The link has already resolved the scroll offset for this exact frame.
    final chain = <ContainerLayer>[this];
    while (chain.last.parent != panel) {
      chain.add(chain.last.parent!);
    }
    final matrix = Matrix4.identity();
    for (var i = chain.length - 1; i > 0; i--) {
      chain[i].applyTransform(chain[i - 1], matrix);
    }
    final clip = panel.bounds.intersect(
      MatrixUtils.transformRect(matrix, viewport.shift(unlinkedOffset!)),
    );
    if (clip.isEmpty || firstChild == null) return;
    applyTransform(firstChild, matrix);
    if (!clip.overlaps(MatrixUtils.transformRect(matrix, control))) return;
    builder.pushClipRect(clip);
    builder.pushTransform(matrix.storage);
    super.addChildrenToScene(builder);
    builder.pop();
    builder.pop();
  }
}

/// Reconcile the physical switch with the saved setting, including declined
/// confirmations, permission prompts and failed remote writes.
class PhoneSwitch extends StatefulWidget {
  const PhoneSwitch({
    super.key,
    required this.label,
    required this.value,
    required this.onChanged,
    this.id,
    this.nativeReady = true,
  });

  final bool nativeReady;
  final String label;
  final String? id;
  final bool value;
  final FutureOr<void> Function(bool)? onChanged;

  @override
  State<PhoneSwitch> createState() => _PhoneSwitchState();
}

class _PhoneSwitchState extends State<PhoneSwitch> {
  bool? pending;
  int revision = 0;

  @override
  void didUpdateWidget(PhoneSwitch oldWidget) {
    super.didUpdateWidget(oldWidget);
    if ((oldWidget.id ?? oldWidget.label) != (widget.id ?? widget.label)) {
      revision++;
      pending = null;
    }
  }

  Future<void> _change(bool next) async {
    final change = widget.onChanged;
    if (change == null || pending != null || next == widget.value) return;
    final token = ++revision;
    setState(() => pending = next);
    try {
      await change(next);
    } finally {
      if (mounted && token == revision) setState(() => pending = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!IosSurface.available) {
      return CupertinoSwitch(value: widget.value, onChanged: widget.onChanged);
    }
    final preview = Center(
      child: CupertinoSwitch(
        value: pending ?? widget.value,
        onChanged: widget.onChanged == null ? null : _change,
      ),
    );
    final layered =
        context.findAncestorWidgetOfExactType<SwitchLayer>() != null;
    final control = AbsorbPointer(
      absorbing: pending != null,
      child: SizedBox(
        width: 64,
        height: 36,
        child: !widget.nativeReady
            ? preview
            : IosSurface(
                kind: SurfaceKind.toggle,
                dark: context.dark,
                passThroughScroll: layered,
                // The settings layer reserves the native bounds from frame one.
                // Never flash a CupertinoSwitch while its channel connects.
                fallback: layered ? null : preview,
                control: {
                  'scope': widget.id ?? widget.label,
                  'label': widget.label,
                  'value': pending ?? widget.value,
                  'enabled': widget.onChanged != null,
                  'still': context.still,
                  'revision': revision,
                },
                onAction: (action) => _change(action == 'on'),
              ),
      ),
    );
    return layered ? _SwitchAnchor(child: control) : control;
  }
}
