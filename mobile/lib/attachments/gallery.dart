import 'dart:typed_data';

import 'package:cross_file/cross_file.dart';
import 'package:flutter/cupertino.dart';

import '../ui/style.dart';
import 'controls.dart';
import 'media.dart';

class PhotoPane extends StatefulWidget {
  const PhotoPane({
    super.key,
    required this.policy,
    required this.back,
    required this.attach,
    required this.error,
  });

  final AttachmentPolicy policy;
  final VoidCallback back;
  final Future<void> Function(Future<List<XFile>> Function()) attach;
  final ValueChanged<Object> error;

  @override
  State<PhotoPane> createState() => _PhotoPaneState();
}

class _PhotoPaneState extends State<PhotoPane> with WidgetsBindingObserver {
  final _selection = <String, GalleryPhoto>{};
  // A glimpse of the next row makes the compact tray's scrolling discoverable.
  final _scroll = ScrollController(initialScrollOffset: 6);
  Recents? _recent;
  bool _checking = false, _failed = false;
  bool _system = false;

  AttachmentPolicy get policy => widget.policy;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _load(request: true);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _scroll.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // Re-check access after Settings/limited library changes. A revoked asset
    // must not remain selected or leave a readable thumbnail behind.
    if (state == AppLifecycleState.resumed && !_system) _load();
  }

  Future<void> _load({bool request = false}) async {
    if (_checking) return;
    _checking = true;
    try {
      final recent = await policy.source.recent(
        imagesOnly: policy.imagesOnly,
        request: request,
      );
      if (!mounted) return;
      final current = {for (final item in recent.photos) item.id: item};
      setState(() {
        _recent = recent;
        _failed = false;
        _selection.removeWhere((id, _) => !current.containsKey(id));
        _selection.updateAll((id, _) => current[id]!);
      });
    } catch (_) {
      if (mounted) {
        setState(() {
          _recent = null;
          _failed = true;
          _selection.clear();
        });
      }
    } finally {
      _checking = false;
    }
  }

  Future<void> _manage() async {
    if (_system) return;
    _system = true;
    try {
      await policy.source.editAccess(policy.imagesOnly);
      if (mounted) await _load();
    } catch (error) {
      if (mounted) widget.error(error);
    } finally {
      _system = false;
    }
  }

  Future<void> _settings() async {
    try {
      await policy.source.settings();
    } catch (error) {
      if (mounted) widget.error(error);
    }
  }

  void _toggle(GalleryPhoto photo) {
    if (_selection.containsKey(photo.id)) {
      setState(() => _selection.remove(photo.id));
      return;
    }
    if (_selection.length >= policy.remaining) {
      widget.error(PickIssue.count);
      return;
    }
    final videos =
        _selection.values.where((f) => f.seconds != null).length +
        (photo.seconds != null ? 1 : 0);
    final issue = policy.mediaIssue(
      images: _selection.length + 1 - videos,
      videos: videos,
    );
    if (issue != null) {
      widget.error(issue);
      return;
    }
    setState(() => _selection[photo.id] = photo);
  }

  void _choose() {
    final selected = _selection.values.toList();
    widget.attach(() async {
      if (selected.isEmpty) {
        _system = true;
        try {
          return await policy.source.album(policy.remaining, policy.imagesOnly);
        } finally {
          _system = false;
        }
      }
      final files = <XFile>[];
      for (final photo in selected) {
        if (!mounted) return const [];
        files.add(await photo.open());
      }
      return files;
    });
  }

  Widget _content(BuildContext context) {
    final recent = _recent;
    if (recent == null && !_failed) {
      return Center(child: WaitPulse(color: context.ink));
    }
    if (recent == null || recent.photos.isEmpty) {
      final refused = recent?.denied ?? false;
      return TrayFallback(
        icon: CupertinoIcons.photo_on_rectangle,
        caption: refused
            ? context.tr(
                '允许访问照片，或直接从系统相册选择',
                'Allow photo access or use the system picker',
              )
            : _failed
            ? context.tr('无法加载最近的照片', 'Couldn’t load recent photos')
            : context.tr('暂无可显示的照片', 'No photos to display'),
        actions: {
          if (refused) context.tr('打开设置', 'Open Settings'): _settings,
          if (_failed)
            context.tr('重试', 'Try again'): () => _load(request: true),
        },
      );
    }
    return GridView.builder(
      key: const ValueKey('recent-photos'),
      // Keep the last row reachable even behind the floating action buttons.
      padding: EdgeInsets.only(
        bottom: MediaQuery.viewPaddingOf(context).bottom + 66,
      ),
      primary: false,
      controller: _scroll,
      physics: const BouncingScrollPhysics(
        parent: AlwaysScrollableScrollPhysics(),
      ),
      gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
        crossAxisCount: 3,
        mainAxisSpacing: 2,
        crossAxisSpacing: 2,
      ),
      itemCount: recent.photos.length,
      itemBuilder: (context, i) {
        final photo = recent.photos[i];
        final order = _selection.keys.toList().indexOf(photo.id) + 1;
        return _Tile(
          key: ValueKey(photo.id),
          photo: photo,
          index: i + 1,
          order: order,
          onTap: () => _toggle(photo),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final n = _selection.length;
    final inset = MediaQuery.viewPaddingOf(context).bottom;
    return Stack(
      fit: StackFit.expand,
      children: [
        ColoredBox(
          color: context.cell,
          child: Padding(
            padding: EdgeInsets.only(top: _recent?.limited == true ? 62 : 0),
            child: _content(context),
          ),
        ),
        if (_recent?.limited == true)
          Positioned(
            right: 14,
            top: 14,
            child: LensButton(
              label: context.tr('管理访问', 'Manage access'),
              onTap: _manage,
            ),
          ),
        Positioned(
          left: 20,
          right: 23.7,
          bottom: inset > 31 ? inset - 14 : 17,
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              LensButton(
                icon: CupertinoIcons.chevron_left,
                label: context.tr('返回', 'Back'),
                onTap: widget.back,
              ),
              Flexible(
                child: AnimatedSwitcher(
                  duration: context.motion(quick),
                  transitionBuilder: (child, animation) => FadeTransition(
                    opacity: animation,
                    child: ScaleTransition(
                      scale: Tween(begin: .9, end: 1.0).animate(animation),
                      child: child,
                    ),
                  ),
                  child: LensButton(
                    key: ValueKey(n > 0),
                    label: n == 0
                        ? context.tr('所有照片', 'All photos')
                        : context.tr('添加 ($n)', 'Add ($n)'),
                    onTap: _choose,
                    primary: n > 0,
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _Tile extends StatefulWidget {
  const _Tile({
    super.key,
    required this.photo,
    required this.index,
    required this.order,
    required this.onTap,
  });

  final GalleryPhoto photo;
  final int index, order;
  final VoidCallback onTap;

  @override
  State<_Tile> createState() => _TileState();
}

class _TileState extends State<_Tile> {
  late final Future<Uint8List?> _preview = widget.photo.thumbnail();

  @override
  Widget build(BuildContext context) {
    final selected = widget.order > 0;
    final seconds = widget.photo.seconds;
    final label = seconds == null
        ? context.tr('照片', 'Photo')
        : context.tr('视频', 'Video');
    final fallback = ColoredBox(
      color: context.wash,
      child: WebIcon(CupertinoIcons.photo, color: context.secondary),
    );
    return Tap(
      onTap: widget.onTap,
      haptic: true,
      selected: selected,
      label: '$label ${widget.index}',
      scale: .96,
      child: Stack(
        fit: StackFit.expand,
        children: [
          AnimatedScale(
            duration: context.motion(quick),
            scale: selected ? .925 : 1,
            curve: settle,
            child: FutureBuilder<Uint8List?>(
              future: _preview,
              builder: (context, result) {
                final bytes = result.data;
                if (bytes == null) return fallback;
                return ClipRRect(
                  borderRadius: BorderRadius.circular(2.2),
                  child: Image.memory(
                    bytes,
                    fit: BoxFit.cover,
                    gaplessPlayback: true,
                    errorBuilder: (_, _, _) => fallback,
                  ),
                );
              },
            ),
          ),
          if (seconds != null)
            Positioned(
              right: 8,
              bottom: 8,
              child: Text(
                '${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, '0')}',
                style: const TextStyle(
                  fontSize: 12,
                  fontWeight: FontWeight.w600,
                  color: CupertinoColors.white,
                  shadows: [
                    Shadow(color: CupertinoColors.black, blurRadius: 5),
                  ],
                ),
              ),
            ),
          Positioned(
            top: 9,
            right: 9,
            child: AnimatedScale(
              duration: context.motion(quick),
              scale: selected ? 1 : 0,
              curve: Curves.easeOutBack,
              child: Container(
                height: 23,
                width: 23,
                alignment: Alignment.center,
                decoration: BoxDecoration(
                  color: context.tint,
                  shape: BoxShape.circle,
                  border: Border.all(color: CupertinoColors.white, width: 1.4),
                ),
                child: Text(
                  widget.order.toString(),
                  style: const TextStyle(
                    color: CupertinoColors.white,
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
