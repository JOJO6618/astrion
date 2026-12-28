part of 'style.dart';

// One transient surface per navigator, including sheets and attachment routes.
final _notices = Expando<OverlayEntry>();

void hint(
  BuildContext context,
  String message, {
  String? detail,
  String symbol = 'info',
  VoidCallback? onOpen,
  bool warning = false,
}) {
  if (!context.mounted || message.trim().isEmpty) return;
  final overlay = Overlay.maybeOf(context, rootOverlay: true);
  if (overlay == null) return;
  final previous = _notices[overlay];
  previous?.remove();
  previous?.dispose();
  late final OverlayEntry entry;
  entry = OverlayEntry(
    builder: (ctx) => _Notice(
      owner: context,
      message: message,
      detail: detail,
      symbol: symbol,
      onOpen: onOpen,
      warning: warning,
      remove: () {
        if (_notices[overlay] != entry || !overlay.mounted) return;
        _notices[overlay] = null;
        entry.remove();
        entry.dispose();
      },
    ),
  );
  _notices[overlay] = entry;
  overlay.insert(entry);
}

class _Notice extends StatefulWidget {
  const _Notice({
    required this.owner,
    required this.message,
    required this.detail,
    required this.symbol,
    required this.remove,
    required this.onOpen,
    required this.warning,
  });
  final BuildContext owner;
  final String message, symbol;
  final String? detail;
  final bool warning;
  final VoidCallback remove;
  final VoidCallback? onOpen;
  @override
  State<_Notice> createState() => _NoticeState();
}

class _NoticeState extends State<_Notice> with SingleTickerProviderStateMixin {
  late final animation = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 310),
    reverseDuration: const Duration(milliseconds: 195),
  );
  Timer? timer;
  bool leaving = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (timer != null || leaving) return;
    if (context.still) {
      animation.value = 1;
    } else {
      animation.forward();
    }
    timer = Timer(
      Duration(
        seconds: MediaQuery.accessibleNavigationOf(context)
            ? 9
            : widget.onOpen != null
            ? 5
            : 4,
      ),
      close,
    );
  }

  void close() {
    if (leaving) return;
    leaving = true;
    timer?.cancel();
    if (context.still) {
      widget.remove();
      return;
    }
    animation.reverse().whenComplete(() {
      if (mounted) widget.remove();
    });
  }

  @override
  void dispose() {
    timer?.cancel();
    animation.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final safe = MediaQuery.viewPaddingOf(context);
    return Positioned(
      // Clear the 44pt controls even at the highest point of the transition.
      top: safe.top + 56,
      right: safe.right + 14,
      child: AnimatedBuilder(
        animation: animation,
        builder: (ctx, child) {
          final t = leaving
              ? Curves.easeOutCubic.transform(animation.value)
              : settle.transform(animation.value);
          return Transform.translate(
            offset: Offset(10 * (1 - t), -8 * (1 - t)),
            child: Transform.scale(
              alignment: Alignment.topRight,
              scale: .88 + .12 * t,
              child: Opacity(opacity: t, child: child),
            ),
          );
        },
        child: Semantics(
          liveRegion: true,
          container: true,
          child: GestureDetector(
            key: const ValueKey('top-notice'),
            onTap: () {
              if (leaving) return;
              close();
              if (widget.owner.mounted) widget.onOpen?.call();
            },
            onVerticalDragEnd: (event) {
              if ((event.primaryVelocity ?? 0) < -60) close();
            },
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth:
                    (MediaQuery.sizeOf(context).width - safe.horizontal - 28)
                        .clamp(0, 350)
                        .toDouble(),
              ),
              child: Glass(
                radius: 23,
                opacity: .95,
                blur: 24,
                child: Material(
                  type: MaterialType.transparency,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(15, 10, 11, 10),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        WebIcon.named(
                          widget.symbol,
                          size: 18,
                          color: context.ink,
                        ),
                        const SizedBox(width: 10),
                        Flexible(
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                widget.message,
                                maxLines: 4,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  color: context.ink,
                                  fontSize: 14.5,
                                  height: 1.36,
                                  fontWeight: FontWeight.w500,
                                ),
                              ),
                              if (widget.detail?.isNotEmpty == true)
                                Text(
                                  widget.detail!,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    color: context.secondary,
                                    fontSize: 13,
                                    height: 1.45,
                                  ),
                                ),
                            ],
                          ),
                        ),
                        if (widget.onOpen != null)
                          Tap(
                            onTap: close,
                            label: context.tr('关闭', 'Close'),
                            size: 34,
                            child: WebIcon.named(
                              'x',
                              size: 15,
                              color: context.secondary,
                            ),
                          )
                        else
                          const SizedBox(width: 4),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
