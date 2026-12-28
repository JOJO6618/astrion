part of 'style.dart';

/// Keep Flutter's sheet, barrier, controller, gestures and dismissal. The
/// forward transition alone needs to account for expensive first layouts.
Future<T?> showPhoneSheet<T>({
  required BuildContext context,
  required WidgetBuilder builder,
  bool enableDrag = true,
  VoidCallback? onBarrierDismiss,
  TransitionBuilder? wrapSheet,
}) {
  final navigator = Navigator.of(context);
  final labels = MaterialLocalizations.of(context);
  return navigator.push<T>(
    _PhoneSheet<T>(
      capturedThemes: InheritedTheme.capture(
        from: context,
        to: navigator.context,
      ),
      barrierLabel: labels.scrimLabel,
      barrierOnTapHint: labels.scrimOnTapHint(labels.bottomSheetLabel),
      enableDrag: enableDrag,
      onBarrierDismiss: onBarrierDismiss,
      modalBarrierColor: Colors.black.withValues(
        alpha: context.dark ? .4 : .20,
      ),
      sheetAnimationStyle: context.still ? AnimationStyle.noAnimation : null,
      builder: (context) {
        final content = SafeArea(
          top: false,
          bottom: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(8, 0, 8, 8),
            child: RepaintBoundary(child: Builder(builder: builder)),
          ),
        );
        return wrapSheet?.call(context, content) ?? content;
      },
    ),
  );
}

class _PhoneSheet<T> extends ModalBottomSheetRoute<T> {
  _PhoneSheet({
    required super.capturedThemes,
    required super.barrierLabel,
    required super.barrierOnTapHint,
    required super.enableDrag,
    required this.onBarrierDismiss,
    required super.modalBarrierColor,
    required super.sheetAnimationStyle,
    required super.builder,
  }) : super(
         isScrollControlled: true,
         useSafeArea: true,
         backgroundColor: Colors.transparent,
       );

  // A sheet with its own navigator distinguishes touching outside (close
  // the sheet) from system back (go up one level). Keep Flutter's scrim.
  final VoidCallback? onBarrierDismiss;

  @override
  Widget buildModalBarrier() {
    final barrier = super.buildModalBarrier();
    if (onBarrierDismiss == null || barrier is! AnimatedModalBarrier) {
      return barrier;
    }
    return AnimatedModalBarrier(
      color: barrier.color,
      dismissible: barrier.dismissible,
      semanticsLabel: barrier.semanticsLabel,
      barrierSemanticsDismissible: barrier.barrierSemanticsDismissible,
      clipDetailsNotifier: barrier.clipDetailsNotifier,
      semanticsOnTapHint: barrier.semanticsOnTapHint,
      onDismiss: onBarrierDismiss,
    );
  }

  @override
  Simulation? createSimulation({required bool forward}) {
    if (!forward || transitionDuration == Duration.zero) {
      return super.createSimulation(forward: forward);
    }
    return _SheetEntrance(transitionDuration);
  }
}

/// Flutter samples this simulation at successive vsyncs. Don't spend the
/// first part of the visible motion laying out the route while it is offscreen.
class _SheetEntrance extends Simulation {
  _SheetEntrance(Duration duration)
    : seconds = duration.inMicroseconds / Duration.microsecondsPerSecond;

  final double seconds;
  double _last = 0;
  double _progress = 0;

  double _advance(double time) {
    final delta = time - _last;
    if (delta <= 0 || _progress >= 1) return _progress;
    // Finish on resume instead of replaying an old transition. Otherwise
    // keep the first step small and bound catch-up during keyboard dismissal.
    final limit = _last == 0 ? 1 / 60 : 1 / 45;
    _last = time;
    if (delta >= .5) return _progress = 1;
    return _progress = (_progress + delta.clamp(0.0, limit) / seconds).clamp(
      0.0,
      1.0,
    );
  }

  @override
  double x(double time) {
    final u = _advance(time);
    // ModalBottomSheetRoute applies Easing.legacyDecelerate (0,0,.2,1).
    // Feed it that Bezier's x(u) to get y(u) = 3u² - 2u³ on the screen.
    return u * u * (.6 + .4 * u);
  }

  @override
  double dx(double time) {
    final u = _advance(time);
    return u >= 1 ? 0 : 1.2 * u * (1 + u) / seconds;
  }

  @override
  bool isDone(double time) => _advance(time) >= 1;
}

class PhoneSheetSurface extends StatelessWidget {
  const PhoneSheetSurface({super.key, required this.child});
  final Widget child;
  static const radius = 44.0;

  @override
  Widget build(BuildContext context) => Material(
    color: context.cell,
    borderRadius: BorderRadius.circular(radius),
    clipBehavior: Clip.antiAlias,
    child: child,
  );
}

class SheetCloseButton extends StatelessWidget {
  const SheetCloseButton({super.key, this.onClose});
  final VoidCallback? onClose;
  static const diameter = 44.0;
  static const inset = PhoneSheetSurface.radius - diameter / 2;

  @override
  Widget build(BuildContext context) => Tap(
    label: context.tr('关闭', 'Close'),
    size: diameter,
    onTap: onClose ?? () => Navigator.pop(context),
    child: DecoratedBox(
      decoration: BoxDecoration(
        color: context.dark ? context.paper : Colors.white,
        shape: BoxShape.circle,
        boxShadow: [
          BoxShadow(
            color: Colors.black.withValues(alpha: .09),
            offset: const Offset(0, 5),
            blurRadius: 19,
          ),
        ],
      ),
      child: const WebIcon(CupertinoIcons.xmark, size: 21),
    ),
  );
}

class SheetHandle extends StatelessWidget {
  const SheetHandle({super.key});

  @override
  Widget build(BuildContext context) => Center(
    child: Container(
      width: 35,
      height: 5,
      decoration: BoxDecoration(
        color: context.ink.withValues(alpha: .23),
        borderRadius: BorderRadius.circular(4),
      ),
    ),
  );
}

class PhoneSheetHeader extends StatelessWidget {
  const PhoneSheetHeader(this.title, {super.key})
    : controls = null,
      drag = null;
  const PhoneSheetHeader.controls({
    super.key,
    required this.controls,
    required this.drag,
  }) : title = '';
  final String title;
  final Widget? controls;
  final Widget? drag;
  static const height = 78.0;
  static const _edge = SheetCloseButton.inset;
  static const _size = SheetCloseButton.diameter;

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.cell,
    child: SizedBox(
      height: height,
      child: Stack(
        fit: StackFit.expand,
        alignment: Alignment.center,
        children: [
          Positioned(
            top: 0,
            left: 0,
            right: 0,
            height: _edge,
            child: drag ?? const SheetHandle(),
          ),
          Positioned(
            top: _edge,
            height: _size,
            left: controls == null ? _edge + _size : _edge,
            right: _edge + _size,
            child:
                controls ??
                Center(
                  child: Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 16,
                      fontWeight: FontWeight.w600,
                      color: context.ink,
                    ),
                  ),
                ),
          ),
          const Positioned(right: _edge, top: _edge, child: SheetCloseButton()),
        ],
      ),
    ),
  );
}

/// Scrollable sheets share the source list's snap points. The supplied
/// controller belongs to the sheet and must drive exactly one scroll view.
class PhoneSheetList extends StatelessWidget {
  const PhoneSheetList({super.key, required this.builder});
  final ScrollableWidgetBuilder builder;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, space) {
      // A phone in landscape must still fit its title, bottom inset and a
      // tappable row at the lowest point of a drag, including during exit.
      final reserved =
          PhoneSheetHeader.height +
          12 +
          44 +
          MediaQuery.paddingOf(context).bottom;
      final minimum = (reserved / space.maxHeight).clamp(.28, .80);
      final initial = .455.clamp(minimum + .10, .93);
      return DraggableScrollableSheet(
        expand: false,
        initialChildSize: initial,
        minChildSize: minimum,
        maxChildSize: .93,
        snap: true,
        snapSizes: [initial],
        builder: (context, controller) =>
            PhoneSheetSurface(child: builder(context, controller)),
      );
    },
  );
}
