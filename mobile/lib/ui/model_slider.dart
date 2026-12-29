import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart' show TargetPlatform, listEquals;
import 'package:flutter/material.dart' show Theme;
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';

import 'ios_surface.dart';
import 'phone_switch.dart';
import 'style.dart';

part 'model_slider_paint.dart';

String _label(BuildContext context, String stop) => switch (stop) {
  'none' => context.tr('关闭', 'None'),
  'on' => context.tr('开启', 'On'),
  'minimal' => context.tr('最低', 'Min'),
  'low' => context.tr('低', 'Low'),
  'medium' => context.tr('中', 'Med'),
  'high' => context.tr('高', 'High'),
  'xhigh' => context.tr('极高', 'XHigh'),
  'max' => context.tr('最高', 'Max'),
  _ => stop,
};

// Keep the Host's full effort names available to assistive technologies.
String _spoken(BuildContext context, String stop) =>
    Localizations.localeOf(context).languageCode == 'en' &&
        !{'none', 'on'}.contains(stop)
    ? stop
    : _label(context, stop);

/// The gesture locks its axis after five points. Horizontal drags choose an
/// effort; a vertical pull never changes the knob's horizontal coordinate.
class ModelEffortSlider extends StatefulWidget {
  const ModelEffortSlider({
    super.key,
    required this.stops,
    required this.value,
    required this.automatic,
    required this.enabled,
    required this.onChange,
    this.swarm = false,
    this.onSwarm,
    this.nativeReady = false,
  }) : assert(stops.length > 0);

  final List<String> stops;
  final String value;
  final bool automatic, enabled, swarm, nativeReady;
  final ValueChanged<String> onChange;
  final VoidCallback? onSwarm;

  @override
  State<ModelEffortSlider> createState() => _EffortState();
}

class _EffortState extends State<ModelEffortSlider>
    with SingleTickerProviderStateMixin {
  late final Ticker _ticker;
  final _motion = _SliderMotion();
  Duration? _lastTick;
  int? _pointer;
  Offset _origin = Offset.zero;
  Axis? _axis;
  int _active = 0;
  bool _armed = false;
  bool _still = false;
  bool _startedOnPreview = false;
  int _gestureRevision = 0;
  double _width = 1;

  bool get _canAdjust => widget.enabled && widget.stops.length > 1;
  bool get _dragging => _axis == Axis.horizontal;
  bool get _pulling => _axis == Axis.vertical;
  int get _index => math.max(0, widget.stops.indexOf(widget.value));
  double get _edge => 3 + (_width - 6) / widget.stops.length / 2;
  double get _span => math.max(1.0, _width - 2 * _edge);
  double _fraction(int index) => index / math.max(1, widget.stops.length - 1);
  double _at(double x) => ((x - _edge) / _span).clamp(0.0, 1.0);
  int _nearest(double x) => (_at(x) * (widget.stops.length - 1)).round();

  @override
  void initState() {
    super.initState();
    // Create while mounted even if the user dismisses without touching the rail.
    _ticker = createTicker(_tick);
    _active = _index;
    _motion.position = _fraction(_active);
    _motion.rim.snap(widget.swarm ? 1 : 0);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _still = context.still;
    // The initial thumb position is already final. Only interrupt a running
    // animation if accessibility settings change while the sheet is open.
    if (_still && _ticker.isActive) _wake();
  }

  @override
  void didUpdateWidget(covariant ModelEffortSlider oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.swarm != widget.swarm) {
      _motion.wrap(widget.swarm);
      _wake();
    }
    if (oldWidget.value != widget.value ||
        !listEquals(oldWidget.stops, widget.stops) ||
        (_pointer != null && !_canAdjust && widget.onSwarm == null)) {
      _resetGesture();
      _snap(_index);
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    _motion.dispose();
    super.dispose();
  }

  void _tick(Duration elapsed) {
    final dt = _lastTick == null
        ? 1 / 60
        : (elapsed - _lastTick!).inMicroseconds / 1e6;
    _lastTick = elapsed;
    if (!_motion.advance(dt)) _ticker.stop();
  }

  void _wake() {
    if (_still) {
      _ticker.stop();
      _motion.finish();
    } else if (!_ticker.isActive) {
      _lastTick = null;
      _ticker.start();
    }
  }

  void _snap(int index) {
    _active = index;
    _motion.moveTo(_fraction(index), _span);
    _wake();
  }

  void _resetGesture() {
    _axis = null;
    _armed = false;
    _pointer = null;
    _motion.release(widget.swarm);
  }

  void _down(PointerDownEvent event) {
    if (_pointer != null || (!_canAdjust && widget.onSwarm == null)) return;
    _origin = event.localPosition;
    _startedOnPreview = !widget.nativeReady;
    setState(() => _pointer = event.pointer);
  }

  void _move(PointerMoveEvent event) {
    if (_pointer != event.pointer) return;
    final delta = event.localPosition - _origin;
    if (_axis == null) {
      if (delta.distance < 5) return;
      setState(
        () => _axis = delta.dy.abs() > delta.dx.abs()
            ? Axis.vertical
            : Axis.horizontal,
      );
    }
    if (_pulling) {
      if (widget.onSwarm == null) return;
      final armed = delta.dy >= 50;
      if (armed != _armed) {
        if (context.vibrates && armed) HapticFeedback.mediumImpact();
        setState(() => _armed = armed);
      }
      _motion.pull(delta, widget.swarm, armed);
      _wake();
    } else if (_canAdjust) {
      _motion.follow(_at(event.localPosition.dx));
      final level = _nearest(event.localPosition.dx);
      if (_active != level) {
        if (context.vibrates) HapticFeedback.selectionClick();
        setState(() => _active = level);
      }
    }
  }

  void _up(PointerEvent event) {
    if (_pointer != event.pointer) return;
    final released = event is PointerUpEvent;
    final toggle = released && _pulling && _armed && widget.onSwarm != null;
    final pick = released && !_pulling && _canAdjust;
    final level = pick ? _nearest(event.localPosition.dx) : _index;
    final changed = level != _index || widget.automatic;
    if (pick && changed && !_dragging && context.vibrates) {
      HapticFeedback.selectionClick();
    }
    setState(() {
      // Reconcile UIKit even when a cancelled pull or the same stop leaves
      // the saved value unchanged. Only this release path commits a drag.
      _gestureRevision++;
      _resetGesture();
      _snap(level);
    });
    if (toggle) {
      widget.onSwarm!();
    } else if (pick && changed) {
      widget.onChange(widget.stops[level]);
    }
  }

  void _step(int delta) {
    if (!_canAdjust || _pointer != null) return;
    final next = (_index + delta).clamp(0, widget.stops.length - 1);
    if (next != _index || widget.automatic) widget.onChange(widget.stops[next]);
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.arrowLeft) {
      _step(-1);
    } else if (key == LogicalKeyboardKey.arrowRight) {
      _step(1);
    } else if (widget.onSwarm != null &&
        [
          LogicalKeyboardKey.arrowDown,
          LogicalKeyboardKey.enter,
          LogicalKeyboardKey.space,
        ].contains(key)) {
      widget.onSwarm!();
    } else {
      return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  String _hint(BuildContext context) {
    if (widget.swarm) {
      return _armed
          ? context.tr('松手退出 Swarm', 'Release to exit Swarm')
          : context.tr('下拉退出 Swarm', 'Pull down to exit Swarm');
    }
    return _armed
        ? context.tr('松手进入 Swarm', 'Release to enter Swarm')
        : context.tr('下拉进入 Swarm', 'Pull down to enter Swarm');
  }

  Widget _header(BuildContext context) {
    final hint = _pulling && widget.onSwarm != null;
    final ink = widget.swarm ? context.bubbleInk : context.secondary;
    return SizedBox(
      height: 44,
      child: AnimatedSwitcher(
        duration: context.motion(const Duration(milliseconds: 150)),
        child: hint
            ? Text(
                _hint(context),
                style: TextStyle(
                  color: _armed ? context.bubbleInk : context.secondary,
                  fontSize: 15,
                  fontWeight: FontWeight.w500,
                ),
              )
            : Row(
                children: [
                  Expanded(
                    child: Text(
                      context.tr('推理强度', 'Reasoning'),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        fontSize: 16,
                        fontWeight: FontWeight.w500,
                      ),
                    ),
                  ),
                  if (Theme.of(context).platform == TargetPlatform.iOS &&
                      (widget.onSwarm != null || widget.swarm)) ...[
                    ExcludeSemantics(
                      child: Text(
                        'Swarm',
                        style: TextStyle(fontSize: 15, color: ink),
                      ),
                    ),
                    const SizedBox(width: 8),
                    if (IosSurface.available)
                      PhoneSwitch(
                        key: const ValueKey('swarm-switch'),
                        id: 'swarm',
                        label: 'Swarm',
                        value: widget.swarm,
                        nativeReady: widget.nativeReady,
                        onChanged: widget.onSwarm == null
                            ? null
                            : (_) => widget.onSwarm?.call(),
                      )
                    else
                      Semantics(
                        identifier: 'astrion.switch.swarm',
                        label: 'Swarm',
                        enabled: widget.onSwarm != null,
                        toggled: widget.swarm,
                        onTap: widget.onSwarm,
                        child: ExcludeSemantics(
                          child: CupertinoSwitch(
                            key: const ValueKey('swarm-switch'),
                            value: widget.swarm,
                            activeTrackColor: context.tint,
                            onChanged: widget.onSwarm == null
                                ? null
                                : (_) => widget.onSwarm?.call(),
                          ),
                        ),
                      ),
                  ] else if (widget.onSwarm != null || widget.swarm)
                    Tap(
                      key: const ValueKey('swarm-switch'),
                      onTap: widget.onSwarm,
                      haptic: true,
                      selected: widget.swarm,
                      label: _hint(context),
                      child: SizedBox(
                        height: 44,
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            AnimatedDefaultTextStyle(
                              duration: context.motion(quick),
                              style: DefaultTextStyle.of(context).style
                                  .copyWith(
                                    fontSize: 15,
                                    fontWeight: FontWeight.w500,
                                    color: ink,
                                  ),
                              child: const Text('Swarm'),
                            ),
                            const SizedBox(width: 5),
                            AnimatedSwitcher(
                              duration: context.motion(quick),
                              child: WebIcon(
                                widget.swarm
                                    ? CupertinoIcons.checkmark
                                    : CupertinoIcons.arrow_down,
                                key: ValueKey(widget.swarm),
                                color: ink,
                                size: 15,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                ],
              ),
      ),
    );
  }

  Widget _choice(BuildContext context, int index, bool automatic) {
    final selected = index == _active && !automatic;
    return Expanded(
      child: AnimatedDefaultTextStyle(
        duration: context.motion(const Duration(milliseconds: 125)),
        style: DefaultTextStyle.of(context).style.copyWith(
          height: 1.2,
          fontSize: 14.5,
          fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
          color: !widget.enabled
              ? context.quiet
              : selected
              ? (widget.swarm ? context.bubbleInk : context.ink)
              : context.ink.withValues(alpha: automatic ? .48 : .64),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 3),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(_label(context, widget.stops[index]), maxLines: 1),
          ),
        ),
      ),
    );
  }

  Widget _rail(BuildContext context, bool automatic) {
    final native =
        widget.nativeReady &&
        IosSurface.available &&
        !(_pointer != null && _startedOnPreview);
    Widget artwork({bool dropOnly = false}) => RepaintBoundary(
      child: CustomPaint(
        painter: _EffortPainter(
          motion: _motion,
          color: context.tint,
          surface: context.dark
              ? Color.lerp(context.cell, context.ink, .14)!
              : context.cell,
          selected: context.bubble,
          track: context.wash,
          dimmed: automatic && !_pulling,
          levels: widget.stops.length,
          dropOnly: dropOnly,
        ),
      ),
    );
    final preview = Stack(
      fit: StackFit.expand,
      clipBehavior: Clip.none,
      children: [
        artwork(),
        Padding(
          padding: const EdgeInsets.fromLTRB(3, 0, 3, 8),
          child: Row(
            children: [
              for (var i = 0; i < widget.stops.length; i++)
                _choice(context, i, automatic),
            ],
          ),
        ),
      ],
    );
    if (!native) return preview;
    return Stack(
      fit: StackFit.expand,
      clipBehavior: Clip.none,
      children: [
        artwork(dropOnly: true),
        IosSurface(
          kind: SurfaceKind.effort,
          dark: context.dark,
          fallback: preview,
          control: {
            'scope': widget.stops.join('/'),
            'labels': [for (final stop in widget.stops) _label(context, stop)],
            // UIKit tracks horizontal movement itself. Never push the hovered
            // value back across the channel while the lens is in flight.
            'index': widget.automatic ? -1 : _index,
            'enabled': _canAdjust,
            'pulling': _pulling,
            'revision': _gestureRevision,
          },
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final stop = widget.stops[_active];
    final automatic = widget.automatic && !_dragging;
    final label = automatic
        ? context.tr('默认', 'Default')
        : _spoken(context, stop);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        _header(context),
        LayoutBuilder(
          builder: (context, constraints) {
            _width = constraints.maxWidth;
            final increase = _canAdjust && _index < widget.stops.length - 1;
            final decrease = _canAdjust && _index > 0;
            String valueOf(String text) => widget.swarm ? 'Swarm, $text' : text;
            return Semantics(
              identifier: 'astrion.effort',
              slider: true,
              label: context.tr('推理强度', 'Reasoning effort'),
              value: valueOf(label),
              hint: widget.onSwarm == null ? null : _hint(context),
              increasedValue: increase
                  ? valueOf(_spoken(context, widget.stops[_index + 1]))
                  : null,
              decreasedValue: decrease
                  ? valueOf(_spoken(context, widget.stops[_index - 1]))
                  : null,
              onIncrease: increase ? () => _step(1) : null,
              onDecrease: decrease ? () => _step(-1) : null,
              onTap: widget.onSwarm,
              child: Focus(
                canRequestFocus: _canAdjust || widget.onSwarm != null,
                onKeyEvent: _key,
                child: Listener(
                  key: const ValueKey('model-effort-slider'),
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: _down,
                  onPointerMove: _move,
                  onPointerUp: _up,
                  onPointerCancel: _up,
                  child: ExcludeSemantics(
                    child: AnimatedBuilder(
                      animation: _motion,
                      builder: (context, child) => Transform.translate(
                        offset: Offset(
                          0,
                          -9 * (_motion.drop.value / 29).clamp(0.0, 1.0),
                        ),
                        child: child,
                      ),
                      child: SizedBox(
                        height: 52,
                        child: _rail(context, automatic),
                      ),
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ],
    );
  }
}
