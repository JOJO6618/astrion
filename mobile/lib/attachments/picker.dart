import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:cross_file/cross_file.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart' show Material, MaterialType;

import '../data/entities.dart';
import '../ui/style.dart';
import 'camera.dart';
import 'controls.dart';
import 'cover.dart';
import 'flight.dart';
import 'gallery.dart';
import 'media.dart';
import 'native_picker.dart';
import 'video_cover.dart';

/// [anchor] is the compose button in global logical pixels. [currentAnchor]
/// tracks its new position as the keyboard and bottom dock trade places.
Future<List<PickedFile>> pickAttachments(
  BuildContext context, {
  required Rect anchor,
  required int remaining,
  Rect? Function()? currentAnchor,
  ValueChanged<AttachmentFlight>? onFlight,
  NativeAttachmentPicker? nativePicker,
  AttachmentCover? cover,
  bool imagesOnly = false,
  bool mediaOnly = false,
  List<PickedFile> existing = const [],
  bool separateMedia = false,
  int perFileLimit = 16 * 1024 * 1024 - 4096,
  AttachmentSource source = const AttachmentSource(),
}) async {
  if (remaining <= 0) {
    hint(context, context.tr('已达到附件数量上限', 'Attachment limit reached'));
    return const [];
  }
  final policy = AttachmentPolicy(
    remaining: remaining,
    perFileLimit: perFileLimit,
    imagesOnly: imagesOnly,
    mediaOnly: mediaOnly,
    existing: List.unmodifiable(existing),
    separateMedia: separateMedia,
    source: source,
  );
  if (nativePicker != null) {
    return nativePicker.pick(
      context,
      policy: policy,
      anchor: anchor,
      currentAnchor: currentAnchor,
      onFlight: onFlight,
    );
  }
  final route = _PickerRoute(
    anchor,
    currentAnchor,
    View.of(context).viewInsets.bottom / View.of(context).devicePixelRatio,
    context.still,
    policy,
    onFlight,
    cover,
  );
  cover?.bind(route);
  try {
    return await Navigator.of(context, rootNavigator: true).push(route) ??
        const [];
  } finally {
    cover?.release(route);
  }
}

class _PickerRoute extends PopupRoute<List<PickedFile>> {
  _PickerRoute(
    this.anchor,
    this.currentAnchor,
    this.keyboard,
    this.still,
    this.policy,
    this.onFlight,
    this.cover,
  ) : super(requestFocus: false);

  final AttachmentCover? cover;

  final ValueChanged<AttachmentFlight>? onFlight;
  AttachmentFlight? _departing;

  void fly(AttachmentFlight flight) {
    _departing = flight;
    onFlight!(flight);
  }

  @override
  Simulation? createSimulation({required bool forward}) =>
      forward ? null : _departing?.transition();

  final Rect anchor;
  final Rect? Function()? currentAnchor;
  final double keyboard;
  final bool still;
  final AttachmentPolicy policy;

  @override
  Color? get barrierColor => null;
  @override
  bool get barrierDismissible => false;
  @override
  String? get barrierLabel => null;
  @override
  Duration get transitionDuration =>
      still ? Duration.zero : const Duration(milliseconds: 292);
  @override
  Duration get reverseTransitionDuration =>
      still ? Duration.zero : const Duration(milliseconds: 228);

  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) => _Picker(this, animation);
}

enum _Pane { camera, gallery }

enum _Choice { camera, photos, files }

// The three menu symbols share a 20 pt canvas and rounded 1.8 pt stroke.
// In particular, the album has an outline rather than a filled landscape.
class _ChoicePainter extends CustomPainter {
  const _ChoicePainter(this.choice, this.color);

  final _Choice choice;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final line = Paint()
      ..style = PaintingStyle.stroke
      ..color = color
      ..strokeWidth = 1.8
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    switch (choice) {
      case _Choice.camera:
        canvas.drawPath(
          Path()
            ..moveTo(1.6, 15.5)
            ..lineTo(1.6, 7.1)
            ..quadraticBezierTo(1.6, 4.8, 3.9, 4.8)
            ..lineTo(5, 4.8)
            ..cubicTo(6.5, 4.8, 6, 2.3, 8, 2.3)
            ..lineTo(12, 2.3)
            ..cubicTo(14, 2.3, 13.5, 4.8, 15, 4.8)
            ..lineTo(16.1, 4.8)
            ..quadraticBezierTo(18.4, 4.8, 18.4, 7.1)
            ..lineTo(18.4, 15.5)
            ..quadraticBezierTo(18.4, 17.7, 16.1, 17.7)
            ..lineTo(3.9, 17.7)
            ..quadraticBezierTo(1.6, 17.7, 1.6, 15.5)
            ..close(),
          line,
        );
        canvas.drawCircle(const Offset(10, 10.8), 3.35, line);
      case _Choice.photos:
        canvas.drawRRect(
          RRect.fromRectAndRadius(
            const Rect.fromLTRB(1.6, 2.5, 18.4, 17.5),
            const Radius.circular(2.8),
          ),
          line,
        );
        canvas.drawCircle(const Offset(13.1, 7.4), 2, line);
        canvas.drawPath(
          Path()
            ..moveTo(1.7, 13.3)
            ..lineTo(3.8, 11.4)
            ..quadraticBezierTo(6.2, 9.1, 8.6, 11.6)
            ..lineTo(14.8, 17.4),
          line,
        );
      case _Choice.files:
        canvas.drawPath(
          Path()
            ..moveTo(4.4, 7.1)
            ..lineTo(4.4, 13.3)
            ..arcToPoint(
              const Offset(15.6, 13.3),
              radius: const Radius.circular(5.6),
              clockwise: false,
            )
            ..lineTo(15.6, 4.9)
            ..arcToPoint(
              const Offset(8.1, 4.9),
              radius: const Radius.circular(3.75),
              clockwise: false,
            )
            ..lineTo(8.1, 13.2)
            ..arcToPoint(
              const Offset(11.9, 13.2),
              radius: const Radius.circular(1.9),
              clockwise: false,
            )
            ..lineTo(11.9, 7.1),
          line,
        );
    }
  }

  @override
  bool shouldRepaint(_ChoicePainter oldDelegate) =>
      choice != oldDelegate.choice || color != oldDelegate.color;
}

class _Picker extends StatefulWidget {
  const _Picker(this.route, this.opening);

  final _PickerRoute route;
  final Animation<double> opening;

  @override
  State<_Picker> createState() => _PickerState();
}

class _PickerState extends State<_Picker>
    with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  GalleryPreload? _preload;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _preload = GalleryPreload(context, policy);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) {
      _preload?.cancel();
      _preload = null;
    }
  }

  late final CurvedAnimation _opening = CurvedAnimation(
    parent: widget.opening,
    curve: const Cubic(.16, 1, .56, 1.062),
    reverseCurve: const Cubic(.61, 0, .727, .8),
  );
  late final AnimationController _expand = AnimationController(
    vsync: this,
    duration: widget.route.still
        ? Duration.zero
        : const Duration(milliseconds: 337),
    reverseDuration: widget.route.still
        ? Duration.zero
        : const Duration(milliseconds: 330),
  );

  AttachmentPolicy get policy => widget.route.policy;
  final _surface = GlobalKey();
  AttachmentFlight? _flight;
  _Pane? _pane;
  bool _loading = false;
  int _request = 0;
  bool _checkingCover = false;

  // The input can move and the welcome card can appear or disappear even
  // with a stationary tray. Observe existing frames without driving a ticker.
  void _watchCover(Duration _) {
    if (!mounted) return;
    final route = widget.route;
    if (!route.isCurrent ||
        _pane == null ||
        _flight != null ||
        _expand.status == AnimationStatus.reverse ||
        _expand.isDismissed) {
      _checkingCover = false;
      route.cover?.reveal(route);
      return;
    }
    final frame = bounds(_surface);
    // Late in expansion the pane is opaque and can already cover the whole
    // field. Use the same changing corner as the visible sheet.
    if (frame != null && _expand.value >= .98 && widget.opening.isCompleted) {
      route.cover?.update(
        route,
        RRect.fromRectAndRadius(frame, Radius.circular(41 - _expand.value)),
      );
    } else {
      route.cover?.reveal(route);
    }
    WidgetsBinding.instance.addPostFrameCallback(_watchCover);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _preload?.cancel();
    _request++;
    _opening.dispose();
    _expand.dispose();
    super.dispose();
  }

  void _open(_Pane pane) {
    if (!widget.route.isCurrent || _loading) return;
    if (pane == _Pane.camera) {
      final issue = policy.mediaIssue(images: 1, videos: 0);
      if (issue != null) {
        _explain(issue);
        return;
      }
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _pane = pane;
    });
    _expand.animateTo(1, curve: const Cubic(.283, .796, .297, .959));
    if (widget.route.cover != null && !_checkingCover) {
      _checkingCover = true;
      WidgetsBinding.instance.addPostFrameCallback(_watchCover);
    }
  }

  // An outside tap closes the whole tray to +. The chevron and system Back
  // instead step back through the menu and keep the route alive.
  void _dismiss([List<PickedFile>? result]) {
    if (!widget.route.isCurrent) return;
    widget.route.cover?.reveal(widget.route);
    _request++;
    if (_pane != null) {
      _expand.stop();
      _opening.reverseCurve = const Cubic(.586, .001, .791, 1.05);
    }
    setState(() {
      _loading = false;
    });
    Navigator.of(context).pop(result);
  }

  Future<void> _back() async {
    if (!widget.route.isCurrent || _expand.status == AnimationStatus.reverse) {
      return;
    }
    if (_pane == null) {
      _dismiss();
      return;
    }
    widget.route.cover?.reveal(widget.route);
    _request++;
    setState(() {
      _loading = false;
    });
    try {
      await _expand
          .animateBack(0, curve: const Cubic(.188, .01, .25, .995))
          .orCancel;
      if (mounted && _expand.isDismissed) {
        _preload?.cancel();
        _preload = GalleryPreload(context, policy);
        setState(() => _pane = null);
      }
    } on TickerCanceled {
      // The whole route may have closed during a camera or album transition.
    }
  }

  void _explain(Object error) {
    if (!mounted || !widget.route.isCurrent) return;
    hint(
      context,
      context.issue(error, policy),
      symbol: 'circle-alert',
      warning: true,
    );
  }

  Future<void> _import(
    Future<List<XFile>> Function() choose, {
    List<GlobalKey> sources = const [],
  }) async {
    if (_loading ||
        !widget.route.isCurrent ||
        _expand.status == AnimationStatus.reverse) {
      return;
    }
    final ticket = ++_request;
    bool current() => mounted && ticket == _request && widget.route.isCurrent;
    setState(() {
      _loading = true;
    });
    try {
      final selected = await choose();
      if (!current() || selected.isEmpty) return;
      final files = await policy.readSelection(selected, current);
      if (!current()) return;
      for (final (index, file) in files.indexed) {
        if (!file.video) continue;
        final source = index < sources.length
            ? sources[index].currentWidget
            : null;
        final image = source is Image ? source.image : null;
        final seconds = index < selected.length
            ? galleryDurations[selected[index]]
            : null;
        if (image is MemoryImage && seconds != null) {
          useGalleryCover(file.bytes, image.bytes, seconds);
        } else {
          localCover(file.bytes, file.name);
        }
      }
      final frame = bounds(_surface);
      final route = widget.route;
      if (!route.still &&
          route.onFlight != null &&
          frame != null &&
          sources.length == files.length &&
          files.indexed.any(
            (entry) =>
                entry.$2.image ||
                entry.$2.video && sources[entry.$1].currentWidget is Image,
          )) {
        final flight = AttachmentFlight(
          files: files,
          sources: sources,
          panel: frame,
          camera: _pane == _Pane.camera,
          coveredComposer: route.cover?.value == true,
          coveredTask: route.cover?.taskCovered.value == true,
          animation: widget.opening,
          finished: route.completed.then<void>((_) {}),
        );
        _flight = flight;
        route.fly(flight);
      }
      _dismiss(files);
    } catch (error) {
      if (current()) _explain(error);
    } finally {
      if (current()) setState(() => _loading = false);
    }
  }

  Widget _menu(BuildContext context) {
    Widget row(_Choice icon, String title, VoidCallback action) => Expanded(
      child: Tap(
        haptic: true,
        onTap: action,
        scale: .965,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 21.75),
          child: Row(
            children: [
              DecoratedBox(
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: context.wash,
                ),
                child: SizedBox.square(
                  dimension: 41,
                  child: Center(
                    child: CustomPaint(
                      key: ValueKey('attachment-${icon.name}'),
                      size: const Size.square(20),
                      painter: _ChoicePainter(icon, context.ink),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 15.1),
              Expanded(
                child: Transform.translate(
                  offset: const Offset(0, .35),
                  child: Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 17.4,
                      fontWeight: FontWeight.w500,
                      color: context.ink,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(top: 11.5, bottom: 10.5),
      child: Column(
        children: [
          row(
            _Choice.camera,
            context.tr('相机', 'Camera'),
            () => _open(_Pane.camera),
          ),
          row(
            _Choice.photos,
            context.tr('照片', 'Photos'),
            () => _open(_Pane.gallery),
          ),
          row(_Choice.files, context.tr('文件', 'Files'), () {
            _import(() => policy.source.documents(policy.remaining));
          }),
        ],
      ),
    );
  }

  // The two contents retain their final layout and scale inside the same clip.
  // This avoids re-wrapping labels and re-laying out the grid on every frame.
  Widget _layer(
    Widget child,
    Size size,
    double visible,
    double blur, {
    bool crop = false,
  }) {
    final amount = visible.clamp(0.0, 1.0);
    return IgnorePointer(
      ignoring: amount < .65 || _loading,
      child: Opacity(
        opacity: amount,
        child: ImageFiltered(
          enabled: amount > 0 && blur > .01 && !context.still,
          imageFilter: ui.ImageFilter.blur(sigmaX: blur, sigmaY: blur),
          child: FittedBox(
            fit: crop ? BoxFit.none : BoxFit.fill,
            alignment: crop ? Alignment.topLeft : Alignment.center,
            child: SizedBox.fromSize(size: size, child: child),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final screen = media.size;
    final safe = media.viewPadding;
    final keyboard = media.viewInsets.bottom;
    final fallback = widget.route.anchor.shift(
      Offset(0, widget.route.keyboard - keyboard),
    );
    final available = math.max(1.0, screen.width - safe.horizontal - 22);
    final width = math.min(available, 261.0);
    final height = math.min(212.0, screen.height - safe.vertical - 16);
    Rect menuAt(Rect anchor) {
      final left = anchor.left.clamp(
        safe.left + 10,
        math.max(safe.left + 10, screen.width - safe.right - width - 10),
      );
      final bottom = anchor.bottom.clamp(
        safe.top + height + 8,
        math.max(
          safe.top + height + 8,
          screen.height - math.max(keyboard, safe.bottom) - 6,
        ),
      );
      return Rect.fromLTWH(
        left.toDouble(),
        bottom.toDouble() - height,
        width,
        height,
      );
    }

    final panelHeight = math.min(
      screen.height - safe.top - 22,
      math.max(1.0, math.min(available, 520.0) - 2) * 4 / 3,
    );
    final panelWidth = math.min(
      available,
      math.max(310.0, panelHeight * .75 + 2),
    );
    final panel = Rect.fromLTWH(
      safe.left + 11 + (available - panelWidth) / 2,
      screen.height - panelHeight - 12,
      panelWidth,
      panelHeight,
    );
    final menuContent = _menu(context);
    final content = switch (_pane) {
      null => null,
      _Pane.camera => CameraPane(
        source: policy.source,
        loading: _loading,
        back: _back,
        attach: _import,
        error: _explain,
      ),
      _Pane.gallery => PhotoPane(
        policy: policy,
        preload: _preload,
        departing: _flight != null,
        loading: _loading,
        back: _back,
        attach: _import,
        error: _explain,
      ),
    };
    return PopScope<List<PickedFile>>(
      canPop: _pane == null,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) _back();
      },
      child: Material(
        type: MaterialType.transparency,
        child: Stack(
          fit: StackFit.expand,
          children: [
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: _dismiss,
              child: Semantics(label: context.tr('关闭', 'Close'), button: true),
            ),
            AnimatedBuilder(
              animation: Listenable.merge([_opening, _expand]),
              builder: (context, _) {
                final flying = _flight != null;
                // Fade every tile in place underneath the moving images.
                final fade = _flight?.galleryOpacity ?? 1.0;
                if (flying && (_pane == _Pane.camera || fade == 0)) {
                  return const SizedBox.shrink();
                }
                final open = flying ? 1.0 : _opening.value;
                final progress = _expand.value;
                final live = widget.route.currentAnchor?.call();
                final anchor = live != null && live.isFinite && !live.isEmpty
                    ? live
                    : fallback;
                final menu = menuAt(anchor);
                final retreat = _expand.status == AnimationStatus.reverse;
                final closing = _opening.status == AnimationStatus.reverse;
                final strength = (open * 5).clamp(0.0, 1.0) * fade;
                final target = Rect.lerp(menu, panel, progress)!;
                final frame = Rect.lerp(anchor, target, open)!;
                final corner = ui.lerpDouble(
                  anchor.height / 2,
                  41 - progress,
                  open,
                )!;
                return Positioned.fromRect(
                  rect: frame,
                  child: GestureDetector(
                    key: _surface,
                    behavior: HitTestBehavior.opaque,
                    // Fading an ancestor of BackdropFilter puts it in a
                    // separate layer, revealing sharp text behind the tray.
                    // Instead, fade the surface tint and the contents separately.
                    child: Glass(
                      key: const ValueKey('attachment-surface'),
                      radius: corner,
                      opacity: (context.dark ? .7 : .69) * strength,
                      shadow: strength > .35,
                      blur: progress == 1 && open >= .999 ? 0 : 6.5 * strength,
                      child: Stack(
                        fit: StackFit.expand,
                        children: [
                          if (content != null)
                            _layer(
                              content,
                              panel.size,
                              fade *
                                  open *
                                  (retreat
                                      ? (progress - .37) / .48
                                      : math.min(1.0, progress / .62)),
                              retreat
                                  ? (1 - progress) * 1.8
                                  : math.max(0, 8 - progress * 12),
                              // Keep thumbnail pitch fixed as the clip folds
                              // into +, without remounting the native pane.
                              crop:
                                  _pane == _Pane.gallery &&
                                  _expand.isCompleted &&
                                  closing,
                            ),
                          _layer(
                            menuContent,
                            menu.size,
                            open *
                                (retreat
                                    ? (1 - progress) * 1.3
                                    : 1 - progress / .62),
                            retreat
                                ? ((progress - .18) * 71).clamp(0, 9)
                                : closing
                                ? 0
                                : math.max(0, 1 - open) * 2.5,
                          ),
                          if (progress < 1)
                            IgnorePointer(
                              child: DecoratedBox(
                                decoration: BoxDecoration(
                                  borderRadius: BorderRadius.circular(corner),
                                  border: Border.all(
                                    color: CupertinoColors.white.withValues(
                                      alpha:
                                          (context.dark ? .12 : .65) *
                                          strength *
                                          (1 - progress),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          if (_loading && _pane == null)
                            TweenAnimationBuilder<double>(
                              tween: Tween(begin: 0, end: 1),
                              duration: context.motion(
                                const Duration(milliseconds: 260),
                              ),
                              curve: const Interval(.55, 1),
                              builder: (_, opacity, child) =>
                                  Opacity(opacity: opacity, child: child),
                              child: ColoredBox(
                                color: context.cell.withValues(alpha: .58),
                                child: Center(
                                  child: WaitPulse(color: context.ink),
                                ),
                              ),
                            ),
                        ],
                      ),
                    ),
                  ),
                );
              },
            ),
            if (_flight case final flight?) flight.build(context),
          ],
        ),
      ),
    );
  }
}
