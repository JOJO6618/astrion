import 'dart:math' as math;

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../data/conversations.dart';
import 'composer_edge.dart';
import 'editor.dart';
import 'style.dart';
import 'transcript.dart' show RichReply;

part 'decision_content.dart';
part 'decision_controls.dart';

typedef _Identity = ({
  String scope,
  String? task,
  String kind,
  String id,
  String stamp,
});

class _Draft {
  int selected = -1;
  String text = '';
  double offset = 0;
  bool folded = false, tall = false, details = false;
}

/// Kept in the home view, never in a cached conversation. Only the live
/// pending list can authorize a submission or make a saved draft visible.
class DecisionCard extends StatefulWidget {
  const DecisionCard({
    super.key,
    required this.data,
    required this.scope,
    required this.extent,
    required this.focus,
    required this.available,
    required this.hidden,
  });
  final Conversations data;
  final String scope;
  final AnimationController extent;
  final FocusNode focus;
  final double available;
  final bool hidden;

  @override
  State<DecisionCard> createState() => _DecisionState();
}

class _DecisionState extends State<DecisionCard> {
  static const gap = 12.0, compact = 44.0;
  final _drafts = <_Identity, _Draft>{};
  final _measure = GlobalKey();
  final _text = TextEditingController();
  late final ScrollController _scroll = ScrollController(
    keepScrollOffset: false,
  );
  PendingAction? _shown;
  _Identity? _key;
  Object? _owner;
  late _Draft _draft;
  bool _leaving = false, _scheduled = false, _dragging = false;
  bool? _sending;
  double _target = 0, _start = 0, _drag = 0;
  int _duration = 320, _direction = 0;
  Conversations get _data => widget.data;
  AnimationController get _height => widget.extent;
  PendingAction get action => _shown!;
  bool get _question => action.kind == 'question' || action.kind == 'asta';
  bool get _blocked =>
      _sending != null ||
      _leaving ||
      _data.cached ||
      _data.offline ||
      _data.loading ||
      _data.sending ||
      _data.stopping;
  _Identity _id(PendingAction a) => (
    scope: widget.scope,
    task: a.taskId,
    kind: a.kind,
    id: a.id,
    stamp: a.stamp,
  );

  @override
  void initState() {
    super.initState();
    _height.addStatusListener(_finished);
    _sync();
  }

  @override
  void didUpdateWidget(DecisionCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    _sync();
  }

  void _finished(AnimationStatus status) {
    if (_leaving && _height.value == 0 && !_height.isAnimating && mounted) {
      setState(() {
        _shown = null;
        _key = null;
        _leaving = false;
      });
    }
  }

  void _sync() {
    final list = _data.pending;
    final changed =
        _key?.scope != widget.scope || !identical(_owner, _data.modelOwner);
    if (!widget.hidden && !_data.cached && !_data.loading && !_data.offline) {
      _drafts.removeWhere(
        (k, _) => k.scope == widget.scope && !list.any((a) => _id(a) == k),
      );
    }
    if (widget.hidden || list.isEmpty) {
      if (_shown == null || _leaving) return;
      _saveScroll();
      _leaving = true;
      _dragging = false;
      _sending = null;
      _duration = changed || widget.hidden ? 0 : 230;
      _schedule();
      return;
    }
    final current = list.where((a) => _id(a) == _key).firstOrNull;
    if (current != null && !_leaving && !changed) {
      _shown = current;
      return;
    }
    final batch = _shown?.batchId;
    final next = !changed && batch != null
        ? list.where((a) => a.batchId == batch).firstOrNull ?? list.first
        : list.first;
    _select(next, entering: changed || _leaving || _shown == null);
  }

  void _saveScroll() {
    if (_shown != null && _scroll.hasClients) _draft.offset = _scroll.offset;
  }

  void _select(PendingAction next, {bool entering = false}) {
    _saveScroll();
    _direction = entering
        ? 0
        : next.batchIndex < action.batchIndex
        ? -1
        : 1;
    _key = _id(next);
    _owner = _data.modelOwner;
    _shown = next;
    _sending = null;
    _leaving = _dragging = false;
    _draft = _drafts.remove(_key) ?? _Draft();
    _drafts[_key!] = _draft;
    while (_drafts.length > 64) {
      _drafts.remove(_drafts.keys.first);
    }
    _text.value = TextEditingValue(
      text: _draft.text,
      selection: TextSelection.collapsed(offset: _draft.text.length),
    );
    _duration = entering ? 320 : 220;
    final key = _key;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _key != key || _leaving) return;
      if (_scroll.hasClients) {
        _scroll.jumpTo(
          _draft.offset.clamp(0.0, _scroll.position.maxScrollExtent),
        );
      }
    });
    _schedule();
  }

  void _schedule() {
    if (_scheduled) return;
    _scheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scheduled = false;
      if (!mounted || _dragging || _shown == null) return;
      final h = _measure.currentContext?.size?.height;
      if (!_leaving && !_draft.folded && h == null) return;
      final target = _leaving ? 0.0 : gap + (_draft.folded ? compact : h!);
      if (_target == target &&
          (_height.isAnimating || _height.value == target)) {
        if (_leaving && _height.value == 0) _finished(_height.status);
        return;
      }
      _target = target;
      final ms = _duration;
      _duration = 195;
      if (context.still || ms == 0) {
        _height.value = target;
        _finished(_height.status);
      } else {
        _height.animateTo(
          target,
          duration: Duration(milliseconds: ms),
          curve: _leaving ? vanish : drift,
        );
      }
    });
  }

  void _update(VoidCallback update) => setState(update);

  void _fold(bool value) {
    if (value) widget.focus.unfocus();
    setState(() {
      _draft.folded = value;
      _dragging = false;
      _duration = value ? 260 : 300;
    });
  }

  double get _limit => math.max(compact, widget.available - gap);
  double _cap(bool tall) => math.min(
    _limit,
    math.max(240.0, MediaQuery.sizeOf(context).height * (tall ? .70 : .45)),
  );

  Widget _handle(Widget child) => GestureDetector(
    behavior: HitTestBehavior.opaque,
    onVerticalDragStart: (_) {
      _height.stop();
      _start = _height.value;
      _drag = 0;
      _dragging = true;
    },
    onVerticalDragUpdate: (d) {
      if (!_dragging) return;
      _drag -= d.delta.dy;
      _height.value = (_start + _drag).clamp(compact + gap, _cap(true) + gap);
    },
    onVerticalDragCancel: () => _fold(_draft.folded),
    onVerticalDragEnd: (d) {
      if (!_dragging) return;
      final delta = _drag - (d.primaryVelocity ?? 0) * .12;
      if (delta > 30) {
        _draft.tall = !_draft.folded || _height.value > _cap(false) + gap;
        _fold(false);
      } else if (delta < -30 &&
          _draft.tall &&
          _height.value > compact + gap + 60) {
        _draft.tall = false;
        _fold(false);
      } else {
        _fold(delta < -30 || _draft.folded);
      }
    },
    child: child,
  );

  Future<void> _submit(bool allow) async {
    if (_blocked || !identical(_owner, _data.modelOwner)) return;
    final key = _key;
    final selected = _draft.selected;
    final note = _text.text.trim();
    if (_question && allow && selected < 0 && note.isEmpty) return;
    setState(() => _sending = allow);
    if (context.vibrates) HapticFeedback.selectionClick();
    try {
      await _data.respond(
        action,
        allow: allow,
        optionIndex: _question ? (allow ? selected : -1) : null,
        answer: action.kind == 'plan' || (_question && allow) ? note : null,
      );
    } finally {
      if (mounted && _key == key && !_leaving) setState(() => _sending = null);
    }
  }

  @override
  void dispose() {
    _height.removeStatusListener(_finished);
    _text.dispose();
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_shown == null) return const SizedBox.shrink();
    _schedule();
    final cap = _dragging
        ? math.max(_cap(_draft.tall), _height.value - gap)
        : _cap(_draft.tall);
    final folded = _draft.folded && !_dragging;
    final hide = widget.hidden || _key?.scope != widget.scope;
    final panel = NotificationListener<SizeChangedLayoutNotification>(
      onNotification: (_) {
        _schedule();
        return false;
      },
      child: SizeChangedLayoutNotifier(
        key: _measure,
        child: TextFieldTapRegion(child: _panel(context, cap)),
      ),
    );
    return AnimatedBuilder(
      animation: _height,
      child: panel,
      builder: (context, child) {
        final total = hide ? 0.0 : math.min(_height.value, _limit + gap);
        final h = math.max(0.0, total - gap);
        final progress =
            ((h - compact) / math.max(1.0, _target - gap - compact)).clamp(
              0.0,
              1.0,
            );
        final opacity = _leaving
            ? (h / 140).clamp(0.0, 1.0)
            : (h / compact).clamp(0.0, 1.0);
        final radius = BorderRadius.circular(22 + 2 * progress);
        return Padding(
          padding: EdgeInsets.fromLTRB(
            composerSideInset,
            0,
            composerSideInset,
            total - h,
          ),
          child: IgnorePointer(
            ignoring: _leaving || h < compact,
            child: Opacity(
              opacity: opacity,
              child: Container(
                key: const ValueKey('decision-card'),
                height: h,
                width: double.infinity,
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(
                  borderRadius: radius,
                  color: context.dark ? context.cell : context.paper,
                  boxShadow: [
                    BoxShadow(
                      color: Colors.black.withValues(
                        alpha: context.dark ? .22 : .095,
                      ),
                      blurRadius: 30,
                      offset: const Offset(0, 7),
                    ),
                  ],
                ),
                child: Stack(
                  children: [
                    Positioned(
                      top: 0,
                      left: 0,
                      right: 0,
                      child: ExcludeFocus(
                        excluding: folded || _leaving,
                        child: ExcludeSemantics(
                          excluding: folded || _leaving,
                          child: IgnorePointer(
                            ignoring: folded,
                            child: AnimatedOpacity(
                              opacity: folded || _leaving ? 0 : 1,
                              duration: context.motion(
                                const Duration(milliseconds: 120),
                              ),
                              child: child,
                            ),
                          ),
                        ),
                      ),
                    ),
                    if (folded || _dragging || _height.isAnimating)
                      Positioned(
                        bottom: 0,
                        left: 0,
                        right: 0,
                        child: IgnorePointer(
                          ignoring: !folded,
                          child: Opacity(
                            opacity: _leaving
                                ? 0
                                : (1 - (h - compact) / 48).clamp(0.0, 1.0),
                            child: _handle(_compact(context)),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
