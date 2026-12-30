part of 'home.dart';

const _taskSideInset = 22.0;

List<TaskInfo> _welcomeActivity(List<TaskInfo> tasks) {
  final seen = <(Lane, String?, String)>{};
  return [
    for (final waiting in [true, false])
      for (final task in tasks)
        if (task.waiting == waiting &&
            (waiting || task.running) &&
            seen.add((task.lane, task.workspaceId, task.conversationId)))
          task,
  ];
}

class _WelcomeTasks extends StatefulWidget {
  const _WelcomeTasks({
    super.key,
    required this.tasks,
    required this.editing,
    required this.short,
    required this.lift,
    required this.dock,
    required this.open,
  });

  final List<TaskInfo> tasks;
  final bool editing, short;
  final double lift, dock;
  final ValueChanged<ThreadInfo> open;

  @override
  State<_WelcomeTasks> createState() => _WelcomeTasksState();
}

class _WelcomeTasksState extends State<_WelcomeTasks>
    with SingleTickerProviderStateMixin {
  bool expanded = false;
  List<TaskInfo> get active => widget.tasks;
  late final AnimationController motion;
  bool still = false;

  @override
  void initState() {
    super.initState();
    motion = AnimationController.unbounded(vsync: this, value: 0);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    still = context.still;
    if (still) motion.value = expanded ? 1 : 0;
  }

  void _move(bool open) {
    expanded = open;
    final wheel = active.length > 3;
    if (still || widget.short || active.length < 2) {
      motion.value = open ? 1 : 0;
      return;
    }
    motion.animateTo(
      open ? 1 : 0,
      duration: Duration(milliseconds: wheel ? (open ? 310 : 165) : 265),
      curve: !wheel
          ? Curves.easeInOutCubic
          : open
          ? const Cubic(.20, .95, .32, 1.12)
          : Curves.easeOutCubic,
    );
  }

  @override
  void didUpdateWidget(_WelcomeTasks oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (expanded && (widget.editing || widget.short || active.length < 2)) {
      _move(false);
    }
  }

  @override
  void dispose() {
    motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ios = defaultTargetPlatform == TargetPlatform.iOS;
    // Keep the welcome text still until the actual keyboard starts moving.
    // Let the fading cards give up space more slowly than the composer rises.
    final travel = 120 + 6 * MediaQuery.textScalerOf(context).scale(14);
    if (active.isEmpty || widget.short) return const SizedBox.shrink();
    final amount = context.still
        ? (widget.editing ? 0.0 : 1.0)
        : ios
        ? (1 - widget.lift / travel).clamp(0.0, 1.0)
        : widget.dock;
    final opacity = const Interval(
      .2,
      1,
      curve: Curves.easeInOut,
    ).transform(amount);
    final hidden = opacity < 1;
    return Align(
      alignment: Alignment.topCenter,
      heightFactor: amount,
      child: IgnorePointer(
        ignoring: hidden,
        child: ExcludeSemantics(
          excluding: hidden,
          child: Opacity(
            key: const ValueKey('welcome-task-opacity'),
            opacity: opacity,
            child: Transform.scale(
              scale: .965 + .035 * opacity,
              child: Padding(
                padding: const EdgeInsets.only(top: 24, bottom: 8),
                child: TickerMode(
                  enabled: opacity > 0,
                  child: AnimatedBuilder(
                    animation: motion,
                    builder: (context, _) => _deck(context, motion.value),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  // The front card sits on a solid background, even when the stack opens.
  Widget _front({required Widget child}) {
    const corners = BorderRadius.all(Radius.circular(19));
    return DecoratedBox(
      key: const ValueKey('welcome-task-surface'),
      decoration: BoxDecoration(
        color: context.cell,
        borderRadius: corners,
        border: Border.all(color: context.wash, width: .5),
        boxShadow: context.floatingShadows,
      ),
      child: ClipRRect(borderRadius: corners, child: child),
    );
  }

  Widget _deck(BuildContext context, double value) {
    final count = active.length;
    final stacked = count > 1 && !expanded;
    final progress = value.clamp(0.0, 1.0);
    void toggle() => setState(() => _move(!expanded));
    if (count > 3) {
      return _TaskWheel(
        tasks: active,
        progress: value,
        interactive: expanded && progress == 1,
        summary: _front(
          child: Tap(
            key: const ValueKey('welcome-task-toggle'),
            label: expanded
                ? context.tr('收起任务', 'Collapse tasks')
                : context.tr('展开任务', 'Expand tasks'),
            scale: .98,
            onTap: toggle,
            child: Padding(
              padding: const EdgeInsets.only(left: 12, right: 18),
              child: Row(
                children: [
                  const SizedBox(
                    width: 38,
                    child: Center(child: RunningDot.card()),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Text(
                      context.tr(
                        '$count 个对话运行中',
                        '$count conversations running',
                      ),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(
                        fontSize: 15,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                  ),
                  Transform.rotate(
                    angle: math.pi * progress,
                    child: WebIcon.named(
                      'chevron-down',
                      size: 17,
                      color: context.secondary,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
        entry: (task) => _entry(context, task, null),
      );
    }
    final first = _front(
      child: Row(
        children: [
          Expanded(
            child: _entry(context, active.first, stacked ? toggle : null),
          ),
          if (count > 1)
            Tap(
              key: const ValueKey('welcome-task-toggle'),
              label: stacked
                  ? context.tr('展开任务', 'Expand tasks')
                  : context.tr('收起任务', 'Collapse tasks'),
              onTap: toggle,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 14),
                child: SizedBox(
                  height: 48,
                  child: Row(
                    children: [
                      Text(
                        '$count',
                        style: TextStyle(
                          color: context.secondary,
                          fontSize: 14,
                        ),
                      ),
                      const SizedBox(width: 5),
                      Transform.rotate(
                        angle: math.pi * progress,
                        child: WebIcon.named(
                          'chevron-down',
                          size: 15,
                          color: context.secondary,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: _taskSideInset),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        verticalDirection: VerticalDirection.up,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (int i = count - 1; i > 0; i--)
            _behind(context, active[i], i, progress),
          first,
        ],
      ),
    );
  }

  Widget _behind(BuildContext context, TaskInfo task, int depth, double t) {
    final inset = math.min(depth, 2) * 10 * (1 - t);
    return Padding(
      key: ValueKey(('welcome-task-back', task.id)),
      padding: EdgeInsets.fromLTRB(inset, depth <= 2 ? 8 : 8 * t, inset, 0),
      child: Align(
        alignment: Alignment.bottomCenter,
        heightFactor: t,
        child: DecoratedBox(
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(19),
            color: Color.lerp(context.sheetControl, context.cell, t)!,
            border: Border.all(color: context.wash, width: .7),
          ),
          child: IgnorePointer(
            ignoring: t < 1,
            child: Opacity(
              opacity: const Interval(.55, 1).transform(t),
              child: t == 0
                  ? const SizedBox(height: 40, width: double.infinity)
                  : _entry(context, task, null),
            ),
          ),
        ),
      ),
    );
  }

  Widget _entry(BuildContext context, TaskInfo task, VoidCallback? expand) {
    return Tap(
      key: ValueKey(('welcome-task', task.id)),
      onTap: expand ?? () => widget.open(task.thread),
      scale: .98,
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Row(
          children: [
            SizedBox(
              width: 38,
              child: Center(
                child: task.waiting
                    ? WebIcon(
                        CupertinoIcons.question_circle,
                        color: context.tint,
                      )
                    : const RunningDot.card(),
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    task.waiting
                        ? context.tr('等待你处理', 'Needs your input')
                        : context.tr('继续查看任务', 'Follow this task'),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  Text(
                    task.title.isEmpty
                        ? context.tr('新对话', 'New chat')
                        : task.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 14, color: context.secondary),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
