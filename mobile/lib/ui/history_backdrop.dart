import 'dart:ui' as ui;
import 'package:flutter/widgets.dart';
import 'ios_surface.dart';
import 'style.dart';

/// Freeze only the conversation. The iOS system material, search, workspace
/// sections and the buttons in HistoryGlass are painted above it.
class HistoryBackdrop extends StatefulWidget {
  const HistoryBackdrop({
    super.key,
    required this.progress,
    required this.body,
    this.chrome = const [],
  });
  final List<Widget> chrome;
  final Animation<double> progress;
  final Widget body;

  @override
  State<HistoryBackdrop> createState() => _HistoryBackdropState();
}

class _HistoryBackdropState extends State<HistoryBackdrop>
    with WidgetsBindingObserver {
  final _snapshot = SnapshotController();
  bool _memoryPressure = false, _paused = false;
  (Color, bool, double)? _appearance;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final appearance = (
      context.paper,
      context.still,
      MediaQuery.devicePixelRatioOf(context),
    );
    if (_appearance != appearance) {
      _appearance = appearance;
      _snapshot.clear();
    }
  }

  @override
  void didHaveMemoryPressure() {
    _snapshot.allowSnapshotting = false;
    setState(() => _memoryPressure = widget.progress.isCompleted);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) _snapshot.allowSnapshotting = false;
    setState(() => _paused = state != AppLifecycleState.resumed);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _snapshot.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: AnimatedBuilder(
      animation: widget.progress,
      child: ColoredBox(
        color: context.paper,
        child: IosSurface.available
            ? widget.body
            : Stack(
                fit: StackFit.expand,
                children: [widget.body, ...widget.chrome],
              ),
      ),
      builder: (context, page) {
        final t = widget.progress.value;
        final open = widget.progress.isCompleted;
        if (!open) _memoryPressure = false;
        final flat = open && (_memoryPressure || _paused || context.still);
        final freeze = open && !flat;
        _snapshot.allowSnapshotting = freeze;
        final native = IosSurface.available && !context.still;
        // A Flutter snapshot cannot contain UIKit. Freeze the source
        // behind the same native effect through drag, rest and reversal.
        final blur = !flat && !context.still && !native ? 22 * t : 0.0;
        return Stack(
          fit: StackFit.expand,
          children: [
            SnapshotWidget(
              key: const ValueKey('history-snapshot'),
              controller: _snapshot,
              autoresize: true,
              mode: SnapshotMode.permissive,
              child: ImageFiltered(
                enabled: blur > 0,
                imageFilter: ui.ImageFilter.blur(
                  sigmaX: blur,
                  sigmaY: blur,
                  tileMode: TileMode.clamp,
                ),
                child: MaterialCapture(
                  active: open || MaterialCapture.of(context),
                  child: TickerMode(
                    enabled: !open,
                    child: ExcludeSemantics(
                      excluding: t > .4,
                      child: IgnorePointer(
                        ignoring: t > .1,
                        child: RepaintBoundary(
                          key: const ValueKey('history-body-paint'),
                          child: page,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
            // UIKit surfaces must stay in the same composition at both ends.
            // Only the conversation below them participates in snapshotting.
            if (IosSurface.available)
              TickerMode(
                enabled: !open,
                child: ExcludeSemantics(
                  excluding: t > .4,
                  child: IgnorePointer(
                    ignoring: t > .1,
                    child: Stack(fit: StackFit.expand, children: widget.chrome),
                  ),
                ),
              ),
            if (native)
              IosSurface(
                kind: SurfaceKind.history,
                dark: context.dark,
                strength: t,
                suspended: t == 0 || flat,
                underlay: !flat && t > 0
                    ? ClipRect(
                        child: BackdropFilter(
                          filter: ui.ImageFilter.blur(
                            sigmaX: 22 * t,
                            sigmaY: 22 * t,
                          ),
                          child: ColoredBox(
                            color: context.paper.withValues(alpha: .58 * t),
                          ),
                        ),
                      )
                    : const SizedBox.shrink(),
              ),
            if (flat) ColoredBox(color: context.paper),
            if (t > 0)
              IgnorePointer(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      colors: [
                        context.ink.withValues(
                          alpha: t * (context.dark ? .07 : .10),
                        ),
                        context.paper.withValues(alpha: t * .16),
                        context.cell.withValues(alpha: t * .28),
                      ],
                    ),
                  ),
                ),
              ),
          ],
        );
      },
    ),
  );
}
