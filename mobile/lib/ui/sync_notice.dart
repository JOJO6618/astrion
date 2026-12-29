import 'package:flutter/material.dart';

import 'style.dart';

/// One reversible transition, including a reconnect during dismissal.
class SyncNotice extends StatefulWidget {
  const SyncNotice({
    super.key,
    required this.visible,
    required this.offline,
    required this.onRefresh,
    this.progress = false,
  });

  final bool visible, offline, progress;
  final VoidCallback onRefresh;

  @override
  State<SyncNotice> createState() => _SyncNoticeState();
}

class _SyncNoticeState extends State<SyncNotice>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 260),
    reverseDuration: const Duration(milliseconds: 190),
  );
  bool _offline = false, _progress = false;
  bool _still = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _still = context.still;
    _update();
  }

  @override
  void didUpdateWidget(SyncNotice oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.visible != widget.visible ||
        oldWidget.offline != widget.offline ||
        oldWidget.progress != widget.progress) {
      _update();
    }
  }

  void _update() {
    // Preserve the departing label until the slide-out completes.
    if (widget.visible) {
      _offline = widget.offline;
      _progress = widget.progress;
    }
    if (_still) {
      _motion.value = widget.visible ? 1 : 0;
    } else if (widget.visible) {
      _motion.forward();
    } else {
      _motion.reverse();
    }
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _motion,
    builder: (context, child) {
      if (_motion.isDismissed) return const SizedBox.shrink();
      final t = Curves.easeOutCubic.transform(_motion.value);
      return IgnorePointer(
        ignoring: !widget.visible || _progress,
        child: ExcludeSemantics(
          excluding: !widget.visible,
          child: FractionalTranslation(
            translation: Offset(0, (t - 1) * 1.25),
            child: Opacity(opacity: t, child: child),
          ),
        ),
      );
    },
    child: Center(
      child: Tap(
        onTap: widget.onRefresh,
        child: Glass(
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 5, horizontal: 12),
            child: Text(
              _offline
                  ? context.tr('离线，轻点重连', 'Offline. Tap to reconnect')
                  : _progress
                  ? context.tr('正在同步最新进度', 'Syncing latest progress')
                  : context.tr('正在同步本地记录', 'Syncing saved chats'),
              style: const TextStyle(fontSize: 13),
            ),
          ),
        ),
      ),
    ),
  );
}
