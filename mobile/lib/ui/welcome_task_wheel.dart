part of 'home.dart';

/// Row zero is the summary. The initial scroll offset puts row one in focus.
class _TaskWheel extends StatefulWidget {
  const _TaskWheel({
    required this.tasks,
    required this.progress,
    required this.interactive,
    required this.summary,
    required this.entry,
  });

  final List<TaskInfo> tasks;
  final double progress;
  final bool interactive;
  final Widget summary;
  final Widget Function(TaskInfo task) entry;

  @override
  State<_TaskWheel> createState() => _TaskWheelState();
}

class _TaskWheelState extends State<_TaskWheel> {
  late double height;
  double get stride => height + 8;
  late final scroll = ScrollController(
    keepScrollOffset: false,
    initialScrollOffset: stride,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final line = MediaQuery.textScalerOf(context).scale(14);
    height = math.max(66.0, 24 + (line * 1.5).ceilToDouble() * 2);
  }

  @override
  void didUpdateWidget(_TaskWheel oldWidget) {
    super.didUpdateWidget(oldWidget);
    // Reset only after the cards have covered each other. An interrupted close
    // can still reverse from exactly the same fractional scroll position.
    if (widget.progress == 0 && oldWidget.progress != 0) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && widget.progress == 0 && scroll.hasClients) {
          scroll.jumpTo(stride);
        }
      });
    }
  }

  @override
  void dispose() {
    scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final p = widget.progress;
    final t = p.clamp(0.0, 1.0);
    return LayoutBuilder(
      builder: (context, bounds) {
        final frame = math.min(
          bounds.maxHeight,
          ui.lerpDouble(height + 16, stride * 3.97, p)!,
        );
        final fade =
            math.min(stride * .89, math.max(0.0, (frame - height) / 2)) * t;
        return SizedBox(
          key: const ValueKey('welcome-task-wheel'),
          height: frame,
          child: Stack(
            clipBehavior: Clip.none,
            children: [
              Positioned.fill(
                child: SingleChildScrollView(
                  controller: scroll,
                  primary: false,
                  clipBehavior: t == 0 ? Clip.none : Clip.hardEdge,
                  physics: widget.interactive
                      ? const ClampingScrollPhysics()
                      : const NeverScrollableScrollPhysics(),
                  // The viewport clips at the screen edges. The cards keep
                  // their inset inside it so their shadows can fill the gutter.
                  padding: const EdgeInsets.symmetric(
                    horizontal: _taskSideInset,
                  ),
                  child: SizedBox(
                    height: frame + widget.tasks.length * stride,
                    child: AnimatedBuilder(
                      animation: scroll,
                      builder: (context, _) => _rows(
                        context,
                        bounds.maxWidth - 2 * _taskSideInset,
                        frame,
                      ),
                    ),
                  ),
                ),
              ),
              // Fade the whole composition, including the native summary glass.
              if (fade > 0)
                for (final upper in [true, false]) _edge(context, upper, fade),
            ],
          ),
        );
      },
    );
  }

  Widget _rows(BuildContext context, double width, double frame) {
    // A batch of completions can shorten the list before the viewport reports
    // its corrected scroll extent. Lay out the new tail in that same frame.
    final offset = scroll.hasClients
        ? scroll.offset.clamp(0.0, widget.tasks.length * stride)
        : stride;
    final center = offset / stride;
    final t = widget.progress.clamp(0.0, 1.0);
    final start = math.max(3, center.floor() - 3);
    final end = math.min(widget.tasks.length, center.ceil() + 3);
    // Paint rear to front throughout the transition, including reversals.
    // Row zero always covers one, one covers two. Never sort by focus here.
    return Stack(
      key: const ValueKey('welcome-wheel-layers'),
      clipBehavior: Clip.none,
      children: [
        if (t > .48)
          for (int i = end; i >= start; i--)
            _row(context, i, center, width, frame, offset),
        for (int i = 2; i >= 0; i--)
          _row(context, i, center, width, frame, offset),
      ],
    );
  }

  Widget _row(
    BuildContext context,
    int index,
    double center,
    double width,
    double frame,
    double offset,
  ) {
    final p = widget.progress;
    final t = p.clamp(0.0, 1.0);
    final delta = index - center;
    final distance = delta.abs().clamp(0.0, 3.0);
    final depth = math.min(index, 2);
    final closedScale = (1 - depth * 20 / math.max(1.0, width)).clamp(.5, 1.0);
    final openScale = distance < 1
        ? 1 - .10 * math.pow(distance, 1.55).toDouble()
        : .90 - .12 * (distance - 1);
    final scale = ui.lerpDouble(closedScale, openScale, t)!;
    // Align bottom edges in the deck even though the cards have different scales.
    final closedY = depth * 8 - 8 + height * (1 - closedScale) / 2;
    final openY = delta.sign * stride * (distance - .036 * distance * distance);
    // Overshoot only the open spacing. A negative deck offset would reverse
    // the order of rows that share the same offscreen position.
    final y = (frame - height) / 2 + closedY * (1 - t) + openY * p;
    final light = (1 - .17 * distance - .073 * distance * distance).clamp(
      0.0,
      1.0,
    );
    // Restore opaque surfaces before stacked rows start overlapping. Deeper
    // rows disappear behind the second lip instead of bleeding through it.
    final alpha = index <= 2
        ? ui.lerpDouble(
            1,
            light,
            const Interval(.90, 1, curve: Curves.easeInOut).transform(t),
          )!
        : light * const Interval(.48, 1, curve: Curves.easeInOut).transform(t);
    final task = index == 0 ? null : widget.tasks[index - 1];
    final visible = y + height > 0 && y < frame && alpha > .01;
    final middle = y + height / 2;
    final enabled =
        visible &&
        (index == 0 || widget.interactive) &&
        (t < 1 || (middle >= 0 && middle <= frame));
    final id = task?.id;
    return Positioned(
      key: ValueKey(('wheel-row', id)),
      left: 0,
      right: 0,
      top: offset + y,
      height: height,
      child: IgnorePointer(
        ignoring: !enabled,
        child: ExcludeSemantics(
          excluding: !enabled,
          child: TickerMode(
            enabled: visible,
            child: Transform.scale(
              key: ValueKey(('wheel-scale', id)),
              scale: scale,
              child: Opacity(
                key: ValueKey(('wheel-depth', id)),
                opacity: alpha,
                child: task == null
                    ? widget.summary
                    : _card(context, task, t, distance),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _card(BuildContext context, TaskInfo task, double t, double distance) {
    final focus = math.exp(-1.8 * distance * distance) * t;
    return DecoratedBox(
      key: ValueKey(('welcome-task-back', task.id)),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(19),
        color: context.cell,
        border: Border.all(color: context.wash, width: .7),
        boxShadow: [
          BoxShadow(
            offset: Offset(0, 1 + 5 * focus),
            blurRadius: 5 + 15 * focus,
            color: Colors.black.withValues(alpha: .025 + .075 * focus),
          ),
        ],
      ),
      child: t == 0
          ? null
          : Opacity(
              opacity: const Interval(.26, .92).transform(t),
              child: widget.entry(task),
            ),
    );
  }

  Widget _edge(BuildContext context, bool upper, double fade) => Positioned(
    top: upper ? 0 : null,
    bottom: upper ? null : 0,
    left: 0,
    right: 0,
    height: fade,
    child: IgnorePointer(
      child: DecoratedBox(
        decoration: BoxDecoration(
          gradient: LinearGradient(
            begin: upper ? Alignment.topCenter : Alignment.bottomCenter,
            end: upper ? Alignment.bottomCenter : Alignment.topCenter,
            colors: [
              context.paper,
              context.paper.withValues(alpha: .76),
              context.paper.withValues(alpha: .2),
              context.paper.withValues(alpha: 0),
            ],
            stops: const [0, .25, .7, 1],
          ),
        ),
      ),
    ),
  );
}
