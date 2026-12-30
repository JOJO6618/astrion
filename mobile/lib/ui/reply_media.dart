part of 'transcript.dart';

Uri? _mediaLink(String raw) {
  final uri = Uri.tryParse(raw);
  return uri != null &&
          const {'https', 'http'}.contains(uri.scheme) &&
          uri.host.isNotEmpty &&
          uri.userInfo.isEmpty
      ? uri
      : null;
}

class _MediaGroup extends StatefulWidget {
  const _MediaGroup({super.key, required this.source, required this.assets});
  final String source;
  final _ReplyAssets? assets;
  @override
  State<_MediaGroup> createState() => _MediaGroupState();
}

class _MediaGroupState extends State<_MediaGroup> {
  final pages = PageController();
  int index = 0;
  List<ReplyMedia> items = [];
  bool mixed = false;
  @override
  void initState() {
    super.initState();
    try {
      items = ReplyMedia.parse(widget.source);
    } on FormatException catch (error) {
      mixed = error.message == 'mixed';
    }
  }

  @override
  void dispose() {
    pages.dispose();
    super.dispose();
  }

  Widget picture(int i, {double? height, double? width}) {
    final item = items[i];
    return GestureDetector(
      onTap: () => Navigator.push(
        context,
        CupertinoPageRoute<void>(
          fullscreenDialog: true,
          builder: (_) =>
              _MediaViewer(items: items, assets: widget.assets, initial: i),
        ),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(15),
        child: _MediaPicture(
          item.src,
          widget.assets,
          alt: item.name,
          height: height,
          width: width,
        ),
      ),
    );
  }

  Widget caption(String name) => Padding(
    padding: const EdgeInsets.only(top: 5),
    child: Text(
      name,
      textAlign: TextAlign.center,
      style: TextStyle(color: context.secondary, fontSize: 13),
    ),
  );
  @override
  Widget build(BuildContext context) {
    if (items.isEmpty) {
      return Text(
        mixed
            ? context.tr(
                '图片、视频和音频需要分组展示',
                'Group images, videos and audio separately',
              )
            : context.tr(
                '媒体标签不完整或格式不支持',
                'Incomplete or unsupported media tag',
              ),
        style: TextStyle(color: context.secondary),
      );
    }
    final first = items.first;
    Widget player(int i) => _ReplyPlayer(
      key: ValueKey((i, items[i].src)),
      item: items[i],
      inRail: items.length > 1 && first.kind == MediaKind.video,
      assets: widget.assets,
    );
    if (first.kind == MediaKind.audio) {
      return Column(
        spacing: 10,
        children: [for (var i = 0; i < items.length; i++) player(i)],
      );
    }
    if (items.length == 1) {
      if (first.kind == MediaKind.video) return player(0);
      return ReadingBlock(
        child: Column(
          children: [
            ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(context).height * .70,
              ),
              child: picture(0),
            ),
            if (first.name.isNotEmpty) caption(first.name),
          ],
        ),
      );
    }
    final paged =
        context.dependOnInheritedWidgetOfExactType<MediaPaging>()?.enabled ??
        false;
    return HorizontalMedia(
      child: LayoutBuilder(
        builder: (ctx, box) {
          final width = box.maxWidth;
          if (first.kind == MediaKind.video) {
            final videoWidth = width * .92;
            return SizedBox(
              height: videoWidth * 9 / 16 + 48 + 20,
              child: ListView.separated(
                scrollDirection: Axis.horizontal,
                itemBuilder: (_, i) =>
                    SizedBox(width: videoWidth, child: player(i)),
                separatorBuilder: (_, _) => const SizedBox(width: 10),
                itemCount: items.length,
              ),
            );
          }
          if (paged) {
            return Column(
              children: [
                SizedBox(
                  height: math.min(width, MediaQuery.sizeOf(ctx).height * .56),
                  child: PageView.builder(
                    controller: pages,
                    itemCount: items.length,
                    onPageChanged: (value) => setState(() => index = value),
                    itemBuilder: (_, i) => Center(child: picture(i)),
                  ),
                ),
                if (items[index].name.isNotEmpty) caption(items[index].name),
                caption('${index + 1} / ${items.length}'),
              ],
            );
          }
          final height = (width * .56).clamp(145.0, 245.0);
          final hasNames = items.any((v) => v.name.isNotEmpty);
          return Center(
            child: SizedBox(
              height: height + (hasNames ? 28 : 0),
              child: ListView.separated(
                shrinkWrap: true,
                scrollDirection: Axis.horizontal,
                itemCount: items.length,
                separatorBuilder: (_, _) => const SizedBox(width: 9),
                itemBuilder: (_, i) => ConstrainedBox(
                  constraints: BoxConstraints(maxWidth: width),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      SizedBox(
                        height: height,
                        child: picture(i, height: height),
                      ),
                      if (hasNames)
                        Flexible(
                          child: Text(
                            items[i].name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: ctx.secondary,
                              fontSize: 13,
                              height: 1.8,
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

class _MediaPicture extends StatelessWidget {
  const _MediaPicture(
    this.src,
    this.assets, {
    this.alt = '',
    this.height,
    this.width,
    this.failure,
  });
  final String src, alt;
  final _ReplyAssets? assets;
  final double? height, width;
  final Widget? failure;
  @override
  Widget build(BuildContext context) {
    final link = _mediaLink(src);
    final isSvg = src
        .split(RegExp('[?#]'))
        .first
        .toLowerCase()
        .endsWith('.svg');
    final key = (assets?.item.id, assets?.item.fileOrigin, src);
    Widget loading() => SizedBox(
      width: width ?? height,
      height: height ?? 104,
      child: const Center(child: WaitPulse()),
    );
    Widget error() =>
        failure ??
        Center(
          child: Text(
            alt.isEmpty ? context.tr('图片无法加载', 'Image unavailable') : alt,
            style: TextStyle(color: context.secondary),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
          ),
        );
    Widget render(Uint8List? bytes) {
      if (isSvg) {
        return bytes != null
            ? SvgPicture.memory(
                bytes,
                width: width,
                height: height,
                errorBuilder: (_, _, _) => error(),
              )
            : SvgPicture.network(
                link.toString(),
                width: width,
                height: height,
                errorBuilder: (_, _, _) => error(),
              );
      }
      return Image(
        image: bytes != null
            ? MemoryImage(bytes)
            : NetworkImage(link.toString()),
        fit: BoxFit.contain,
        semanticLabel: alt,
        width: width,
        height: height,
        frameBuilder: (_, child, frame, _) => frame == null
            ? loading()
            : ImageExtent(source: key, pending: false, child: child),
        errorBuilder: (_, _, _) => error(),
      );
    }

    if (link != null) return render(null);
    final file = assets?.file(src, image: true);
    if (file == null) return error();
    return FutureBuilder<Uint8List>(
      future: assets!.load(file),
      builder: (_, snapshot) => snapshot.hasError
          ? error()
          : snapshot.hasData
          ? render(snapshot.requireData)
          : loading(),
    );
  }
}

class _MediaViewer extends StatefulWidget {
  const _MediaViewer({
    required this.items,
    required this.assets,
    required this.initial,
  });
  final List<ReplyMedia> items;
  final _ReplyAssets? assets;
  final int initial;
  @override
  State<_MediaViewer> createState() => _MediaViewerState();
}

class _MediaViewerState extends State<_MediaViewer> {
  late int index = widget.initial;
  late final pages = PageController(initialPage: index);
  bool zoomed = false;
  @override
  void dispose() {
    pages.dispose();
    super.dispose();
  }

  Future<void> share() async {
    final src = widget.items[index].src;
    final uri = _mediaLink(src);
    final file = widget.assets?.file(src, image: true);
    final box = context.findRenderObject() as RenderBox;
    final origin = box.localToGlobal(Offset.zero) & box.size;
    try {
      if (uri != null) {
        await SharePlus.instance.share(
          ShareParams(uri: uri, sharePositionOrigin: origin),
        );
        return;
      }
      if (file == null) return;
      final bytes = await widget.assets!.load(file);
      if (!mounted || !widget.assets!.current) return;
      await SharePlus.instance.share(
        ShareParams(
          files: [XFile.fromData(bytes, mimeType: file.mime, name: file.name)],
          fileNameOverrides: [file.name],
          sharePositionOrigin: origin,
        ),
      );
    } catch (_) {
      if (mounted) hint(context, context.tr('文件无法分享', 'Could not share file'));
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    backgroundColor: context.paper,
    appBar: AppBar(
      title: Text(
        '${index + 1} / ${widget.items.length}',
        style: const TextStyle(fontSize: 15),
      ),
      actions: [
        IconButton(onPressed: share, icon: const Icon(CupertinoIcons.share)),
      ],
    ),
    body: PageView.builder(
      controller: pages,
      itemCount: widget.items.length,
      physics: zoomed ? const NeverScrollableScrollPhysics() : null,
      onPageChanged: (i) => setState(() => index = i),
      itemBuilder: (_, i) => _ZoomPicture(
        item: widget.items[i],
        assets: widget.assets,
        onZoom: (v) {
          if (i == index && zoomed != v) setState(() => zoomed = v);
        },
      ),
    ),
  );
}

class _ZoomPicture extends StatefulWidget {
  const _ZoomPicture({
    required this.item,
    required this.assets,
    required this.onZoom,
  });
  final ReplyMedia item;
  final _ReplyAssets? assets;
  final ValueChanged<bool> onZoom;
  @override
  State<_ZoomPicture> createState() => _ZoomPictureState();
}

class _ZoomPictureState extends State<_ZoomPicture> {
  final transform = TransformationController();
  @override
  void dispose() {
    transform.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => GestureDetector(
    onDoubleTapDown: (d) {
      final zoom = transform.value.getMaxScaleOnAxis() <= 1;
      transform.value = zoom
          ? (Matrix4.identity()
              ..translateByDouble(
                -d.localPosition.dx,
                -d.localPosition.dy,
                0,
                1,
              )
              ..scaleByDouble(2, 2, 1, 1))
          : Matrix4.identity();
      widget.onZoom(zoom);
    },
    onDoubleTap: () {},
    onVerticalDragEnd: (d) {
      if (transform.value.getMaxScaleOnAxis() <= 1 &&
          (d.primaryVelocity ?? 0) > 400) {
        Navigator.pop(context);
      }
    },
    child: InteractiveViewer(
      transformationController: transform,
      maxScale: 6,
      onInteractionEnd: (_) =>
          widget.onZoom(transform.value.getMaxScaleOnAxis() > 1.01),
      child: Center(
        child: _MediaPicture(
          widget.item.src,
          widget.assets,
          alt: widget.item.name,
        ),
      ),
    ),
  );
}
