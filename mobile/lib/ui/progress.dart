part of 'style.dart';

/// A conversation can be running even when no list data is loading.
class RunningDot extends StatefulWidget {
  const RunningDot({super.key});

  @override
  State<RunningDot> createState() => _RunningDotState();
}

class _RunningDotState extends State<RunningDot>
    with SingleTickerProviderStateMixin {
  late final pulse = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 900),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (context.still) {
      pulse.value = 1;
    } else if (!pulse.isAnimating) {
      pulse.repeat(reverse: true);
    }
  }

  @override
  void dispose() {
    pulse.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: context.tr('运行中', 'Running'),
    child: SizedBox.square(
      dimension: 12,
      child: Center(
        child: AnimatedBuilder(
          animation: pulse,
          builder: (context, _) {
            final t = Curves.easeInOut.transform(pulse.value);
            return Container(
              width: 7 + t,
              height: 7 + t,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: context.tint.withValues(alpha: .38 + .62 * t),
              ),
            );
          },
        ),
      ),
    ),
  );
}

class UnreadCompletionDot extends StatelessWidget {
  const UnreadCompletionDot({super.key});

  @override
  Widget build(BuildContext context) => Semantics(
    label: context.tr('已完成，未查看', 'Completed, unread'),
    child: SizedBox.square(
      dimension: 12,
      child: Center(
        child: Container(
          width: 8,
          height: 8,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: CupertinoColors.systemGreen.resolveFrom(context),
          ),
        ),
      ),
    ),
  );
}

/// Only use the spinner for loading.
class WaitPulse extends StatelessWidget {
  const WaitPulse({super.key, this.radius = 10, this.color});

  final double radius;
  final Color? color;

  @override
  Widget build(BuildContext context) => Semantics(
    label: context.tr('加载中', 'Loading'),
    child: CupertinoActivityIndicator(
      animating: !context.still,
      radius: radius,
      color: color ?? context.secondary,
    ),
  );
}

class PullRefresh extends StatefulWidget {
  const PullRefresh({
    super.key,
    required this.onRefresh,
    required this.child,
    this.edgeOffset = 0,
  });
  final Future<void> Function() onRefresh;
  final Widget child;
  final double edgeOffset;

  @override
  State<PullRefresh> createState() => _PullRefreshState();
}

class _PullRefreshState extends State<PullRefresh> {
  bool showing = false;
  void _changed(RefreshIndicatorStatus? status) {
    final next =
        status == RefreshIndicatorStatus.armed ||
        status == RefreshIndicatorStatus.snap ||
        status == RefreshIndicatorStatus.refresh;
    if (mounted && next != showing) setState(() => showing = next);
  }

  @override
  Widget build(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      RefreshIndicator.noSpinner(
        onRefresh: widget.onRefresh,
        onStatusChange: _changed,
        child: widget.child,
      ),
      if (showing)
        Positioned(
          top: widget.edgeOffset + 6,
          left: 0,
          right: 0,
          child: const IgnorePointer(child: Center(child: WaitPulse())),
        ),
    ],
  );
}
