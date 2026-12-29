import 'dart:async';
import 'dart:typed_data';

import 'package:cross_file/cross_file.dart';
import 'package:flutter/foundation.dart' show SynchronousFuture;
import 'package:flutter/cupertino.dart';

import '../ui/style.dart';
import 'controls.dart';
import 'flight.dart';
import 'media.dart';

/// One menu opening owns one permission check and the first four grid rows.
/// Share in-progress requests too, so a quick tap cannot start a second batch.
class GalleryPreload {
  GalleryPreload(BuildContext context, AttachmentPolicy policy) {
    recent = _prepare(context, policy);
  }

  late final Future<Recents?> recent;
  Recents? _ready;
  bool _valid = true;
  void cancel() {
    _valid = false;
    _ready = null;
  }

  Future<Recents?> _prepare(
    BuildContext context,
    AttachmentPolicy policy,
  ) async {
    try {
      final result = await policy.source.recent(
        imagesOnly: policy.imagesOnly,
        request: false,
      );
      if (!_valid || !context.mounted || result.denied) return null;
      return _ready = (
        denied: false,
        limited: result.limited,
        photos: [
          for (final (i, photo) in result.photos.indexed)
            i < 12 ? _warm(context, photo) : photo,
        ],
      );
    } catch (_) {
      // Only the explicit Photos entry may request access or report errors.
      return null;
    }
  }

  GalleryPhoto _warm(BuildContext context, GalleryPhoto photo) {
    Uint8List? ready;
    Future<Uint8List?> read() async {
      try {
        final bytes = await photo.thumbnail();
        if (!_valid || !context.mounted || bytes == null) return null;
        ready = bytes;
        unawaited(
          precacheImage(MemoryImage(bytes), context, onError: (_, _) {}),
        );
        return bytes;
      } catch (_) {
        return null;
      }
    }

    final pending = read();
    return GalleryPhoto(
      id: photo.id,
      seconds: photo.seconds,
      open: photo.open,
      thumbnail: () => ready != null
          ? SynchronousFuture(ready)
          : pending.then((bytes) => bytes ?? photo.thumbnail()),
    );
  }
}

class PhotoPane extends StatefulWidget {
  const PhotoPane({
    super.key,
    this.preload,
    required this.policy,
    required this.back,
    required this.attach,
    required this.error,
    required this.departing,
    required this.loading,
  });

  final GalleryPreload? preload;
  final bool departing, loading;
  final AttachmentPolicy policy;
  final VoidCallback back;
  final ImportMedia attach;
  final ValueChanged<Object> error;

  @override
  State<PhotoPane> createState() => _PhotoPaneState();
}

class _PhotoPaneState extends State<PhotoPane> with WidgetsBindingObserver {
  final _selection = <String, GalleryPhoto>{};
  final _origins = <String, GlobalKey>{};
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
    // When the menu was open long enough, build the grid on its first frame.
    _recent = widget.preload?._ready;
    if (_recent == null) _load(request: true, preload: widget.preload);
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

  Future<void> _load({bool request = false, GalleryPreload? preload}) async {
    if (_checking) return;
    _checking = true;
    try {
      final prepared = await preload?.recent;
      if (!mounted || ModalRoute.isCurrentOf(context) == false) return;
      final recent =
          (preload?._valid == true ? prepared : null) ??
          await policy.source.recent(
            imagesOnly: policy.imagesOnly,
            request: request,
          );
      if (!mounted) return;
      final current = {for (final item in recent.photos) item.id: item};
      setState(() {
        _recent = recent;
        _failed = false;
        _selection.removeWhere((id, _) => !current.containsKey(id));
        _origins.removeWhere((id, _) => !current.containsKey(id));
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
    final remaining = policy.remaining;
    if (remaining != null && _selection.length >= remaining) {
      widget.error(PickIssue.count);
      return;
    }
    if (remaining != null &&
        photo.seconds != null &&
        (policy.existing.any((f) => f.video) ||
            _selection.values.any((f) => f.seconds != null))) {
      widget.error(PickIssue.videoCount);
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
          return await policy.source.album(
            policy.remaining ?? 0,
            policy.imagesOnly,
          );
        } finally {
          _system = false;
        }
      }
      final files = <XFile>[];
      for (final photo in selected) {
        if (!mounted) return const [];
        final file = await photo.open();
        if (photo.seconds != null) galleryDurations[file] = photo.seconds;
        files.add(file);
      }
      return files;
    }, sources: [for (final photo in selected) _origins[photo.id]!]);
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
        // Removing the source exposes the white grid backing as the flight
        // shrinks. Keep the decoded image in place until the whole pane fades.
        return _Tile(
          key: ValueKey(photo.id),
          origin: _origins.putIfAbsent(photo.id, GlobalKey.new),
          photo: photo,
          index: i + 1,
          order: order,
          departing: widget.departing,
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
                    loading: widget.loading,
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
    required this.departing,
    required this.onTap,
    required this.origin,
  });

  final GlobalKey origin;
  final GalleryPhoto photo;
  final int index, order;
  final bool departing;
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
                    key: widget.origin,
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
          if (!widget.departing)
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
                    border: Border.all(
                      color: CupertinoColors.white,
                      width: 1.4,
                    ),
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
