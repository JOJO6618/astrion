part of 'model_picker.dart';

/// Only the fixed control area observes route status. Keep the catalogue and
/// the sheet transition free of platform view creation during the entrance.
class _ModeControlPhase extends StatusTransitionWidget {
  const _ModeControlPhase({required super.animation, required this.builder});

  final Widget Function(BuildContext, bool) builder;

  @override
  Widget build(BuildContext context) => builder(context, animation.isCompleted);
}

class _ModesPanel extends StatefulWidget {
  const _ModesPanel({
    super.key,
    required this.model,
    required this.modes,
    required this.locked,
    required this.agent,
    required this.onChange,
  });

  final ModelChoice model;
  final _Modes modes;
  final bool locked, agent;
  final ValueChanged<_Modes> onChange;

  @override
  State<_ModesPanel> createState() => _ModesPanelState();
}

class _ModesPanelState extends State<_ModesPanel> {
  String? _memory;

  void _stop(String value) {
    final state = widget.modes;
    final thinking = value != 'none';
    final explicit = value != 'none' && value != 'on';
    if (explicit) _memory = value;
    widget.onChange((
      thinking: thinking,
      effort: explicit ? value : state.effort,
      fast: state.fast,
      swarm: state.swarm,
    ));
  }

  Widget _toggle(
    bool native,
    String key,
    String text,
    bool value,
    VoidCallback? toggle,
  ) {
    if (!IosSurface.available) {
      return _ModeSwitch(
        key: ValueKey(key),
        id: key,
        title: text,
        checked: value,
        change: toggle,
      );
    }
    return SizedBox(
      key: ValueKey(key),
      height: 49,
      child: Row(
        children: [
          Expanded(
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              excludeFromSemantics: true,
              onTap: toggle,
              child: Align(
                alignment: Alignment.centerLeft,
                child: ExcludeSemantics(
                  child: Text(
                    text,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 16,
                      color: toggle == null ? context.quiet : context.ink,
                    ),
                  ),
                ),
              ),
            ),
          ),
          PhoneSwitch(
            id: key,
            label: text,
            value: value,
            nativeReady: native,
            onChanged: toggle == null ? null : (_) => toggle(),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (!IosSurface.available) return _controls(context, false);
    return _ModeControlPhase(
      animation: ModalRoute.of(context)?.animation ?? kAlwaysCompleteAnimation,
      builder: _controls,
    );
  }

  Widget _controls(BuildContext context, bool native) {
    final model = widget.model;
    final state = widget.modes;
    final stops = model.stops;
    final showSlider = stops.length >= 2 || (widget.agent && stops.isNotEmpty);
    final showFast = model.isChatgpt;
    if (!showSlider && !showFast && !model.hasEffort) {
      return const SizedBox.shrink();
    }
    if (state.effort != null && model.efforts.contains(state.effort)) {
      _memory = state.effort;
    }
    final current = model.fallbackEffort(_memory);
    final automatic = state.thinking && model.hasEffort && state.effort == null;
    return LayoutBuilder(
      builder: (context, bounds) {
        final compact = bounds.maxHeight < 208 && bounds.maxWidth >= 246;
        return DecoratedBox(
          decoration: BoxDecoration(
            border: Border(top: BorderSide(color: context.wash)),
          ),
          child: Padding(
            padding: EdgeInsets.fromLTRB(
              compact ? 8 : 22,
              6,
              compact ? 12 : 22,
              8,
            ),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (showSlider)
                  ModelEffortSlider(
                    nativeReady: native,
                    stops: stops,
                    value: !state.thinking && stops.contains('none')
                        ? 'none'
                        : current ?? stops.last,
                    automatic: automatic,
                    enabled: !widget.locked,
                    swarm: state.swarm,
                    onChange: _stop,
                    onSwarm: !widget.agent
                        ? null
                        : () => widget.onChange((
                            thinking: state.thinking,
                            effort: state.effort,
                            fast: state.fast,
                            swarm: !state.swarm,
                          )),
                  ),
                Flex(
                  direction: compact ? Axis.horizontal : Axis.vertical,
                  mainAxisSize: MainAxisSize.min,
                  spacing: compact ? 10 : 0,
                  children: [
                    if (model.hasEffort)
                      _switchCell(
                        compact,
                        _toggle(
                          native,
                          'default-reasoning',
                          context.tr('默认推理', 'Default effort'),
                          automatic,
                          widget.locked
                              ? null
                              : () => widget.onChange((
                                  thinking: true,
                                  effort: automatic ? current : null,
                                  fast: state.fast,
                                  swarm: state.swarm,
                                )),
                        ),
                      ),
                    if (showFast)
                      _switchCell(
                        compact,
                        Tooltip(
                          message: model.fastAvailable
                              ? context.tr(
                                  '模型输出更快，但会消耗更多额度',
                                  'Faster output uses more of your allowance',
                                )
                              : context.tr(
                                  '该模型不支持高速模式',
                                  'Fast mode is unavailable for this model',
                                ),
                          child: _toggle(
                            native,
                            'chatgpt-fast',
                            context.tr('高速模式', 'Fast mode'),
                            model.fastAvailable && state.fast,
                            widget.locked || !model.fastAvailable
                                ? null
                                : () => widget.onChange((
                                    thinking: state.thinking,
                                    effort: state.effort,
                                    fast: !state.fast,
                                    swarm: state.swarm,
                                  )),
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _switchCell(bool compact, Widget child) =>
      compact ? Expanded(child: child) : child;
}

/// The whole row is a touch target. The thumb can also be dragged and
/// released on either side without toggling the adjacent setting.
class _ModeSwitch extends StatefulWidget {
  const _ModeSwitch({
    super.key,
    required this.id,
    required this.title,
    required this.checked,
    this.change,
  });
  final String id;
  final String title;
  final bool checked;
  final VoidCallback? change;
  @override
  State<_ModeSwitch> createState() => _ModeSwitchState();
}

class _ModeSwitchState extends State<_ModeSwitch> {
  bool down = false;
  double? drag;
  double get value => widget.checked ? 1 : 0;

  void reset() => setState(() {
    drag = null;
    down = false;
  });
  void change() {
    if (widget.change == null) return;
    if (context.vibrates) HapticFeedback.selectionClick();
    widget.change!();
  }

  @override
  Widget build(BuildContext context) {
    final enabled = widget.change != null;
    final duration = context.motion(quick);
    final position = drag ?? value;
    final pressed = down || drag != null;
    return Semantics(
      identifier: 'astrion.switch.${widget.id}',
      label: widget.title,
      toggled: widget.checked,
      enabled: enabled,
      onTap: enabled ? change : null,
      child: ExcludeSemantics(
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTapDown: enabled ? (_) => setState(() => down = true) : null,
          onTapUp: enabled ? (_) => reset() : null,
          onTap: enabled ? change : null,
          onTapCancel: () => setState(() => down = false),
          onHorizontalDragStart: enabled
              ? (_) => setState(() => drag = value)
              : null,
          onHorizontalDragUpdate: enabled
              ? (e) => setState(
                  () => drag = ((drag ?? value) + e.delta.dx / 22).clamp(0, 1),
                )
              : null,
          onHorizontalDragEnd: enabled
              ? (e) {
                  final velocity = e.primaryVelocity ?? 0;
                  final checked = velocity.abs() > 230
                      ? velocity > 0
                      : (drag ?? value) >= .5;
                  reset();
                  if (checked != widget.checked) change();
                }
              : null,
          onHorizontalDragCancel: reset,
          child: SizedBox(
            height: 49,
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    widget.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 16,
                      color: enabled ? context.ink : context.quiet,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                AnimatedContainer(
                  key: ValueKey('track-${widget.title}'),
                  duration: drag == null ? duration : Duration.zero,
                  curve: settle,
                  width: 49,
                  height: 28,
                  padding: const EdgeInsets.all(3),
                  decoration: BoxDecoration(
                    borderRadius: BorderRadius.circular(24),
                    color: Color.lerp(
                      context.ink.withValues(
                        alpha: enabled ? (context.dark ? .22 : .135) : .06,
                      ),
                      context.tint,
                      position,
                    ),
                  ),
                  child: AnimatedAlign(
                    duration: drag == null ? duration : Duration.zero,
                    curve: Curves.easeOutBack,
                    alignment: Alignment(2 * position - 1, 0),
                    child: AnimatedContainer(
                      duration: duration,
                      curve: settle,
                      width: pressed ? 31 : 26,
                      height: 22,
                      decoration: BoxDecoration(
                        color: Colors.white,
                        borderRadius: BorderRadius.circular(18),
                        boxShadow: const [
                          BoxShadow(
                            color: Color(0x26000000),
                            offset: Offset(0, 1),
                            blurRadius: 3,
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
