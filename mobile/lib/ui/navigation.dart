import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import '../data/conversations.dart';
import 'dock_glyph.dart';
import 'ios_surface.dart';
import 'floating_menu.dart';
import 'style.dart';
import 'editor.dart';

part 'history_position.dart';

enum TabPage { home, asta, agent, more }

extension PageLabels on TabPage {
  String title(BuildContext context) => switch (this) {
    TabPage.home => context.tr('首页', 'Home'),
    TabPage.asta => 'Asta',
    TabPage.agent => 'Agent',
    TabPage.more => context.tr('更多', 'More'),
  };
  IconData icon(bool selected) => switch (this) {
    TabPage.home => selected ? CupertinoIcons.house_fill : CupertinoIcons.house,
    TabPage.asta => selected ? CupertinoIcons.burst_fill : CupertinoIcons.burst,
    TabPage.agent => selected ? Icons.terminal_rounded : Icons.code_rounded,
    TabPage.more =>
      selected
          ? CupertinoIcons.square_grid_2x2_fill
          : CupertinoIcons.square_grid_2x2,
  };
  Widget glyph(bool selected, double size, [Color? color]) {
    if (this == TabPage.home) {
      return WebIcon.named(
        selected ? 'mobile-home-fill' : 'mobile-home',
        size: size,
        color: color,
      );
    }
    return WebIcon(icon(selected), size: size, color: color);
  }
}

class Dock extends StatefulWidget {
  static const layoutHeight = 54.0;
  // Retain the space around the dock independently of the resting lens.
  static const pressedOutset = 10.0;

  const Dock({
    super.key,
    required this.pages,
    required this.active,
    required this.choose,
    required this.pin,
    required this.waiting,
  });
  final List<TabPage> pages;
  final TabPage active;
  final ValueChanged<TabPage> choose;
  final ValueChanged<Rect?> pin;
  final bool waiting;
  @override
  State<Dock> createState() => _DockState();
}

class _DockState extends State<Dock> {
  double? drag;
  ({double width, double height})? _systemLens;

  void _receiveDockMetrics(double width, double height) {
    if (!mounted ||
        !width.isFinite ||
        !height.isFinite ||
        width <= 0 ||
        height <= 0) {
      return;
    }
    final next = (width: width, height: height);
    if (_systemLens != next) setState(() => _systemLens = next);
  }

  @override
  Widget build(BuildContext context) {
    final parts = widget.pages;
    final android = defaultTargetPlatform == TargetPlatform.android;
    final system = _systemLens;
    final available = math.min(
      81.0,
      (MediaQuery.sizeOf(context).width - 64) / parts.length,
    );
    // UIKit rounds its tab bar internally. Use the same grid for both views.
    final segment = system == null ? available : available.floorToDouble();
    final width = segment * parts.length;
    final at = math.max(0, parts.indexOf(widget.active));
    final selected = drag ?? at.toDouble();

    String glyphName(TabPage page, {bool active = false}) {
      if (page == TabPage.home) {
        return active ? 'mobile-home-fill' : 'mobile-home';
      }
      if ((android || system != null) && active) {
        if (page == TabPage.asta) return 'mobile-asta-fill';
        if (page == TabPage.more) return 'mobile-layout-grid-fill';
      }
      return WebIcon(page.icon(false)).assetName!;
    }

    void hold(int index) {
      final area = menuBounds(context);
      widget.pin(
        area == null
            ? null
            : Rect.fromLTWH(
                area.left + index * segment,
                area.top,
                segment,
                area.height,
              ),
      );
    }

    final tabs = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onHorizontalDragStart: (d) => setState(() => drag = at.toDouble()),
      onHorizontalDragUpdate: (d) {
        final next = (d.localPosition.dx / segment - .5).clamp(
          0.0,
          parts.length - 1.0,
        );
        if (drag?.round() != next.round() && context.vibrates) {
          HapticFeedback.selectionClick();
        }
        setState(() => drag = next);
      },
      onHorizontalDragCancel: () => setState(() => drag = null),
      onHorizontalDragEnd: (_) {
        final jump = drag?.round();
        setState(() => drag = null);
        if (jump != null) widget.choose(parts[jump]);
      },
      child: SizedBox(
        width: width,
        height: Dock.layoutHeight,
        child: TweenAnimationBuilder<double>(
          tween: Tween(end: selected),
          duration: context.motion(
            system == null && drag == null ? glide : Duration.zero,
          ),
          curve: drag != null
              ? Curves.linear
              : android
              ? Curves.easeOutCubic
              : Curves.easeOutBack,
          builder: (context, position, _) {
            final magnified = !android && drag != null && !context.still;
            final lens = Rect.fromCenter(
              center: Offset((position + .5) * segment, Dock.layoutHeight / 2),
              width:
                  system?.width ??
                  math.min(62.0, segment - 4) * (magnified ? 1.18 : 1),
              height: system?.height ?? (magnified ? 45.0 : 40.0),
            );
            return Stack(
              clipBehavior: Clip.none,
              children: [
                Positioned.fromRect(
                  rect: lens,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      borderRadius: BorderRadius.circular(lens.height / 2),
                      color: android
                          ? Color.lerp(
                              context.paper,
                              context.ink,
                              context.dark ? .24 : .16,
                            )
                          : context.ink.withValues(
                              alpha: context.dark ? .15 : .076,
                            ),
                      gradient: android || system != null
                          ? null
                          : LinearGradient(
                              begin: Alignment.topLeft,
                              end: Alignment.bottomRight,
                              colors: [
                                context.cell.withValues(alpha: .36),
                                context.ink.withValues(alpha: .018),
                                context.cell.withValues(alpha: .24),
                              ],
                            ),
                      border: android || system != null
                          ? null
                          : Border.all(
                              color: context.cell.withValues(alpha: .55),
                              width: .7,
                            ),
                    ),
                  ),
                ),
                Row(
                  children: [
                    for (final (index, page) in parts.indexed)
                      SizedBox(
                        width: segment,
                        height: Dock.layoutHeight,
                        child: Tap(
                          key: ValueKey('tab-${page.name}'),
                          label: page.title(context),
                          selected: at == index,
                          onTap: () => widget.choose(page),
                          onHold: page == TabPage.agent
                              ? () => hold(index)
                              : null,
                          haptic: true,
                          child: Stack(
                            alignment: Alignment.center,
                            children: [
                              if (android)
                                WebIcon.named(
                                  glyphName(
                                    page,
                                    active: selected.round() == index,
                                  ),
                                  size: page == TabPage.asta ? 22 : 18,
                                  color: selected.round() == index
                                      ? context.ink
                                      : context.secondary,
                                )
                              else
                                DockGlyph(
                                  name: glyphName(
                                    page,
                                    active: selected.round() == index,
                                  ),
                                  size: page == TabPage.asta ? 22 : 18,
                                  color:
                                      system != null ||
                                          selected.round() == index
                                      ? context.ink
                                      : context.ink.withValues(alpha: .73),
                                  lens: system != null || context.still
                                      ? Rect.zero
                                      : lens.shift(
                                          Offset(
                                            -(index + .5) * segment,
                                            -Dock.layoutHeight / 2,
                                          ),
                                        ),
                                ),
                              if (widget.waiting && page == TabPage.more)
                                Positioned(
                                  top: system == null ? 10 : 12,
                                  right: segment / 2 - 17,
                                  child: DecoratedBox(
                                    decoration: BoxDecoration(
                                      shape: BoxShape.circle,
                                      color: context.tint,
                                    ),
                                    child: const SizedBox.square(dimension: 7),
                                  ),
                                ),
                            ],
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            );
          },
        ),
      ),
    );
    if (!IosSurface.available) return tabs;
    // Leave room to render the pressed lens outside the first/last cell.
    // Neither the hit grid nor the space below the composer grows with it.
    final surfaceWidth = width + (system == null ? 0.0 : 32.0);
    final surfaceHeight = system == null
        ? Dock.layoutHeight
        : Dock.layoutHeight + 2 * (Dock.pressedOutset + 2);
    return SizedBox(
      width: width,
      height: Dock.layoutHeight,
      child: OverflowBox(
        minWidth: surfaceWidth,
        maxWidth: surfaceWidth,
        minHeight: surfaceHeight,
        maxHeight: surfaceHeight,
        child: IosSurface(
          kind: SurfaceKind.dock,
          dark: context.dark,
          fallback: Center(child: tabs),
          onDockMetrics: _receiveDockMetrics,
          control: {
            'cellWidth': segment,
            'scope': parts.map((page) => page.name).join('/'),
            'items': [
              for (final page in parts)
                {
                  'id': page.name,
                  'label': page.title(context),
                  'icon': glyphName(page),
                },
            ],
            'index': at,
            'unpin': context.tr('取消固定', 'Unpin'),
            'waiting': widget.waiting,
            'still': context.still,
            'haptic': context.vibrates,
          },
          onAction: (id) {
            if (id == 'pin') {
              final index = parts.indexOf(TabPage.agent);
              if (index >= 0) hold(index);
            } else {
              final page = parts.where((item) => item.name == id).firstOrNull;
              if (page != null) widget.choose(page);
            }
          },
        ),
      ),
    );
  }
}

bool get _sectionFade => defaultTargetPlatform == TargetPlatform.android;

ui.Shader _historyFade(double top, double width) => const LinearGradient(
  begin: Alignment.topCenter,
  end: Alignment.bottomCenter,
  colors: [Colors.transparent, Colors.white],
).createShader(Rect.fromLTWH(0, top - 4, width, 28));

/// On Android keep both backdrop reads outside the foreground mask, including
/// the frame where the transition's opacity and image filter disappear.
class _HistoryStatusEdge extends StatefulWidget {
  const _HistoryStatusEdge({required this.child});
  final Widget child;

  @override
  State<_HistoryStatusEdge> createState() => _HistoryStatusEdgeState();
}

class _HistoryStatusEdgeState extends State<_HistoryStatusEdge> {
  bool _scrolled = false;

  bool _observe(ScrollMetrics metrics, int depth) {
    if (depth == 0 && _scrolled != (metrics.extentBefore > 0)) {
      setState(() => _scrolled = metrics.extentBefore > 0);
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final top = MediaQuery.viewPaddingOf(context).top;
    final local = _sectionFade;
    final blur =
        top > 0 && !context.still && !MediaQuery.highContrastOf(context);
    final stack = Stack(
      fit: StackFit.expand,
      children: [
        if (local)
          NotificationListener<ScrollMetricsNotification>(
            onNotification: (n) => _observe(n.metrics, n.depth),
            child: NotificationListener<ScrollNotification>(
              onNotification: (n) => _observe(n.metrics, n.depth),
              child: widget.child,
            ),
          )
        else
          widget.child,
        if (blur)
          for (final (edge, sigma) in const [(17.0, 1.6), (9.0, 3.6)])
            Positioned(
              top: 0,
              left: 0,
              right: 0,
              height: top + edge,
              child: IgnorePointer(
                child: ClipRect(
                  child: BackdropFilter(
                    enabled: !local || _scrolled,
                    blendMode: BlendMode.src,
                    filter: ui.ImageFilter.blur(sigmaX: sigma, sigmaY: sigma),
                    child: const SizedBox.expand(),
                  ),
                ),
              ),
            ),
      ],
    );
    if (local) return stack;
    return ShaderMask(
      blendMode: BlendMode.dstIn,
      shaderCallback: (rect) => _historyFade(top > 0 ? top : -24, rect.width),
      child: stack,
    );
  }
}

/// The underlying thread keeps its original layout during the entire gesture.
class HistoryGlass extends StatefulWidget {
  const HistoryGlass({
    super.key,
    required this.data,
    required this.controller,
    required this.choose,
    required this.pages,
    required this.settings,
    required this.open,
    required this.create,
    required this.close,
  });
  final Conversations data;
  final AnimationController controller;
  final ValueChanged<TabPage> choose;
  final List<TabPage> pages;
  final VoidCallback settings, create, close;
  final ValueChanged<ThreadInfo> open;
  @override
  State<HistoryGlass> createState() => _HistoryGlassState();
}

class _HistoryGlassState extends State<HistoryGlass> {
  final field = TextEditingController();
  final focus = FocusNode();
  bool searching = false;
  final searchLimits = <String, int>{};
  _HistoryScroll? _history;
  _HistoryMemory get memory => _history!.memory;
  Set<String> get collapsed => memory.collapsed;
  Map<String, int> get limits => searching ? searchLimits : memory.limits;
  List<HistorySection>? _presented;
  bool _titleMenuOpen = false;
  Conversations get c => widget.data;
  @override
  void initState() {
    super.initState();
    widget.controller.addStatusListener(status);
    setSidebarTransition(
      c,
      !widget.controller.isDismissed && !widget.controller.isCompleted,
    );
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _bindHistory();
  }

  void _bindHistory() {
    final bucket = PageStorage.of(context);
    final id = (_HistoryMemory, c.remote.scope);
    final saved = bucket.readState(context, identifier: id) as _HistoryMemory?;
    if (saved != null && _history?.memory == saved) return;
    final state = saved ?? _HistoryMemory();
    bucket.writeState(context, state, identifier: id);
    _history?.dispose();
    _history = _HistoryScroll(state);
  }

  @override
  void didUpdateWidget(HistoryGlass oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.data.remote.scope != c.remote.scope) {
      _presented = null;
      searching = false;
      field.clear();
      searchLimits.clear();
      _bindHistory();
    }
    if (oldWidget.controller != widget.controller || oldWidget.data != c) {
      oldWidget.controller.removeStatusListener(status);
      setSidebarTransition(oldWidget.data, false);
      widget.controller.addStatusListener(status);
      setSidebarTransition(
        c,
        !widget.controller.isDismissed && !widget.controller.isCompleted,
      );
    }
  }

  void status(AnimationStatus s) {
    setSidebarTransition(
      c,
      s != AnimationStatus.dismissed && s != AnimationStatus.completed,
    );
    if (s == AnimationStatus.dismissed || s == AnimationStatus.completed) {
      setState(() => _presented = null);
    }
    if (s == AnimationStatus.reverse || s == AnimationStatus.dismissed) {
      dismissNativeMenus();
    }
    if (s == AnimationStatus.dismissed && searching) done();
  }

  void done() {
    focus.unfocus();
    field.clear();
    searchLimits.clear();
    setState(() => searching = false);
    c.setSidebarQuery('');
  }

  void search(String query) {
    searchLimits.clear();
    c.setSidebarQuery(query);
  }

  Widget _historyRow(
    BuildContext context,
    HistorySection section,
    ThreadInfo row,
  ) {
    final selected =
        row.id == c.conversationId &&
        c.lane == row.lane &&
        (row.lane != Lane.agent || row.workspaceId == c.workspaceId);
    final identity = _historyIdentity(section, row);
    // The row keeps its scroll extent. Only the title owns the tap.
    return Padding(
      key: ValueKey('history-row:${section.key}:$identity'),
      padding: const EdgeInsets.only(left: 27, right: 7),
      child: SizedBox(
        height: _threadHeight,
        child: Row(
          children: [
            Flexible(
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: MediaQuery.sizeOf(context).width * .60,
                ),
                child: Builder(
                  key: ValueKey('menu-owner:${section.key}:$identity'),
                  builder: (rowContext) => Tap(
                    key: ValueKey('thread:${section.key}:$identity'),
                    onTap: () => widget.open(row),
                    onHold: () => threadMenu(rowContext, row),
                    selected: selected,
                    scale: .982,
                    child: Text(
                      row.title.isEmpty
                          ? context.tr('新对话', 'New chat')
                          : row.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 15.5, height: 1.3),
                    ),
                  ),
                ),
              ),
            ),
            if (row.running || row.unread)
              Padding(
                padding: const EdgeInsets.only(left: 8),
                child: row.running
                    ? const RunningDot()
                    : const UnreadCompletionDot(),
              ),
          ],
        ),
      ),
    );
  }

  @override
  void dispose() {
    widget.controller.removeStatusListener(status);
    setSidebarTransition(c, false);
    _history?.dispose();
    field.dispose();
    focus.dispose();
    super.dispose();
  }

  Future<void> threadMenu(BuildContext owner, ThreadInfo item) async {
    final pinned = c.isPinned(item);
    final items = [
      MenuChoice(
        'toggle-pin',
        CupertinoIcons.pin,
        pinned ? context.tr('取消置顶', 'Unpin') : context.tr('置顶', 'Pin'),
      ),
      if (item.lane == Lane.chat)
        MenuChoice(
          'rename',
          CupertinoIcons.pencil,
          context.tr('重命名', 'Rename'),
        ),
      MenuChoice(
        'copy',
        CupertinoIcons.doc_on_doc,
        context.tr('复制标题', 'Copy title'),
      ),
      if (!item.running)
        MenuChoice(
          'delete',
          CupertinoIcons.trash,
          context.tr('删除', 'Delete'),
          danger: true,
        ),
    ];
    if (_titleMenuOpen) return;
    String? choice;
    _titleMenuOpen = IosSurface.available;
    try {
      choice = await (IosSurface.available
          ? nativeMenu(owner, menuBounds(owner), items, title: item.title)
          : panel<String>(
              context,
              item.title,
              (ctx) => menuChoices(ctx, items),
            ));
    } finally {
      _titleMenuOpen = false;
    }
    if (!mounted ||
        !owner.mounted ||
        widget.controller.isDismissed ||
        widget.controller.status == AnimationStatus.reverse) {
      return;
    }
    if (choice == 'toggle-pin') {
      try {
        await c.setPinned(item, !pinned);
      } catch (_) {
        if (mounted) {
          hint(
            context,
            context.tr('置顶设置保存失败', 'Could not save pinned conversations'),
          );
        }
      }
      return;
    }
    if (choice == 'copy') {
      await copyText(context, item.title);
      return;
    }
    if (choice == 'rename') {
      final name = await inputText(
        context,
        context.tr('重命名', 'Rename'),
        item.title,
        short: true,
      );
      if (name != null && mounted) await c.rename(item, name);
    }
    if (choice == 'delete' &&
        mounted &&
        await confirm(
          context,
          context.tr('删除此对话？', 'Delete conversation?'),
          item.title,
          context.tr('删除', 'Delete'),
          danger: true,
        ) &&
        mounted) {
      await c.delete(item);
    }
    if (mounted && searching) search(field.text);
  }

  @override
  Widget build(BuildContext context) {
    final width = MediaQuery.sizeOf(context).width;
    final safe = MediaQuery.viewPaddingOf(context);
    final inset = MediaQuery.viewInsetsOf(context).bottom;
    final closeWidth = safe.right + (width * .15).clamp(52.0, 82.0);
    // A refresh may finish one workspace at a time during a drag. Keep the
    // rows under the finger fixed until the entire drawer has settled.
    if (widget.controller.isDismissed ||
        widget.controller.isCompleted ||
        _presented == null) {
      _presented = c.sections;
    }
    final sections = _presented!
        .where(
          (s) =>
              !searching ||
              field.text.isEmpty ||
              s.threads.isNotEmpty ||
              s.loading ||
              s.error != null,
        )
        .toList();
    final bottom = math.max(safe.bottom, 18.0);
    return AnimatedBuilder(
      animation: widget.controller,
      builder: (context, child) {
        final t = widget.controller.value;
        if (t <= 0) return const SizedBox.shrink();
        final slide = (1 - t) * (.8 + 1.4 * t);
        final shown = const Interval(.42, 1, curve: Curves.easeIn).transform(t);
        final controls = const Interval(
          .872,
          1,
          curve: Curves.easeIn,
        ).transform(t);
        return Stack(
          fit: StackFit.expand,
          children: [
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: widget.close,
            ),
            Transform.translate(
              offset: Offset(-width * .51 * slide, 0),
              child: Opacity(
                opacity: shown,
                child: ImageFiltered(
                  enabled: !IosSurface.available && t < .99 && !context.still,
                  imageFilter: ui.ImageFilter.blur(
                    sigmaX: 10 * (1 - t),
                    sigmaY: 10 * (1 - t),
                  ),
                  child: _HistoryStatusEdge(child: child!),
                ),
              ),
            ),
            // Keep the reserved dismiss strip outside the scrollable's hit
            // test. It must still receive taps while a list fling is settling.
            Positioned(
              right: 0,
              top: 0,
              bottom: inset + bottom + 80,
              width: closeWidth,
              child: Semantics(
                label: context.tr('关闭侧边栏', 'Close sidebar'),
                button: true,
                child: Listener(
                  onPointerDown: (event) {
                    // UIKit may consume the up event while dismissing the
                    // context menu. End this pointer in Flutter too, or the
                    // recognizer will retain it across subsequent taps.
                    if (!_titleMenuOpen || !widget.controller.isCompleted) {
                      return;
                    }
                    WidgetsBinding.instance.cancelPointer(event.pointer);
                    dismissNativeMenus();
                    widget.close();
                  },
                  child: GestureDetector(
                    key: const ValueKey('sidebar-close-strip'),
                    behavior: HitTestBehavior.opaque,
                    onTap: widget.close,
                  ),
                ),
              ),
            ),
            Positioned(
              bottom: bottom + inset,
              left: 0,
              right: 0,
              child: Opacity(
                opacity: controls,
                child: Stack(
                  children: [
                    AnimatedPositioned(
                      duration: context.motion(glide),
                      left: searching ? -105 : 32,
                      top: 0,
                      curve: settle,
                      child: Tap(
                        onTap: widget.create,
                        child: Glass(
                          color: context.tint,
                          blur: 0,
                          opacity: 1,
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 19.5,
                            ),
                            child: SizedBox(
                              height: 44,
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  const WebIcon(
                                    CupertinoIcons.square_pencil,
                                    color: Colors.white,
                                    size: 19,
                                  ),
                                  const SizedBox(width: 8),
                                  Text(
                                    context.tr('新建', 'New'),
                                    style: const TextStyle(
                                      color: Colors.white,
                                      fontWeight: FontWeight.w600,
                                      fontSize: 15,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                    AnimatedContainer(
                      duration: context.motion(glide),
                      curve: settle,
                      height: 44,
                      margin: EdgeInsets.only(
                        left: searching ? 19 : width - 136,
                        right: searching ? 19 : 30,
                      ),
                      child: Glass(
                        child: Row(
                          children: [
                            Tap(
                              label: context.tr('搜索', 'Search'),
                              size: 44,
                              onTap: () {
                                setState(() => searching = true);
                                WidgetsBinding.instance.addPostFrameCallback((
                                  _,
                                ) {
                                  if (mounted) focus.requestFocus();
                                });
                              },
                              child: const WebIcon(
                                CupertinoIcons.search,
                                size: 21,
                              ),
                            ),
                            Expanded(
                              child: searching
                                  ? TextField(
                                      focusNode: focus,
                                      controller: field,
                                      onChanged: search,
                                      style: const TextStyle(fontSize: 16),
                                      decoration: InputDecoration.collapsed(
                                        hintText: context.tr(
                                          '搜索对话',
                                          'Search chats',
                                        ),
                                      ),
                                    )
                                  : const SizedBox(),
                            ),
                            Tap(
                              size: 44,
                              label: searching
                                  ? context.tr('取消', 'Cancel')
                                  : context.tr('设置', 'Settings'),
                              onTap: searching ? done : widget.settings,
                              child: WebIcon(
                                searching
                                    ? CupertinoIcons.xmark
                                    : CupertinoIcons.gear_alt,
                                size: 22,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
        );
      },
      child: GestureDetector(
        key: ObjectKey(_history),
        behavior: HitTestBehavior.opaque,
        onTap: widget.close,
        child: _HistoryList(
          key: ValueKey(searching ? 'history-search' : 'workspace-history'),
          history: searching ? null : _history,
          sections: sections,
          physics: const BouncingScrollPhysics(
            parent: AlwaysScrollableScrollPhysics(),
          ),
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          padding: EdgeInsets.fromLTRB(
            safe.left,
            safe.top + 24,
            closeWidth,
            inset + bottom + 80,
          ),
          itemBuilder: (context, i) {
            if (i == 0) {
              return Padding(
                padding: const EdgeInsets.only(left: 27),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (!searching) ...[
                      for (final page in widget.pages)
                        Tap(
                          onTap: () => widget.choose(page),
                          scale: .97,
                          child: SizedBox(
                            height: 52,
                            child: Row(
                              children: [
                                SizedBox.square(
                                  dimension: 25,
                                  child: Center(child: page.glyph(false, 21)),
                                ),
                                const SizedBox(width: 15),
                                Text(
                                  page.title(context),
                                  style: const TextStyle(
                                    fontSize: 21,
                                    height: 1.16,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      const SizedBox(height: 23),
                    ] else ...[
                      Text(
                        context.tr('搜索结果', 'Search results'),
                        style: const TextStyle(
                          fontSize: 20,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                      if (sections.isEmpty)
                        Padding(
                          padding: const EdgeInsets.only(top: 24),
                          child: Text(
                            context.tr('未找到对话', 'No conversations found'),
                            style: TextStyle(color: context.secondary),
                          ),
                        ),
                    ],
                  ],
                ),
              );
            }
            final s = sections[i - 1];
            final folded = collapsed.contains(s.key) && !searching;
            final limit = searching
                ? searchLimits[s.key] ?? 8
                : memory.limit(s, sections.length);
            final rows = s.threads.take(limit);
            final more = s.threads.length > limit || s.hasMore;
            return Padding(
              key: ValueKey('section:${s.key}'),
              padding: const EdgeInsets.only(bottom: 12),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Tap(
                    key: ValueKey('heading:${s.key}'),
                    scale: .985,
                    onTap: searching
                        ? null
                        : () => setState(() {
                            if (folded) {
                              collapsed.remove(s.key);
                            } else {
                              dismissNativeMenus();
                              collapsed.add(s.key);
                            }
                          }),
                    child: Padding(
                      padding: const EdgeInsets.only(left: 27),
                      child: SizedBox(
                        height: _headingHeight,
                        child: Row(
                          children: [
                            if (s.lane == Lane.agent) ...[
                              WebIcon.named(
                                s.key == 'pinned'
                                    ? 'pin'
                                    : folded
                                    ? 'folder-closed'
                                    : 'folder-open',
                                size: 17,
                                color: context.secondary,
                              ),
                              const SizedBox(width: 7),
                            ],
                            Flexible(
                              child: ConstrainedBox(
                                constraints: BoxConstraints(
                                  maxWidth: width * .60,
                                ),
                                child: Text(
                                  s.lane == Lane.chat
                                      ? context.tr('聊天', 'Chats')
                                      : s.title,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(
                                    fontSize: 15.5,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                              ),
                            ),
                            if (!searching) ...[
                              const SizedBox(width: 5),
                              AnimatedRotation(
                                turns: folded ? -.25 : 0,
                                duration: context.motion(_SectionBody.duration),
                                curve: Curves.easeInOutCubic,
                                child: WebIcon.named(
                                  'chevron-down',
                                  size: 14,
                                  color: context.quiet,
                                ),
                              ),
                            ],
                            if (s.cached)
                              Padding(
                                padding: const EdgeInsets.only(left: 7),
                                child: Text(
                                  context.tr('本地记录', 'Cached'),
                                  style: TextStyle(
                                    color: context.secondary,
                                    fontSize: 12,
                                  ),
                                ),
                              ),
                            if (s.loading)
                              const Padding(
                                padding: EdgeInsets.only(left: 8),
                                child: WaitPulse(radius: 6),
                              ),
                          ],
                        ),
                      ),
                    ),
                  ),
                  _SectionBody(
                    folded: folded,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        for (final row in rows) _historyRow(context, s, row),
                        if (s.error != null)
                          Tap(
                            onTap: () => c.refreshSection(s.workspaceId),
                            child: Padding(
                              padding: const EdgeInsets.fromLTRB(27, 9, 0, 9),
                              child: Text(
                                context.tr(
                                  '加载失败，点击重试',
                                  'Couldn’t load. Tap to retry',
                                ),
                                style: TextStyle(
                                  fontSize: 14,
                                  color: context.secondary,
                                ),
                              ),
                            ),
                          )
                        else if (more)
                          Tap(
                            key: ValueKey('more:${s.key}'),
                            scale: .99,
                            onTap: s.loading
                                ? null
                                : () {
                                    if (s.threads.length <= limit) {
                                      c.loadMoreHistory(s.workspaceId);
                                    }
                                    setState(() => limits[s.key] = limit + 8);
                                  },
                            child: Padding(
                              padding: const EdgeInsets.fromLTRB(27, 8, 0, 8),
                              child: Text(
                                context.tr('显示更多', 'Show more'),
                                style: TextStyle(
                                  fontSize: 14,
                                  color: context.secondary,
                                ),
                              ),
                            ),
                          )
                        else if (rows.isEmpty && !s.loading)
                          Padding(
                            padding: const EdgeInsets.fromLTRB(27, 6, 0, 10),
                            child: Text(
                              context.tr('暂无对话', 'No conversations'),
                              style: TextStyle(
                                fontSize: 14,
                                color: context.secondary,
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}

class _SectionBody extends StatelessWidget {
  const _SectionBody({required this.folded, required this.child});
  static const duration = Duration(milliseconds: 280);
  final bool folded;
  final Widget child;

  @override
  Widget build(BuildContext context) => TweenAnimationBuilder<double>(
    tween: Tween(end: folded ? 0 : 1),
    duration: context.motion(duration),
    curve: Curves.easeInOutCubic,
    child: child,
    builder: (context, amount, body) {
      if (amount == 0) return const SizedBox.shrink();
      return IgnorePointer(
        ignoring: folded,
        child: ExcludeSemantics(
          excluding: folded,
          child: ClipRect(
            child: Align(
              alignment: Alignment.topCenter,
              heightFactor: amount,
              child: body,
            ),
          ),
        ),
      );
    },
  );
}
