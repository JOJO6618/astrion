import 'dart:async';
import 'dart:ui' as ui;
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'ios_surface.dart';
import 'web_icon.dart';
export 'web_icon.dart';

part 'notice.dart';
part 'progress.dart';
part 'sheet_route.dart';

const settle = Cubic(.19, 1, .26, 1);
const drift = Cubic(.22, .72, .09, 1);
const vanish = Cubic(.4, 0, .62, 1);
const quick = Duration(milliseconds: 195);
const glide = Duration(milliseconds: 370);

class MediaPaging extends InheritedWidget {
  const MediaPaging({super.key, required this.enabled, required super.child});
  final bool enabled;
  @override
  bool updateShouldNotify(MediaPaging oldWidget) => oldWidget.enabled != enabled;
}

class Haptics extends InheritedWidget {
  const Haptics({super.key, required this.enabled, required super.child});
  final bool enabled;
  @override
  bool updateShouldNotify(Haptics oldWidget) => oldWidget.enabled != enabled;
}

extension PhoneStyle on BuildContext {
  bool get dark => Theme.of(this).brightness == Brightness.dark;
  bool get zh => Localizations.localeOf(this).languageCode == 'zh';
  String tr(String chinese, String english) => zh ? chinese : english;
  bool get still =>
      MediaQuery.disableAnimationsOf(this) ||
      MediaQuery.accessibleNavigationOf(this);
  bool get vibrates =>
      !still &&
      (dependOnInheritedWidgetOfExactType<Haptics>()?.enabled ?? true);
  Duration motion(Duration time) => still ? Duration.zero : time;
  Color get paper => Theme.of(this).scaffoldBackgroundColor;
  Color get ink => Theme.of(this).colorScheme.onSurface;
  Color get secondary =>
      dark ? const Color(0xffa6a6ac) : const Color(0xff808084);
  Color get quiet => ink.withValues(alpha: .52);
  Color get tint => dark ? const Color(0xff2db4ff) : const Color(0xff00a5f6);
  Color get cell => dark ? const Color(0xff2c2c30) : Colors.white;
  Color get wash => ink.withValues(alpha: dark ? .115 : .065);
  Color get sheetControl => dark ? Color.alphaBlend(wash, cell) : cell;
  Color get providerHeading => dark ? Color.lerp(cell, ink, .045)! : paper;
  Color? get topTint => dark ? paper.withValues(alpha: .94) : null;
  List<Color> historyVeil(double t) => dark
      ? [
          const Color(0xff161618).withValues(alpha: .75 * t),
          const Color(0xff171719).withValues(alpha: .62 * t),
          const Color(0xff171719).withValues(alpha: .50 * t),
        ]
      : [
          ink.withValues(alpha: .10 * t),
          paper.withValues(alpha: .16 * t),
          cell.withValues(alpha: .28 * t),
        ];
  Color get bubble => dark ? const Color(0xff053d56) : const Color(0xffe2f6ff);
  Color get bubbleInk =>
      dark ? const Color(0xffa6ddff) : const Color(0xff006798);
  Color get danger => dark ? const Color(0xffff7067) : const Color(0xffd8322d);

  ({Color foreground, Color background}) diffColors({required bool added}) {
    if (dark) {
      final color = added ? const Color(0xff81d7a1) : danger;
      return (foreground: color, background: color.withValues(alpha: .09));
    }
    final fill = added ? const Color(0xff16a34a) : const Color(0xffdc2626);
    return (
      foreground: added ? const Color(0xff10b981) : const Color(0xffdc2626),
      background: fill.withValues(alpha: .12),
    );
  }
}

ThemeData phoneTheme(Brightness brightness) {
  final night = brightness == Brightness.dark;
  final paper = night ? const Color(0xff18181a) : const Color(0xfffafafa);
  final ink = night ? const Color(0xfff5f5f6) : const Color(0xff101012);
  final accent = night ? const Color(0xff2db4ff) : const Color(0xff00a5f6);
  final palette =
      ColorScheme.fromSeed(seedColor: accent, brightness: brightness).copyWith(
        surface: paper,
        onSurface: ink,
        primary: accent,
        onPrimary: Colors.white,
        error: ink,
        onError: paper,
        errorContainer: ink.withValues(alpha: .08),
        onErrorContainer: ink,
      );
  final base = ThemeData(
    brightness: brightness,
    colorScheme: palette,
    useMaterial3: true,
  );
  return base.copyWith(
    scaffoldBackgroundColor: paper,
    textTheme: base.textTheme
        .apply(bodyColor: ink, displayColor: ink)
        .copyWith(
          bodyMedium: TextStyle(
            fontSize: 16,
            height: 1.42,
            letterSpacing: -.18,
            color: ink,
          ),
        ),
    textSelectionTheme: TextSelectionThemeData(
      cursorColor: accent,
      selectionHandleColor: accent,
      selectionColor: accent.withValues(alpha: .22),
    ),
    cupertinoOverrideTheme: CupertinoThemeData(
      brightness: brightness,
      primaryColor: accent,
    ),
    iconTheme: IconThemeData(color: ink, size: 21),
    splashFactory: NoSplash.splashFactory,
    dividerColor: ink.withValues(alpha: .09),
    bottomSheetTheme: BottomSheetThemeData(
      backgroundColor: paper,
      surfaceTintColor: Colors.transparent,
    ),
  );
}

class Tap extends StatefulWidget {
  const Tap({
    super.key,
    required this.onTap,
    required this.child,
    this.label,
    this.onHold,
    this.size,
    this.scale = .91,
    this.haptic = false,
    this.selected = false,
    this.busy = false,
  });
  final VoidCallback? onTap, onHold;
  final String? label;
  final Widget child;
  final double? size;
  final double scale;
  final bool haptic, selected, busy;
  @override
  State<Tap> createState() => _TapState();
}

class _TapState extends State<Tap> {
  bool down = false;
  void press(bool value) {
    if (mounted && value != down) setState(() => down = value);
  }

  @override
  Widget build(BuildContext context) {
    final active = widget.onTap != null || widget.onHold != null;
    return Semantics(
      button: true,
      label: widget.label,
      enabled: active,
      selected: widget.selected,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTapDown: active ? (_) => press(true) : null,
        onTapUp: active ? (_) => press(false) : null,
        onTapCancel: () => press(false),
        onTap: widget.onTap == null
            ? null
            : () {
                if (widget.haptic && context.vibrates) {
                  HapticFeedback.selectionClick();
                }
                widget.onTap!();
              },
        onLongPress: widget.onHold == null
            ? null
            : () {
                press(false);
                if (context.vibrates) HapticFeedback.mediumImpact();
                widget.onHold!();
              },
        child: SizedBox(
          width: widget.size,
          height: widget.size,
          child: AnimatedScale(
            scale: down ? widget.scale : 1,
            duration: context.motion(Duration(milliseconds: down ? 86 : 280)),
            curve: down ? Curves.easeOut : Curves.easeOutBack,
            child: AnimatedOpacity(
              duration: context.motion(const Duration(milliseconds: 120)),
              opacity: !active && !widget.busy
                  ? .36
                  : down
                  ? .58
                  : 1,
              child: widget.child,
            ),
          ),
        ),
      ),
    );
  }
}

class Glass extends StatelessWidget {
  const Glass({
    super.key,
    required this.child,
    this.radius = 32,
    this.opacity,
    this.blur = 19,
    this.shadow = true,
    this.color,
    this.keepGlassWhenStill = false,
    this.suspendNative = false,
  });
  final bool suspendNative;
  final Widget child;
  final double radius, blur;
  final double? opacity;
  final Color? color;
  final bool shadow, keepGlassWhenStill;
  @override
  Widget build(BuildContext context) {
    final shape = BorderRadius.circular(radius);
    // The composer can retain static glass with reduced motion. UIKit handles
    // Reduce Transparency independently, including changes while visible.
    final reduce =
        MediaQuery.highContrastOf(context) ||
        (context.still && !(keepGlassWhenStill && IosSurface.available));
    final fill = (color ?? context.cell).withValues(
      alpha: reduce ? 1 : opacity ?? (context.dark ? .78 : .82),
    );
    if (IosSurface.available) {
      final fallback = DecoratedBox(
        decoration: BoxDecoration(color: fill, borderRadius: shape),
      );
      return Stack(
        fit: StackFit.passthrough,
        clipBehavior: Clip.none,
        children: [
          Positioned.fill(
            child: reduce || blur <= 0
                ? fallback
                : IosSurface(
                    kind: SurfaceKind.glass,
                    suspended: suspendNative,
                    dark: context.dark,
                    radius: radius,
                    tint: color == null ? null : fill,
                    fallback: fallback,
                  ),
          ),
          ClipRRect(borderRadius: shape, child: child),
        ],
      );
    }
    final body = DecoratedBox(
      decoration: BoxDecoration(
        color: fill,
        borderRadius: shape,
        border: Border.all(
          width: .5,
          color: Colors.white.withValues(alpha: context.dark ? .12 : .64),
        ),
      ),
      child: child,
    );
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: shape,
        boxShadow: !shadow
            ? null
            : [
                BoxShadow(
                  blurRadius: 28,
                  spreadRadius: -3,
                  offset: const Offset(0, 6),
                  color: Colors.black.withValues(
                    alpha: context.dark ? .25 : .095,
                  ),
                ),
                BoxShadow(
                  blurRadius: 5,
                  offset: const Offset(0, 1),
                  color: Colors.black.withValues(alpha: .025),
                ),
              ],
      ),
      child: ClipRRect(
        borderRadius: shape,
        child: BackdropFilter(
          enabled: !reduce && blur > 0,
          filter: ui.ImageFilter.blur(sigmaX: blur, sigmaY: blur),
          child: body,
        ),
      ),
    );
  }
}

class Mist extends StatelessWidget {
  const Mist({
    super.key,
    this.top = true,
    this.transition = false,
    this.strength = 1,
  });
  final bool top, transition;
  final double strength;
  @override
  Widget build(BuildContext context) {
    final paper = context.paper;
    final native = IosSurface.available;
    final reduced = context.still || MediaQuery.highContrastOf(context);
    final edge = top ? Alignment.topCenter : Alignment.bottomCenter;
    if (native && !transition && !reduced && !MaterialCapture.of(context)) {
      return IosSurface(
        kind: top ? SurfaceKind.top : SurfaceKind.bottom,
        dark: context.dark,
        tint: top ? context.topTint : null,
        underlay: Mist(top: top, transition: true),
      );
    }
    final frost = !reduced && (transition || native);
    final blend = top && context.dark;
    final base = blend && frost ? context.topTint!.a : 1.0;
    final alphas = blend
        ? const [1.0, 1.0, .86, .35, 0.0, 0.0]
        : frost
        ? const [.76, .74, .67, .51, .26, .06, 0.0]
        : const [1.0, .97, .88, .69, .33, .085, 0.0];
    return IgnorePointer(
      child: Stack(
        fit: StackFit.expand,
        children: [
          if (frost)
            for (final (fraction, sigma) in const [
              (.95, 2.0),
              (.84, 5.0),
              (.71, 9.0),
            ])
              Align(
                alignment: edge,
                child: FractionallySizedBox(
                  widthFactor: 1,
                  heightFactor: fraction,
                  child: ClipRect(
                    child: BackdropFilter(
                      filter: ui.ImageFilter.blur(
                        sigmaX: sigma * strength,
                        sigmaY: sigma * strength,
                      ),
                      child: const SizedBox.expand(),
                    ),
                  ),
                ),
              ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: edge,
                end: -edge,
                colors: [
                  for (final alpha in alphas)
                    paper.withValues(alpha: alpha * base * strength),
                ],
                stops: blend
                    ? const [0, .35, .52, .74, .97, 1]
                    : const [0, .4, .63, .75, .86, .94, 1],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

Widget softSwap(Widget child, {Duration time = quick}) => AnimatedSwitcher(
  duration: time,
  reverseDuration: Duration(milliseconds: time.inMilliseconds ~/ 2),
  transitionBuilder: (child, animation) => FadeTransition(
    opacity: animation,
    child: ScaleTransition(
      scale: Tween(begin: .86, end: 1.0).animate(animation),
      child: child,
    ),
  ),
  child: child,
);

Rect? bounds(GlobalKey key) {
  final box = key.currentContext?.findRenderObject();
  if (box is! RenderBox || !box.attached || !box.hasSize) return null;
  return box.localToGlobal(Offset.zero) & box.size;
}

class MenuRow extends StatelessWidget {
  const MenuRow(
    this.icon,
    this.label,
    this.action, {
    super.key,
    this.danger = false,
    this.value,
    this.selected = false,
    this.arrow = false,
  });
  final IconData icon;
  final String label;
  final VoidCallback action;
  final bool danger, selected, arrow;
  final String? value;
  @override
  Widget build(BuildContext context) {
    final ink = danger ? context.danger : context.ink;
    return Tap(
      onTap: action,
      scale: .98,
      selected: selected,
      child: Container(
        constraints: const BoxConstraints(minHeight: 45),
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
        child: Row(
          children: [
            WebIcon(icon, size: 20, color: ink),
            const SizedBox(width: 13),
            Expanded(
              child: Text(
                label,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 16, color: ink, height: 1.24),
              ),
            ),
            if (value != null)
              Expanded(
                child: Text(
                  value!,
                  textAlign: TextAlign.end,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 14, color: context.secondary),
                ),
              ),
            if (value != null) const SizedBox(width: 6),
            if (selected)
              WebIcon(CupertinoIcons.checkmark, size: 19, color: context.tint)
            else if (arrow)
              WebIcon(
                CupertinoIcons.chevron_right,
                size: 15,
                color: context.quiet,
              ),
          ],
        ),
      ),
    );
  }
}

Future<T?> panel<T>(
  BuildContext context,
  String title,
  WidgetBuilder builder, {
  double maxHeight = .84,
  bool expandable = false,
}) {
  Widget content() => SafeArea(
    top: false,
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        PhoneSheetHeader(title),
        Flexible(child: Builder(builder: builder)),
        const SizedBox(height: 12),
      ],
    ),
  );

  return showPhoneSheet<T>(
    context: context,
    builder: (context) => Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      // Keep short menus and keyboard forms fitted to their contents.
      child: expandable
          ? PhoneSheetList(
              builder: (context, controller) => PrimaryScrollController(
                controller: controller,
                child: content(),
              ),
            )
          : PhoneSheetSurface(
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: MediaQuery.sizeOf(context).height * maxHeight,
                ),
                child: content(),
              ),
            ),
    ),
  );
}

Future<bool> confirm(
  BuildContext context,
  String title,
  String message,
  String action, {
  bool danger = false,
}) async {
  return await showCupertinoDialog<bool>(
        context: context,
        builder: (ctx) => CupertinoAlertDialog(
          title: Text(title),
          content: Text(message),
          actions: [
            CupertinoDialogAction(
              onPressed: () => Navigator.pop(ctx, false),
              child: Text(context.tr('取消', 'Cancel')),
            ),
            CupertinoDialogAction(
              isDestructiveAction: danger,
              onPressed: () => Navigator.pop(ctx, true),
              child: Text(action),
            ),
          ],
        ),
      ) ??
      false;
}
