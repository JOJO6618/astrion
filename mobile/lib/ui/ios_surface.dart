import 'dart:io';
import 'dart:convert';

import 'package:flutter/foundation.dart' show Factory, mapEquals;
import 'package:flutter/gestures.dart'
    show
        EagerGestureRecognizer,
        HorizontalDragGestureRecognizer,
        TapGestureRecognizer;
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// Keep the underlying controls mounted while capturing the Flutter scene.
/// A platform view must not paint into an engine-only snapshot.
class MaterialCapture extends InheritedWidget {
  const MaterialCapture({
    super.key,
    required this.active,
    required super.child,
  });

  final bool active;
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MaterialCapture>()?.active ??
      false;

  @override
  bool updateShouldNotify(MaterialCapture oldWidget) =>
      active != oldWidget.active;
}

enum SurfaceKind {
  glass,
  top,
  bottom,
  history,
  dock,
  effort,
  toggle,
  pulse,
  sweep,
}

/// Interactive views own their native controls, accessibility and system menu.
/// Decoration-only materials leave their gestures with the widget above.
class IosSurface extends StatefulWidget {
  const IosSurface({
    super.key,
    required this.kind,
    required this.dark,
    this.radius = 0,
    this.strength = 1,
    this.tint,
    this.fallback,
    this.underlay,
    this.transitionBackdrop,
    this.suspended = false,
    this.passThroughScroll = false,
    this.control,
    this.effect,
    this.onAction,
    this.onDockMetrics,
  });

  static bool get available => Platform.isIOS;
  static const viewType = 'com.cyjai.astrion.mobile/material';
  final SurfaceKind kind;
  final bool dark, suspended, passThroughScroll;
  final double radius, strength;
  final Color? tint;
  final Widget? fallback, underlay;
  final Widget Function(double strength)? transitionBackdrop;
  final Map<String, Object>? control;
  // Non-interactive layer effects never take gestures or accessibility focus.
  final Map<String, Object>? effect;
  final ValueChanged<String>? onAction;
  final void Function(double width, double height)? onDockMetrics;

  Map<String, Object?> get options => {
    'kind': kind.name,
    'dark': dark,
    'radius': radius,
    'strength': strength,
    'tint': tint?.toARGB32(),
    if (effect != null) 'effect': effect,
    if (control != null)
      (kind == SurfaceKind.top ? 'toolbar' : 'control'): control,
  };

  @override
  State<IosSurface> createState() => _IosSurfaceState();
}

class _IosSurfaceState extends State<IosSurface> {
  MethodChannel? _channel;
  bool _covered = true;
  bool _settled = false;
  int _coverEpoch = 0;

  // Keep the backing blur through the first composition of the restored
  // platform view. Never detach the UiKitView during an interactive pop.
  void _syncUnderlay(bool covered) {
    if (_covered == covered) return;
    _covered = covered;
    _settled = false;
    final epoch = ++_coverEpoch;
    if (covered) return;
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted || epoch != _coverEpoch) return;
      // A restored layer can retain the old effect object but lose its
      // backdrop. Rebind only after the first visible composition.
      if (widget.kind == SurfaceKind.history && widget.strength == 1 ||
          widget.kind == SurfaceKind.top) {
        await _update(restore: true);
        if (!mounted || epoch != _coverEpoch) return;
      }
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && epoch == _coverEpoch) setState(() => _settled = true);
      });
      WidgetsBinding.instance.scheduleFrame();
    });
  }

  void _created(int id) {
    if (!mounted) return;
    setState(() => _channel = MethodChannel('${IosSurface.viewType}/$id'));
    if (widget.control != null) {
      _channel!.setMethodCallHandler((call) async {
        if (mounted &&
            call.method == 'action' &&
            !MaterialCapture.of(context)) {
          final event = call.arguments as Map;
          if (event['scope'] == widget.control?['scope']) {
            widget.onAction?.call(event['id'] as String);
          }
        }
      });
    }
    // A transition can advance between creation and the first UIKit frame.
    _update();
  }

  Future<void> _update({bool restore = false}) async {
    final channel = _channel;
    if (channel == null) return;
    try {
      final reply = await channel.invokeMethod<Object?>('update', {
        ...widget.options,
        if (restore) 'restoreBackdrop': true,
      });
      if (!mounted || channel != _channel || widget.kind != SurfaceKind.dock) {
        return;
      }
      if (reply case {'width': num width, 'height': num height}) {
        widget.onDockMetrics?.call(width.toDouble(), height.toDouble());
      }
    } on MissingPluginException {
      if (mounted) rethrow;
    }
  }

  @override
  void dispose() {
    _channel?.setMethodCallHandler(null);
    super.dispose();
  }

  @override
  void didUpdateWidget(IosSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.kind != oldWidget.kind ||
        widget.dark != oldWidget.dark ||
        widget.radius != oldWidget.radius ||
        ((widget.control != null || oldWidget.control != null) &&
            jsonEncode(widget.control) != jsonEncode(oldWidget.control)) ||
        widget.tint != oldWidget.tint ||
        !mapEquals(widget.effect, oldWidget.effect) ||
        widget.strength != oldWidget.strength) {
      _update();
    }
  }

  @override
  Widget build(BuildContext context) {
    final interactive = widget.control != null;
    final hidden = widget.suspended || MaterialCapture.of(context);
    // A fixed switch can receive touches immediately, even within a tooltip.
    // Switches inside a scrolling list must still yield to vertical drags.
    final shareScroll =
        widget.kind == SurfaceKind.toggle &&
        Scrollable.maybeOf(context, axis: Axis.vertical) != null;
    final backdrop = widget.transitionBackdrop;
    if (widget.underlay != null || backdrop != null) {
      // The sidebar pauses toolbar tickers while the native header remains
      // visible. Only an actual cover needs a second backdrop there.
      final paused = widget.kind != SurfaceKind.top && !TickerMode.of(context);
      _syncUnderlay(hidden || _channel == null || paused);
    }
    return IgnorePointer(
      ignoring: !interactive || hidden,
      child: ExcludeSemantics(
        excluding: !interactive || hidden,
        child: Stack(
          fit: StackFit.expand,
          children: [
            if (backdrop != null)
              _TransitionBackdrop(settled: _settled, builder: backdrop)
            else if (widget.underlay != null)
              Offstage(offstage: _settled, child: widget.underlay),
            Offstage(
              offstage: hidden,
              child: UiKitView(
                key: ValueKey(widget.kind),
                viewType: IosSurface.viewType,
                // Switches painted above a list still share the pointer with
                // the scrollable under their original row.
                hitTestBehavior: !interactive
                    ? PlatformViewHitTestBehavior.transparent
                    : widget.passThroughScroll
                    ? PlatformViewHitTestBehavior.translucent
                    : PlatformViewHitTestBehavior.opaque,
                gestureRecognizers: shareScroll
                    ? {
                        Factory<TapGestureRecognizer>(TapGestureRecognizer.new),
                        Factory<HorizontalDragGestureRecognizer>(
                          HorizontalDragGestureRecognizer.new,
                        ),
                      }
                    : interactive
                    ? {
                        Factory<EagerGestureRecognizer>(
                          EagerGestureRecognizer.new,
                        ),
                      }
                    : const {},
                creationParamsCodec: const StandardMessageCodec(),
                creationParams: widget.options,
                onPlatformViewCreated: _created,
              ),
            ),
            if ((hidden || _channel == null) && widget.fallback != null)
              widget.fallback!,
          ],
        ),
      ),
    );
  }
}

/// Animate filter parameters directly. Opacity would put a BackdropFilter in
/// an isolated layer, changing which pixels it can sample during the handoff.
class _TransitionBackdrop extends StatelessWidget {
  const _TransitionBackdrop({required this.settled, required this.builder});
  final bool settled;
  final Widget Function(double strength) builder;

  @override
  Widget build(BuildContext context) {
    final reduce =
        MediaQuery.maybeDisableAnimationsOf(context) == true ||
        MediaQuery.maybeAccessibleNavigationOf(context) == true;
    if (reduce || !TickerMode.of(context)) {
      return settled ? const SizedBox.shrink() : builder(1);
    }
    return TweenAnimationBuilder<double>(
      tween: Tween(end: settled ? 0.0 : 1.0),
      duration: settled ? const Duration(milliseconds: 140) : Duration.zero,
      curve: Curves.easeOut,
      builder: (_, value, _) {
        if (!settled) return builder(1);
        return value == 0 ? const SizedBox.shrink() : builder(value);
      },
    );
  }
}
