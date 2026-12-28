import 'dart:async';
import 'dart:math' as math;
import 'package:flutter/gestures.dart' show PointerDeviceKind, kTouchSlop;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'ios_surface.dart';
import 'style.dart';

class MenuChoice {
  const MenuChoice(
    this.id,
    this.icon,
    this.title, {
    this.selected = false,
    this.danger = false,
    this.divider = false,
    this.systemIcon,
  });

  final String id, title;
  final IconData icon;
  final String? systemIcon;
  final bool selected, danger, divider;

  Map<String, Object> get native => {
    'id': id,
    'title': title,
    'icon': WebIcon(icon).assetName ?? systemIcon ?? '',
    'checked': selected,
    'danger': danger,
    'divider': divider,
  };
}

Widget menuChoices(BuildContext ctx, List<MenuChoice> items) => Column(
  mainAxisSize: MainAxisSize.min,
  children: [
    for (final item in items) ...[
      if (item.divider) const Divider(height: 12, indent: 12, endIndent: 12),
      MenuRow(
        item.icon,
        item.title,
        () => Navigator.pop(ctx, item.id),
        selected: item.selected,
        danger: item.danger,
      ),
    ],
  ],
);

/// UIKit expects window coordinates in logical points. Intersect clipped
/// message rows with the viewport before handing the anchor to the system.
Rect? menuBounds(BuildContext context) {
  final box = context.findRenderObject();
  if (box is! RenderBox || !box.hasSize || !box.attached) return null;
  final rect = (box.localToGlobal(Offset.zero) & box.size).intersect(
    Offset.zero & MediaQuery.sizeOf(context),
  );
  return rect.isEmpty || !rect.isFinite ? null : rect;
}

const _nativeMenus = MethodChannel('com.cyjai.astrion.mobile/menus');
int _nextMenu = 0;
int? _activeMenu;

/// UIKit can consume the end of an outside tap when closing a menu. Only
/// retire unfinished taps from that presentation, never a later page gesture.
class MenuTouchGuard {
  static MenuTouchGuard? _owner;
  int? _view;
  String? _menu;
  bool _closing = false;
  final _pending = <int, Offset>{};

  void attach(int view) {
    if (_owner == this && _view == view) return;
    _owner?.dispose();
    _owner = this;
    _view = view;
    _nativeMenus.setMethodCallHandler(_handle);
  }

  Future<void> _handle(MethodCall call) async {
    final token = call.arguments;
    if (token is! String) return;
    if (call.method == 'opened') {
      if (token == _menu) return;
      _finish();
      _menu = token;
      _closing = false;
      WidgetsBinding.instance.pointerRouter.addGlobalRoute(_track);
    } else if (token == _menu) {
      if (call.method == 'closing') _closing = true;
      if (call.method == 'closed') _finish();
    }
  }

  void _track(PointerEvent event) {
    if (event.viewId != _view || event.kind != PointerDeviceKind.touch) return;
    if (event is PointerDownEvent && !_closing) {
      _pending[event.pointer] = event.position;
      // UIKit handles menu items itself. A down that reaches the Flutter page
      // may never get an up over the native material around the composer.
      if (_activeMenu == null && _menu != null) {
        unawaited(
          _nativeMenus.invokeMethod<void>('dismissOutside', {
            'presentation': _menu,
          }),
        );
      }
    } else if (event is PointerUpEvent || event is PointerCancelEvent) {
      _pending.remove(event.pointer);
    } else if (event is PointerMoveEvent) {
      final down = _pending[event.pointer];
      if (down != null && (event.position - down).distance > kTouchSlop) {
        _pending.remove(event.pointer);
      }
    }
  }

  void _finish() {
    if (_menu == null) return;
    _menu = null;
    final binding = WidgetsBinding.instance;
    binding.pointerRouter.removeGlobalRoute(_track);
    for (final pointer in _pending.keys) {
      binding.cancelPointer(pointer);
    }
    _pending.clear();
  }

  void dispose() {
    if (_owner != this) return;
    _finish();
    _owner = null;
    _nativeMenus.setMethodCallHandler(null);
  }
}

/// UIKit menus outlive their Flutter anchors. Invalidate the result before
/// asking UIKit to dismiss so an action cannot reach a different page.
void dismissNativeMenus({int? request}) {
  if (!IosSurface.available || (request != null && _activeMenu != request)) {
    return;
  }
  _activeMenu = null;
  unawaited(
    _nativeMenus.invokeMethod<void>('dismiss', {
      if (request != null) 'request': request,
    }),
  );
}

Future<String?> nativeMenu(
  BuildContext context,
  Rect? source,
  List<MenuChoice> items, {
  String title = '',
}) async {
  if (!IosSurface.available ||
      source == null ||
      source.isEmpty ||
      !source.isFinite) {
    return null;
  }
  if (_activeMenu != null) return null;
  final route = ModalRoute.of(context);
  final viewId = View.of(context).viewId;
  final request = ++_nextMenu;
  _activeMenu = request;
  bool owns() =>
      _activeMenu == request && context.mounted && (route?.isCurrent ?? true);
  // Inspect only frames already scheduled by Flutter. A removed list item,
  // closed sheet or popped settings page cannot leave a system menu behind.
  void checkOwner(Duration _) {
    if (_activeMenu != request) return;
    if (!owns()) {
      dismissNativeMenus(request: request);
    } else {
      WidgetsBinding.instance.addPostFrameCallback(checkOwner);
    }
  }

  // Native menu actions stay inside UIKit. A new touch delivered to Flutter
  // belongs to the page beneath it, even if a scrollable wins the gesture.
  void outside(PointerEvent event) {
    if (event is PointerDownEvent && event.viewId == viewId) {
      dismissNativeMenus(request: request);
    }
  }

  WidgetsBinding.instance.addPostFrameCallback(checkOwner);
  final router = WidgetsBinding.instance.pointerRouter;
  router.addGlobalRoute(outside);
  try {
    final choice = await _nativeMenus.invokeMethod<String>('present', {
      'request': request,
      'source': [source.left, source.top, source.width, source.height],
      'items': [for (final item in items) item.native],
      'dark': context.dark,
      'title': title,
      'cancel': context.tr('取消', 'Cancel'),
    });
    return owns() && items.any((e) => e.id == choice) ? choice : null;
  } finally {
    router.removeGlobalRoute(outside);
    if (_activeMenu == request) _activeMenu = null;
  }
}

Future<T?> cornerMenu<T>(
  BuildContext context,
  String title,
  Rect source,
  WidgetBuilder menu, {
  bool inline = false,
}) async {
  final route = RawDialogRoute<T>(
    barrierDismissible: true,
    barrierLabel: MaterialLocalizations.of(context).modalBarrierDismissLabel,
    barrierColor: Colors.transparent,
    transitionDuration: context.motion(const Duration(milliseconds: 295)),
    pageBuilder: (ctx, _, _) => Material(
      type: MaterialType.transparency,
      child: SingleChildScrollView(
        primary: false,
        padding: const EdgeInsets.fromLTRB(7, 8, 7, 10),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (title.isNotEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 14,
                  vertical: 9,
                ),
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: ctx.secondary, fontSize: 13),
                ),
              ),
            menu(ctx),
          ],
        ),
      ),
    ),
    transitionBuilder: (ctx, anim, _, content) {
      final t = drift.transform(anim.value);
      final screen = MediaQuery.sizeOf(ctx);
      final safe = MediaQuery.viewPaddingOf(ctx);
      final leftEdge = safe.left + 14;
      final rightEdge = screen.width - safe.right - 14;
      final bottom =
          screen.height -
          math.max(safe.bottom, MediaQuery.viewInsetsOf(ctx).bottom) -
          10;
      final menuWidth = math.min(244.0, rightEdge - leftEdge - 4);
      final above = inline && bottom - source.top < source.bottom - safe.top;
      final topY = math.max(safe.top, source.top);
      final bottomY = math.min(bottom, source.bottom);
      final available = above ? bottomY - safe.top - 8 : bottom - topY;
      // The expanding panel uses the button rectangle on frame zero. Near
      // either side of the screen slide just far enough to keep it on screen.
      final left = source.left.clamp(leftEdge, rightEdge - menuWidth);
      final x = source.left + (left - source.left) * t;
      final alignment = above
          ? Alignment.bottomLeft
          : inline
          ? Alignment.topLeft
          : Alignment.topRight;
      return Stack(
        children: [
          Positioned(
            top: above ? null : topY,
            bottom: above ? screen.height - bottomY : null,
            left: inline ? x : null,
            right: inline
                ? null
                : math.max(safe.right + 14, screen.width - source.right),
            child: ConstrainedBox(
              constraints: BoxConstraints(
                minWidth: math.min(source.width, menuWidth),
                maxWidth: menuWidth,
                minHeight: source.height,
                maxHeight: math.max(source.height, available),
              ),
              child: Glass(
                key: const ValueKey('corner-menu'),
                radius: 21 + 7 * t,
                opacity: .82 + .09 * t,
                child: Align(
                  widthFactor:
                      (source.width / menuWidth).clamp(0, 1) * (1 - t) + t,
                  heightFactor: t,
                  alignment: alignment,
                  child: SizedBox(
                    width: menuWidth,
                    child: Opacity(
                      opacity: const Interval(
                        .09,
                        .95,
                        curve: Curves.easeOut,
                      ).transform(anim.value),
                      child: Transform.translate(
                        offset: Offset(
                          (inline ? -10 : 10) * (1 - t),
                          (above ? 8 : -8) * (1 - t),
                        ),
                        child: content,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      );
    },
  );
  final selected = await Navigator.of(context, rootNavigator: true).push(route);
  // Keep the original trigger out of the tree through the reverse transition.
  await route.completed;
  return selected;
}
