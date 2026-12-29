part of 'transcript.dart';

Future<void> _shareDownload(
  BuildContext context,
  File file,
  String mime,
) async {
  final size = MediaQuery.sizeOf(context);
  try {
    await SharePlus.instance.share(
      ShareParams(
        files: [XFile(file.path, mimeType: mime)],
        sharePositionOrigin: Rect.fromCenter(
          center: size.center(Offset.zero),
          width: 1,
          height: 1,
        ),
      ),
    );
  } catch (_) {
    if (context.mounted)
      hint(context, context.tr('文件无法分享', 'Could not share file'));
  }
}

Future<void> _openWeb(BuildContext context, Uri uri) async {
  if (!const {'https', 'http'}.contains(uri.scheme) ||
      uri.host.isEmpty ||
      uri.userInfo.isNotEmpty) {
    return;
  }
  try {
    if (await launchUrl(uri, mode: LaunchMode.externalApplication)) return;
  } catch (_) {
    // Keep the tap failure local to this message.
  }
  if (context.mounted) hint(context, context.tr('无法打开链接', 'Link unavailable'));
}

/// Resolve once, with the identity of the message which produced the link.
/// Paths are sent only to the bound Host, never opened on the phone's disk.
class _ReplyAssets {
  _ReplyAssets(this.data, this.item, this.load)
    : owner = data.modelOwner,
      workspace = data.workspaceId,
      lane = data.lane,
      conversation = data.conversationId;
  final Conversations data;
  final ChatItem item;
  final Object owner;
  final String? workspace, conversation;
  final Lane lane;
  final Future<Uint8List> Function(ChatFile file) load;
  bool get current =>
      identical(owner, data.modelOwner) && conversation == data.conversationId;

  ChatFile? file(String raw, {bool image = false, MediaKind? media}) {
    var path = raw.trim();
    if (path.isEmpty || !current || data.cached || data.offline) return null;
    if (lane == Lane.chat &&
        (image || media != null) &&
        RegExp('^sha256:[a-f0-9]{64}\$').hasMatch(path)) {
      return ChatFile(
        name: media?.name ?? 'image',
        mime: switch (media) {
          MediaKind.video => 'video/mp4',
          MediaKind.audio => 'audio/mpeg',
          _ => 'image/jpeg',
        },
        url: '/api/chat/media/${Uri.encodeComponent(path)}',
      );
    }
    if (lane != Lane.agent || workspace == null || conversation == null) {
      return null;
    }
    path = path
        .replaceFirst(RegExp(r'^download:///*', caseSensitive: false), '')
        .replaceFirst(RegExp(r'^\./'), '');
    if (path.isEmpty ||
        path.startsWith('//') ||
        path.contains('\u0000') ||
        RegExp(r'^[a-zA-Z][a-zA-Z\d+.-]*://').hasMatch(path)) {
      return null;
    }
    final name = path.split(RegExp(r'[/\\]')).last;
    if (name.isEmpty) return null;
    final mime =
        lookupMimeType(name) ??
        (image ? 'image/jpeg' : 'application/octet-stream');
    final origin = item.fileOrigin;
    if (origin != null &&
        origin.isNotEmpty &&
        !RegExp(
          r'^(?:/|[A-Za-z]:|\\|@worktree/|\.astrion/(?:user_upload|conversation_assets|worktrees)/)',
        ).hasMatch(path)) {
      path = '$origin/$path';
    }
    final url = Uri(
      path: '/api/file/content',
      queryParameters: {'path': path, 'conversation_id': conversation!},
    );
    return ChatFile(
      name: name,
      mime: mime,
      url: url.toString(),
      workspaceId: workspace,
    );
  }

  // Markdown supplies URI-encoded destinations. Raw show_image and show_file
  // attributes already name real files and must keep literal percent signs.
  String _markdownPath(String raw) {
    try {
      return Uri.decodeFull(raw);
    } on FormatException {
      return '';
    }
  }

  Widget markdownImage(BuildContext context, Uri uri, String? alt) {
    final raw = uri.toString();
    final network = const {'http', 'https'}.contains(uri.scheme);
    return image(context, network ? raw : _markdownPath(raw), alt);
  }

  Future<void> link(BuildContext context, String raw) async {
    final uri = Uri.tryParse(raw);
    if (uri != null && const {'http', 'https'}.contains(uri.scheme)) {
      return _openWeb(context, uri);
    }
    final path = _markdownPath(raw);
    final target = file(path);
    if (target == null || path.startsWith('#')) {
      hint(context, context.tr('无法打开此链接', 'Link unavailable'));
      return;
    }
    await preview(context, target);
  }

  Future<void> preview(
    BuildContext context,
    ChatFile file, {
    _Source? source,
  }) async {
    if (!current) return;
    try {
      if (file.image) {
        final bytes = await load(file);
        if (context.mounted && current)
          openFile(context, bytes, file.name, file.mime);
        return;
      }
      await data.withAttachmentFile(file, (saved) async {
        final input = await saved.open();
        late Uint8List header;
        late int size;
        try {
          header = await input.read(1024);
          size = await input.length();
        } finally {
          await input.close();
        }
        if (!context.mounted || !current) return;
        final type =
            lookupMimeType(file.name, headerBytes: header) ?? file.mime;
        final pdf = type == 'application/pdf';
        if (!pdf &&
            (header.contains(0) || size > 4 * 1024 * 1024 || file.video)) {
          await _shareDownload(context, saved, type);
          return;
        }
        final text = pdf
            ? ''
            : utf8.decode(await saved.readAsBytes(), allowMalformed: true);
        if (!context.mounted || !current) return;
        final lines = const LineSplitter().convert(text);
        final from = ((source?.line ?? 1) - 1).clamp(0, lines.length);
        final until = (source?.end ?? source?.line ?? lines.length).clamp(
          from,
          lines.length,
        );
        final route = MaterialPageRoute<void>(
          builder: (ctx) => Scaffold(
            appBar: AppBar(
              title: Text(file.name, style: const TextStyle(fontSize: 16)),
              actions: [
                Tap(
                  label: ctx.tr('分享', 'Share'),
                  size: 44,
                  onTap: () => _shareDownload(ctx, saved, type),
                  child: const WebIcon(CupertinoIcons.share),
                ),
              ],
            ),
            body: SafeArea(
              child: pdf
                  ? DocumentView(path: saved.path, page: source?.page ?? 1)
                  : type == 'text/html' && source?.line == null
                  ? ReplyCanvas(
                      part: ReplyPart('html', text, attrs: const {'js': 'on'}),
                      fullscreen: true,
                    )
                  : SingleChildScrollView(
                      padding: const EdgeInsets.all(20),
                      child: SelectableText(
                        lines.sublist(from, until).join('\n'),
                        style: TextStyle(
                          fontSize: 14,
                          height: 1.55,
                          color: ctx.ink,
                          fontFamily: 'monospace',
                        ),
                      ),
                    ),
            ),
          ),
        );
        await Navigator.of(context).push(route);
        // Platform PDF views may still draw during the closing animation.
        await route.completed;
      });
    } catch (error) {
      if (context.mounted && current) {
        hint(context, context.tr('文件无法打开', 'Could not open file'));
      }
    }
  }

  Widget card(BuildContext context, String path) {
    final target = file(path);
    if (target?.image == true) return image(context, path, target!.name);
    return Tap(
      onTap: target == null ? null : () => preview(context, target),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 12),
        child: Row(
          children: [
            const WebIcon(CupertinoIcons.doc, size: 23),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                target?.name ?? context.tr('文件不可用', 'File unavailable'),
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            if (target != null)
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

  Widget image(BuildContext context, String path, String? alt) {
    final url = Uri.tryParse(path);
    final web =
        url != null &&
        const {'https', 'http'}.contains(url.scheme) &&
        url.host.isNotEmpty &&
        url.userInfo.isEmpty;
    final caption = alt?.isNotEmpty == true ? alt! : context.tr('图片', 'Image');
    final source = (item.id, item.fileOrigin, path);
    Widget loading() => ImageExtent(
      source: source,
      pending: true,
      child: const Center(child: WaitPulse()),
    );
    Widget failure() =>
        Text(caption, style: TextStyle(color: context.secondary));
    Widget inlineFailure() =>
        ImageExtent(source: source, pending: false, child: failure());
    Widget frame(ImageProvider provider, {ChatFile? file, Uint8List? bytes}) =>
        GestureDetector(
          onTap: () {
            if (file != null && bytes != null) {
              openFile(context, bytes, file.name, file.mime);
              return;
            }
            Navigator.push(
              context,
              MaterialPageRoute<void>(
                builder: (ctx) => Scaffold(
                  backgroundColor: ctx.paper,
                  appBar: AppBar(),
                  body: Center(
                    child: InteractiveViewer(
                      maxScale: 6,
                      child: Image(
                        image: provider,
                        fit: BoxFit.contain,
                        errorBuilder: (_, _, _) => failure(),
                      ),
                    ),
                  ),
                ),
              ),
            );
          },
          child: ClipRRect(
            borderRadius: BorderRadius.circular(15),
            child: Image(
              image: provider,
              semanticLabel: caption,
              fit: BoxFit.contain,
              frameBuilder: (_, child, index, _) => index == null
                  ? loading()
                  : ImageExtent(source: source, pending: false, child: child),
              errorBuilder: (_, _, _) => inlineFailure(),
            ),
          ),
        );
    if (web) return ReadingBlock(child: frame(NetworkImage(url.toString())));
    final target = file(path, image: true);
    return ReadingBlock(
      child: target == null
          ? failure()
          : FutureBuilder<Uint8List>(
              future: load(target),
              builder: (context, state) {
                if (state.hasError) return inlineFailure();
                if (!state.hasData) return loading();
                return frame(
                  MemoryImage(state.requireData),
                  file: target,
                  bytes: state.requireData,
                );
              },
            ),
    );
  }
}
