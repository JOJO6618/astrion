import 'dart:math' as math;

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../data/conversations.dart';
import 'ios_surface.dart';
import 'model_slider.dart';
import 'phone_switch.dart';
import 'style.dart';

part 'model_modes.dart';

/// Returns true for Manage models, false for Add provider, and null for a
/// regular dismissal. Model and effort changes are saved on selection.
Future<bool?> showModelPicker(BuildContext context, Conversations data) {
  if (data.modelBusy || (data.running && data.lane != Lane.agent)) {
    final text = data.offline || data.cached
        ? context.tr('连接电脑后可切换模型', 'Connect to your computer to switch models')
        : data.running
        ? context.tr('任务结束后可切换模型', 'Switch models when this task finishes')
        : context.tr('正在同步，请稍后再试', 'Syncing. Try again shortly.');
    hint(context, text);
    return Future.value();
  }
  FocusManager.instance.primaryFocus?.unfocus();
  final owner = data.modelOwner;
  return showPhoneSheet<bool>(
    context: context,
    // Reserve downward movement on the rail for Swarm. The handle, close
    // button, platform Back and barrier all dismiss the sheet.
    enableDrag: false,
    builder: (context) => _Picker(data, owner),
  );
}

class _Provider {
  _Provider(this.id, this.label, this.icon);
  final String id, label, icon;
  final items = <ModelChoice>[];
}

typedef _PickerInputs = ({
  List<ModelChoice> models,
  String? selected,
  Lane lane,
  bool running,
  bool busy,
  _Modes modes,
});

class _Picker extends StatefulWidget {
  const _Picker(this.data, this.owner);
  final Conversations data;
  final Object owner;

  @override
  State<_Picker> createState() => _PickerState();
}

typedef _Modes = ({bool thinking, String? effort, bool fast, bool swarm});

class _PickerState extends State<_Picker> {
  static const _rowHeight = 47.0;
  static const _headingHeight = 40.0;
  ScrollController? _scroll;
  late _PickerInputs _inputs;
  List<_Provider> _catalogue = const [];
  List<_Provider> _visible = const [];
  ModelChoice? _choice;
  String? _customLabel;
  final _query = TextEditingController();
  final _searchFocus = FocusNode();
  final _closed = <String>{};
  String _filter = '';
  String? _selecting;
  _Modes? _pending;
  bool _refreshing = false;

  Conversations get data => widget.data;
  bool get _owns => mounted && identical(data.modelOwner, widget.owner);
  bool get _saving => _selecting != null || _pending != null;
  _Modes get _state => _pending ?? _inputs.modes;

  _PickerInputs _readInputs() => (
    models: data.models,
    selected: data.model,
    lane: data.lane,
    running: data.running,
    busy: data.modelBusy,
    modes: (
      thinking: data.thinking,
      effort: data.effort,
      fast: data.chatgptFastMode,
      swarm: data.swarm,
    ),
  );

  @override
  void initState() {
    super.initState();
    _inputs = _readInputs();
    data.addListener(_sync);
    _searchFocus.addListener(_focusChanged);
  }

  void _focusChanged() => setState(() {});

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final label = context.tr('自定义', 'Custom');
    if (_customLabel == label) return;
    _customLabel = label;
    _indexModels();
  }

  @override
  void dispose() {
    data.removeListener(_sync);
    _searchFocus.dispose();
    _query.dispose();
    _scroll?.dispose();
    super.dispose();
  }

  void _sync() {
    if (!mounted) return;
    if (!_owns) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && ModalRoute.of(context)?.isCurrent == true) {
          Navigator.pop(context);
        }
      });
      return;
    }
    final next = _readInputs();
    if (next == _inputs) return;
    final changed =
        !identical(next.models, _inputs.models) ||
        next.selected != _inputs.selected;
    setState(() {
      _inputs = next;
      if (changed) _indexModels();
    });
  }

  String _providerKey(ModelChoice model) =>
      model.providerId.isEmpty ? model.provider : model.providerId;

  void _indexModels() {
    final groups = <String, _Provider>{};
    _choice = null;
    for (final model in _inputs.models) {
      if (model.key == _inputs.selected) _choice = model;
      // Distinct accounts may use the same provider label. Never merge them
      // by a repeated display name when the Host supplies a stable ID.
      final provider = _providerKey(model);
      final id = provider.isEmpty ? 'custom' : 'provider:$provider';
      final label = model.provider.isNotEmpty
          ? model.provider
          : provider.isEmpty
          ? _customLabel!
          : provider;
      final group = groups.putIfAbsent(
        id,
        () => _Provider(id, label, model.isChatgpt ? 'codex' : provider),
      );
      group.items.add(model);
    }
    _catalogue = groups.values.toList(growable: false);
    _visible = _matches();
  }

  List<_Provider> _matches() {
    if (_filter.isEmpty) return _catalogue;
    bool matches(String text) => text.toLowerCase().contains(_filter);
    final result = <_Provider>[];
    for (final group in _catalogue) {
      if (matches(group.label) || matches(_providerKey(group.items.first))) {
        result.add(group);
        continue;
      }
      final subset = _Provider(group.id, group.label, group.icon);
      subset.items.addAll(
        group.items.where((m) => matches(m.name) || matches(m.key)),
      );
      if (subset.items.isNotEmpty) result.add(subset);
    }
    return result;
  }

  double _initialOffset(double height) {
    final choice = _choice;
    if (choice == null || _filter.isNotEmpty) return 0;
    var extent = 0.0;
    var target = 0.0;
    for (final group in _catalogue) {
      extent += _headingHeight;
      if (_closed.contains(group.id)) continue;
      if (_providerKey(group.items.first) == _providerKey(choice)) {
        target =
            extent +
            group.items.indexOf(choice) * _rowHeight -
            (height - _rowHeight) / 2;
      }
      extent += _rowHeight * group.items.length;
    }
    return target.clamp(0.0, math.max(0.0, extent - height));
  }

  void _search(String value) {
    setState(() {
      _filter = value.trim().toLowerCase();
      _visible = _matches();
    });
    final scroll = _scroll;
    if (scroll == null) return;
    if (_filter.isNotEmpty) {
      if (scroll.hasClients) scroll.jumpTo(0);
    } else {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (_owns && scroll.hasClients && _filter.isEmpty) {
          scroll.jumpTo(_initialOffset(scroll.position.viewportDimension));
        }
      });
    }
  }

  Future<void> _select(ModelChoice model) async {
    if (!_owns || data.modelBusy || data.running || _saving) return;
    if (model.key == data.model) {
      Navigator.pop(context);
      return;
    }
    final media = data.messages.expand((m) => m.files);
    if ((!model.images && media.any((file) => file.image)) ||
        (!model.videos && media.any((file) => file.video))) {
      hint(
        context,
        context.tr(
          '该模型无法读取对话中的图片或视频',
          'This model cannot read the photos or videos in this conversation.',
        ),
      );
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _selecting = model.key);
    await data.setModel(
      model.key,
      thinking: data.thinking,
      effort: data.effort,
    );
    if (!mounted || !_owns) return;
    setState(() => _selecting = null);
    if (data.error != null || data.model != model.key) {
      hint(
        context,
        data.error ?? context.tr('模型切换失败', 'Could not switch models'),
        warning: true,
      );
    } else if (ModalRoute.of(context)?.isCurrent == true) {
      Navigator.pop(context);
    }
  }

  Future<void> _save(_Modes next) async {
    if (!_owns || data.modelBusy || _saving) return;
    final swarmOnly = next.swarm != data.swarm;
    final model = data.model;
    if (model == null || (data.running && !swarmOnly)) return;
    setState(() => _pending = next);
    if (swarmOnly) {
      await data.setSwarm(next.swarm);
    } else {
      await data.setModel(
        model,
        thinking: next.thinking,
        effort: next.effort,
        chatgptFastMode: next.fast,
      );
    }
    if (!mounted || !_owns) return;
    setState(() => _pending = null);
    if (data.error != null ||
        (swarmOnly ? data.swarm != next.swarm : _state != next)) {
      hint(
        context,
        data.error ?? context.tr('设置未保存', 'Settings were not saved'),
        warning: true,
      );
    }
  }

  Future<void> _reload() async {
    if (!_owns || _refreshing) return;
    setState(() => _refreshing = true);
    await data.refreshSettings();
    if (!mounted || !_owns) return;
    setState(() => _refreshing = false);
    if (data.error case final String error) hint(context, error, warning: true);
  }

  Widget _searchBar(BuildContext context) => Row(
    children: [
      Expanded(
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: context.wash,
            borderRadius: BorderRadius.circular(SheetCloseButton.diameter / 2),
          ),
          child: SizedBox(
            height: SheetCloseButton.diameter,
            child: Row(
              children: [
                const SizedBox(width: 14),
                WebIcon.named('search', color: context.quiet, size: 18),
                const SizedBox(width: 10),
                Expanded(
                  child: TextField(
                    controller: _query,
                    focusNode: _searchFocus,
                    onChanged: _search,
                    textInputAction: TextInputAction.search,
                    onSubmitted: (_) =>
                        FocusManager.instance.primaryFocus?.unfocus(),
                    cursorColor: context.tint,
                    style: TextStyle(fontSize: 16, color: context.ink),
                    decoration: InputDecoration(
                      hintText: context.tr(
                        '搜索模型或提供商',
                        'Search models or providers',
                      ),
                      hintStyle: TextStyle(color: context.quiet, fontSize: 15),
                      border: InputBorder.none,
                      isCollapsed: true,
                    ),
                  ),
                ),
                if (_query.text.isNotEmpty)
                  Tap(
                    label: context.tr('清空搜索', 'Clear search'),
                    size: 40,
                    onTap: () {
                      _query.clear();
                      _search('');
                    },
                    child: WebIcon(
                      CupertinoIcons.xmark,
                      color: context.secondary,
                      size: 15,
                    ),
                  )
                else
                  const SizedBox(width: 12),
              ],
            ),
          ),
        ),
      ),
      Tap(
        size: SheetCloseButton.diameter,
        label: context.tr('管理模型', 'Manage models'),
        onTap: () => Navigator.pop(context, true),
        child: WebIcon(CupertinoIcons.gear_alt, size: 20, color: context.ink),
      ),
    ],
  );

  // Every sliver in a viewport participates in layout. Avoid mounting the
  // pinned header, SVGs, animations and first row of each distant provider.
  Widget _lazyGroup(_Provider group) {
    final closed = _filter.isEmpty && _closed.contains(group.id);
    final height =
        _headingHeight + (closed ? 0 : group.items.length * _rowHeight);
    final space = SliverToBoxAdapter(child: SizedBox(height: height));
    Widget? content;
    return SliverLayoutBuilder(
      key: ValueKey(group.id),
      builder: (context, constraints) {
        final start = constraints.scrollOffset + constraints.cacheOrigin;
        if (start >= height || constraints.remainingCacheExtent <= 0) {
          content = null;
          return space;
        }
        return content ??= _group(context, group, closed);
      },
    );
  }

  Widget _group(BuildContext context, _Provider group, bool closed) {
    return SliverMainAxisGroup(
      key: ValueKey(group.id),
      slivers: [
        PinnedHeaderSliver(
          child: ColoredBox(
            color: context.providerHeading,
            child: Tap(
              key: ValueKey('provider-${group.id}'),
              scale: .985,
              onTap: () {
                if (_filter.isNotEmpty) return;
                setState(
                  () =>
                      closed ? _closed.remove(group.id) : _closed.add(group.id),
                );
              },
              child: SizedBox(
                height: _headingHeight,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 21),
                  child: Row(
                    children: [
                      WebIcon.provider(
                        group.icon,
                        size: 18,
                        color: context.secondary,
                        fallback: group.label,
                      ),
                      const SizedBox(width: 9),
                      Expanded(
                        child: Text(
                          group.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w600,
                            color: context.secondary,
                          ),
                        ),
                      ),
                      if (_filter.isEmpty)
                        AnimatedRotation(
                          turns: closed ? -.25 : 0,
                          duration: context.motion(quick),
                          curve: settle,
                          child: WebIcon(
                            CupertinoIcons.chevron_down,
                            size: 16,
                            color: context.quiet,
                          ),
                        ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
        TweenAnimationBuilder<double>(
          tween: Tween(begin: closed ? 0.0 : 1.0, end: closed ? 0.0 : 1.0),
          duration: _filter.isEmpty
              ? context.motion(const Duration(milliseconds: 245))
              : Duration.zero,
          curve: settle,
          builder: (context, progress, child) {
            // Keep the fixed-extent sliver lazy. Only the row at the moving
            // edge needs clipping, even for a catalogue of hundreds of models.
            final count = group.items.length * progress;
            final whole = count.floor();
            final tail = count - whole;
            return SliverIgnorePointer(
              ignoring: closed,
              sliver: SliverMainAxisGroup(
                slivers: [
                  SliverFixedExtentList.builder(
                    itemExtent: _rowHeight,
                    itemCount: whole,
                    itemBuilder: (context, i) => _item(context, group.items[i]),
                  ),
                  if (tail > 0 && whole < group.items.length)
                    SliverToBoxAdapter(
                      child: ClipRect(
                        child: Align(
                          alignment: Alignment.topCenter,
                          heightFactor: tail,
                          child: SizedBox(
                            height: _rowHeight,
                            child: _item(context, group.items[whole]),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            );
          },
        ),
      ],
    );
  }

  Widget _item(BuildContext context, ModelChoice model) {
    final selected = data.model == model.key;
    return Tap(
      key: ValueKey('model-${model.key}'),
      selected: selected,
      onTap: data.running ? null : () => _select(model),
      haptic: true,
      scale: .98,
      child: Padding(
        padding: const EdgeInsets.only(left: 47, right: 21),
        child: Row(
          children: [
            Expanded(
              child: Text(
                model.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 16,
                  color: context.ink,
                  fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
                ),
              ),
            ),
            const SizedBox(width: 12),
            if (_selecting == model.key)
              const WaitPulse(radius: 8)
            else if (selected)
              WebIcon(CupertinoIcons.checkmark, size: 20, color: context.ink),
          ],
        ),
      ),
    );
  }

  Widget _empty(BuildContext context) {
    final filtered = _filter.isNotEmpty;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 20),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              filtered
                  ? context.tr('没有匹配的模型', 'No matching models')
                  : context.tr('暂时没有可用的模型', 'No models available'),
              style: TextStyle(color: context.secondary, fontSize: 16),
            ),
            if (!filtered) ...[
              const SizedBox(height: 10),
              Wrap(
                alignment: WrapAlignment.center,
                children: [
                  TextButton(
                    onPressed: () => Navigator.pop(context, false),
                    child: Text(context.tr('连接提供商', 'Connect a provider')),
                  ),
                  TextButton(
                    onPressed: _refreshing ? null : _reload,
                    child: Text(context.tr('刷新', 'Refresh')),
                  ),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }

  // Keep this scrollable above the responsive layout. Replacing it mid-drag
  // would detach the sheet controller when the remaining height gets small.
  Widget _handle(ScrollController controller) => SingleChildScrollView(
    controller: controller,
    physics: const AlwaysScrollableScrollPhysics(),
    child: const SizedBox(height: SheetCloseButton.inset, child: SheetHandle()),
  );

  @override
  Widget build(BuildContext context) {
    final groups = _visible;
    final models = _inputs.models;
    final choice = _choice;
    // The outgoing composer keyboard can still be animating when the sheet
    // mounts. Only the sheet's own search field owns keyboard insets here.
    final ime = _searchFocus.hasFocus
        ? MediaQuery.viewInsetsOf(context).bottom
        : 0.0;
    final busy = _saving || data.modelBusy;
    final agent = data.lane == Lane.agent;
    final hasModes =
        choice != null &&
        data.lane != Lane.asta &&
        (agent ||
            choice.stops.length > 1 ||
            choice.isChatgpt ||
            choice.hasEffort);
    final modes = hasModes && ime == 0 && _filter.isEmpty
        ? _ModesPanel(
            key: ValueKey(choice.key),
            model: choice,
            modes: _state,
            locked: data.running || (busy && !_saving),
            agent: agent,
            onChange: _save,
          )
        : null;
    final list = groups.isEmpty
        ? _empty(context)
        : LayoutBuilder(
            builder: (context, bounds) {
              _scroll ??= ScrollController(
                keepScrollOffset: false,
                initialScrollOffset: _initialOffset(bounds.maxHeight),
              );
              return CustomScrollView(
                controller: _scroll,
                keyboardDismissBehavior:
                    ScrollViewKeyboardDismissBehavior.onDrag,
                physics: const BouncingScrollPhysics(
                  parent: AlwaysScrollableScrollPhysics(),
                ),
                slivers: [for (final group in groups) _lazyGroup(group)],
              );
            },
          );
    // Size to the unfiltered catalogue so searching or folding providers does
    // not move the search field. Reserve the full rail and toggle row.
    final preferred =
        (106.0 +
                models.length * _rowHeight +
                _catalogue.length * _headingHeight +
                (hasModes ? 208 : 0))
            .clamp(300.0, 685.0);
    Widget layout(BuildContext context, BoxConstraints bounds) {
      // Keep the rail outside the catalogue so a Swarm pull cannot scroll it.
      final height = bounds.maxHeight;
      final split =
          modes != null &&
          height + PhoneSheetHeader.height < 345 &&
          bounds.maxWidth >= 520;
      // A short landscape column can fit the 96 pt rail and a shared row of switches.
      final minimum = modes == null
          ? 68.0
          : split
          ? 160.0
          : 264.0;
      final body = split
          ? Row(
              children: [
                Expanded(flex: 46, child: list),
                Expanded(flex: 54, child: Center(child: modes)),
              ],
            )
          : Column(
              children: [
                Expanded(child: list),
                if (modes != null) modes,
              ],
            );
      if (height >= minimum) return body;
      return SingleChildScrollView(
        primary: false,
        child: SizedBox(height: minimum, child: body),
      );
    }

    return Padding(
      padding: EdgeInsets.only(bottom: ime),
      child: LayoutBuilder(
        builder: (context, space) {
          if (space.maxHeight <= 0) return const SizedBox.shrink();
          // During the composer's keyboard exit the system padding grows from
          // zero. Use its final value from the start so the rail does not move.
          final bottom = ime == 0
              ? MediaQuery.viewPaddingOf(context).bottom
              : MediaQuery.paddingOf(context).bottom;
          final wanted = math.min(
            preferred,
            MediaQuery.sizeOf(context).height * .79,
          );
          final initial = math.min(1.0, (wanted + bottom) / space.maxHeight);
          return DraggableScrollableSheet(
            expand: false,
            initialChildSize: initial,
            minChildSize: initial * .6,
            maxChildSize: math.max(initial, .93),
            snap: true,
            snapSizes: [initial],
            builder: (context, controller) => PhoneSheetSurface(
              child: SafeArea(
                top: false,
                maintainBottomViewPadding: ime == 0,
                child: MediaQuery.withClampedTextScaling(
                  maxScaleFactor: 1.22,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      // Paint the header before the body. On iOS a later overlay
                      // can disappear when the native mode controls mount.
                      Positioned(
                        left: 0,
                        top: 0,
                        right: 0,
                        child: PhoneSheetHeader.controls(
                          controls: _searchBar(context),
                          drag: _handle(controller),
                        ),
                      ),
                      Padding(
                        padding: const EdgeInsets.only(
                          top: PhoneSheetHeader.height,
                        ),
                        // Cover both the labels and their overlay while saving.
                        // The viewport stays bounded even in short landscape.
                        child: AbsorbPointer(
                          absorbing: busy,
                          child: SwitchLayer(
                            scrollable: false,
                            child: LayoutBuilder(builder: layout),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}
