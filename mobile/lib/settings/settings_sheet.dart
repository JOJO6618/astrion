part of '../ui/library.dart';

/// Only the outermost entry opens a sheet. Editors and Host pages return
/// their typed results to the caller on the panel's own navigation stack.
Future<T?> _openSettings<T>(BuildContext context, WidgetBuilder builder) {
  final panel = context.findAncestorStateOfType<_SettingsPanelState>();
  if (panel != null) {
    FocusScope.of(context).unfocus();
    return Navigator.of(context).push<T>(
      context.still
          ? PageRouteBuilder<T>(
              transitionDuration: Duration.zero,
              reverseTransitionDuration: Duration.zero,
              pageBuilder: (context, _, _) => builder(context),
            )
          : _SettingsRoute<T>(builder: builder),
    );
  }
  final key = GlobalKey<_SettingsPanelState>();
  return showPhoneSheet<T>(
    context: context,
    onBarrierDismiss: () => key.currentState?.close(),
    wrapSheet: (_, child) => _SettingsPanel(key: key, child: child!),
    builder: (context) => _SettingsPanel.of(context).pages(context, builder),
  );
}

class _SettingsRoute<T> extends CupertinoPageRoute<T> {
  _SettingsRoute({required super.builder}) : super(allowSnapshotting: false);

  @override
  Duration get transitionDuration => const Duration(milliseconds: 280);

  @override
  Color? get barrierColor => null;

  @override
  DelegatedTransitionBuilder? get delegatedTransition => null;

  double get shift {
    final curve = popGestureInProgress ? Curves.linear : Curves.easeInOutCubic;
    return 1 -
        curve.transform(animation!.value) -
        curve.transform(secondaryAnimation!.value);
  }

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) {
    // Keep Cupertino's interactive back gesture, with its parallax at rest.
    // Both sides of the boundary travel a whole page on the same curve.
    final page = super.buildTransitions(
      context,
      kAlwaysCompleteAnimation,
      kAlwaysDismissedAnimation,
      child,
    );
    return AnimatedBuilder(
      animation: Listenable.merge([animation, secondaryAnimation]),
      child: ClipRect(child: page),
      builder: (context, page) =>
          FractionalTranslation(translation: Offset(shift, 0), child: page),
    );
  }
}

// The fixed close control paints first for UIKit composition. Clip the moving
// header to its left so neither a title nor a back button crosses the control.
class _HeadingClip extends CustomClipper<Rect> {
  _HeadingClip(this.route)
    : super(
        reclip: Listenable.merge([route.animation, route.secondaryAnimation]),
      );
  final _SettingsRoute<dynamic> route;

  @override
  Rect getClip(Size size) {
    const right = SheetCloseButton.inset + SheetCloseButton.diameter;
    final width = (size.width * (1 - route.shift) - right).clamp(
      0.0,
      size.width,
    );
    return Rect.fromLTWH(0, 0, width, size.height);
  }

  @override
  bool shouldReclip(_HeadingClip oldClipper) => oldClipper.route != route;
}

class _SettingsPanel extends StatefulWidget {
  const _SettingsPanel({super.key, required this.child});
  final Widget child;

  static _SettingsPanelState of(BuildContext context) =>
      context.findAncestorStateOfType<_SettingsPanelState>()!;

  @override
  State<_SettingsPanel> createState() => _SettingsPanelState();
}

class _SettingsPanelState extends State<_SettingsPanel> {
  final _pages = GlobalKey<NavigatorState>();
  _EditorState? editor;
  double _pull = 0;

  // Flutter's sheet drag calls pop directly, bypassing PopScope. Protect
  // the entire sheet, including the insets, but let lists win scroll gestures.
  @override
  Widget build(BuildContext context) {
    final guard = editor != null;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onVerticalDragStart: guard ? (_) => _pull = 0 : null,
      onVerticalDragUpdate: guard ? (d) => _pull += d.delta.dy : null,
      onVerticalDragEnd: guard
          ? (d) {
              if (_pull > 70 || d.velocity.pixelsPerSecond.dy > 700) close();
            }
          : null,
      child: widget.child,
    );
  }

  void guardDraft(_EditorState owner, bool dirty) {
    if (!mounted || (!dirty && editor != owner)) return;
    setState(() => editor = dirty ? owner : null);
  }

  Future<void> close() async {
    final sheet = ModalRoute.of(context)!;
    if (!sheet.isCurrent) return;
    final active = editor;
    if (active != null && active.dirty && !await active.allowDiscard()) return;
    if (!mounted || !sheet.isCurrent || editor != active) return;
    Navigator.of(context).pop();
  }

  Widget pages(BuildContext context, WidgetBuilder first) {
    const inset = SheetCloseButton.inset;
    final height = MediaQuery.sizeOf(context).height;
    final ime = MediaQuery.viewInsetsOf(context).bottom;
    // In landscape a keyboard can leave less than a toolbar's height.
    final extent = (height * .89).clamp((ime + 150).clamp(0.0, height), height);
    return SizedBox(
      height: extent,
      child: PhoneSheetSurface(
        child: ColoredBox(
          color: context.paper,
          child: _SettingsStack(
            children: [
              NavigatorPopHandler<Object?>(
                onPopWithResult: (_) => _pages.currentState?.maybePop(),
                child: PanelSwitchLayer(
                  child: Navigator(
                    key: _pages,
                    onGenerateRoute: (_) =>
                        _SettingsRoute<void>(builder: first),
                  ),
                ),
              ),
              const Positioned(
                left: 0,
                right: 0,
                top: 0,
                height: inset,
                child: SheetHandle(),
              ),
              Positioned(
                top: inset,
                right: inset,
                child: SheetCloseButton(onClose: close),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Paint the fixed controls before the Navigator's platform views, but keep
/// normal Stack hit testing so the close button wins over the route barrier.
class _SettingsStack extends Stack {
  const _SettingsStack({required super.children}) : super(fit: StackFit.expand);

  @override
  RenderStack createRenderObject(BuildContext context) =>
      _SettingsRenderStack(textDirection: Directionality.of(context));
}

class _SettingsRenderStack extends RenderStack {
  _SettingsRenderStack({required super.textDirection})
    : super(fit: StackFit.expand);

  @override
  void paintStack(PaintingContext context, Offset offset) {
    for (var child = lastChild; child != null; child = childBefore(child)) {
      final data = child.parentData! as StackParentData;
      context.paintChild(child, offset + data.offset);
    }
  }
}

/// The sheet's handle and close button stay fixed while its pages move.
class _SettingsFrame extends StatelessWidget {
  const _SettingsFrame({
    required this.title,
    required this.body,
    this.trailing,
    this.busy = false,
  });
  final String title;
  final Widget body;
  final Widget? trailing;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    const edge = SheetCloseButton.inset;
    const size = SheetCloseButton.diameter;
    final route = ModalRoute.of(context)!;
    final first = route.isFirst;
    final action = busy ? const WaitPulse() : trailing;
    return Scaffold(
      backgroundColor: Colors.transparent,
      // Scroll through the bottom inset. Only the final content needs space
      // above the home indicator. Scaffold still handles the keyboard.
      body: SafeArea(
        top: false,
        bottom: false,
        child: LayoutBuilder(
          builder: (context, bounds) {
            final compact = bounds.maxHeight < PhoneSheetHeader.height + 64;
            final end = edge + size + (action == null ? 0 : size);
            return Stack(
              fit: StackFit.expand,
              children: [
                ClipRect(
                  clipper: route is _SettingsRoute ? _HeadingClip(route) : null,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      if (!first)
                        Positioned(
                          top: edge,
                          left: edge,
                          child: Tap(
                            size: size,
                            label: context.tr('返回', 'Back'),
                            onTap: () => Navigator.maybePop(context),
                            child: WebIcon(
                              CupertinoIcons.chevron_back,
                              size: 21,
                              color: context.ink,
                            ),
                          ),
                        ),
                      if (!compact)
                        Positioned(
                          top: edge,
                          left: end,
                          right: end,
                          height: size,
                          child: Center(
                            child: Text(
                              title,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(
                                fontSize: 16,
                                fontWeight: FontWeight.w600,
                              ),
                            ),
                          ),
                        ),
                      if (action != null)
                        Positioned(
                          top: edge,
                          right: edge + size,
                          width: size,
                          height: size,
                          child: Center(child: action),
                        ),
                    ],
                  ),
                ),
                // Flutter labels and the heading must precede all UIKit views.
                Positioned(
                  key: const ValueKey('settings-body'),
                  top: compact ? edge : PhoneSheetHeader.height,
                  bottom: 0,
                  left: compact ? edge + size : 0,
                  right: compact ? end : 0,
                  // Header and list share the stationary panel background.
                  child: SwitchLayer(child: body),
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}
