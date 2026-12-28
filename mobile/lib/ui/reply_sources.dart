part of 'transcript.dart';

/// IDs are resolved against the Host's registry. Never treat an ID or the
/// assistant's description of a website as a URL.
class _Source {
  const _Source(
    this.label,
    this.title,
    this.snippet, {
    this.url,
    this.file,
    this.line,
    this.end,
    this.page,
  });
  final String label, title, snippet;
  final Uri? url;
  final ChatFile? file;
  final int? line, end, page;

  static _Source? web(Map<String, dynamic> annotation) {
    final uri = Uri.tryParse('${annotation['url'] ?? ''}');
    if (uri == null ||
        !const {'http', 'https'}.contains(uri.scheme) ||
        uri.host.isEmpty ||
        uri.userInfo.isNotEmpty) {
      return null;
    }
    final domain = uri.host.replaceFirst(RegExp(r'^www\.'), '');
    final site = switch (domain) {
      'apps.apple.com' => 'App Store',
      'developer.apple.com' => 'Apple Developer',
      _ => domain,
    };
    final title = '${annotation['title'] ?? ''}'.trim();
    return _Source(
      site,
      title.isEmpty ? uri.toString() : title,
      '${annotation['snippet'] ?? ''}'.replaceAll(RegExp(r'\s+'), ' ').trim(),
      url: uri,
    );
  }
}

class _SourceBuilder extends MarkdownElementBuilder {
  _SourceBuilder(this.assets);
  final _ReplyAssets assets;
  static final _reference = RegExp(r'【(cite|file):([^】]+)】');
  static final _locator = RegExp(r'#(?:L(\d+)(?:-L?(\d+))?|p(\d+))$');

  List<_Source> resolve(String raw) {
    final registry = <String, Map<String, dynamic>>{
      if (assets.item.streaming)
        for (final item in assets.data.messages)
          if (item.role == 'tool')
            for (final a in item.citations)
              if (a['id'] is String) a['id'] as String: a,
      for (final a in assets.item.citations)
        if (a['id'] is String) a['id'] as String: a,
    };
    final sources = <_Source>[];
    final seen = <String>{};
    for (final group in _reference.allMatches(raw)) {
      for (final token in group[2]!.split(RegExp('[,，]'))) {
        final key = token.trim();
        if (key.isEmpty || !seen.add('${group[1]}:$key')) continue;
        if (group[1] == 'cite') {
          final row = registry[key];
          if (row == null) continue;
          final source = _Source.web(row);
          if (source != null) sources.add(source);
        } else {
          final match = _locator.firstMatch(key);
          final path = match == null ? key : key.substring(0, match.start);
          final file = assets.file(path);
          if (file == null) continue;
          final line = int.tryParse(match?[1] ?? '');
          final end = int.tryParse(match?[2] ?? '');
          final page = int.tryParse(match?[3] ?? '');
          final location = line != null
              ? 'L$line${end == null ? '' : '–$end'}'
              : page == null
              ? ''
              : 'p$page';
          sources.add(
            _Source(
              file.name,
              path,
              location,
              file: file,
              line: line,
              end: end,
              page: page,
            ),
          );
        }
      }
    }
    return sources;
  }

  @override
  Widget visitElementAfterWithContext(
    BuildContext context,
    md.Element element,
    TextStyle? preferredStyle,
    TextStyle? parentStyle,
  ) {
    final sources = resolve(element.attributes['raw']!);
    if (sources.isEmpty) return const SizedBox.shrink();
    final first = sources.first;
    final label = sources.length == 1
        ? first.label
        : '${first.label} +${sources.length - 1}';
    // Embed the capsule inside the last text line, including list paragraphs.
    return Text.rich(
      TextSpan(
        children: [
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: Padding(
              padding: const EdgeInsetsDirectional.only(start: 5, end: 2),
              child: Tap(
                label: label,
                onTap: () => _showSources(context, sources, assets),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: context.ink.withValues(
                      alpha: context.dark ? .115 : .055,
                    ),
                    borderRadius: BorderRadius.circular(18),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 4,
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        _SourceIcon(first, 12),
                        const SizedBox(width: 4),
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            maxWidth: MediaQuery.sizeOf(context).width * .34,
                          ),
                          child: Text(
                            first.label,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 10.5,
                              height: 1.25,
                              fontWeight: FontWeight.w500,
                              color: context.secondary,
                            ),
                          ),
                        ),
                        if (sources.length > 1)
                          Text(
                            ' +${sources.length - 1}',
                            style: TextStyle(
                              color: context.secondary,
                              fontSize: 10.5,
                              height: 1.25,
                            ),
                          ),
                      ],
                    ),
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

class _SourceIcon extends StatelessWidget {
  const _SourceIcon(this.source, this.side);
  final _Source source;
  final double side;
  @override
  Widget build(BuildContext context) {
    final url = source.url;
    if (url == null) {
      return WebIcon(CupertinoIcons.doc, size: side, color: context.secondary);
    }
    final fallback = ColoredBox(
      color: context.wash,
      child: Center(
        child: Text(
          source.label.characters.first.toUpperCase(),
          textScaler: TextScaler.noScaling,
          style: TextStyle(
            color: context.secondary,
            fontSize: side * .66,
            height: 1,
            fontWeight: FontWeight.w600,
          ),
        ),
      ),
    );
    return ClipOval(
      child: SizedBox.square(
        dimension: side,
        child: Image.network(
          Uri(scheme: 'https', host: url.host, path: '/favicon.ico').toString(),
          cacheWidth: 60,
          fit: BoxFit.contain,
          excludeFromSemantics: true,
          frameBuilder: (_, child, frame, _) =>
              frame == null ? fallback : child,
          errorBuilder: (_, _, _) => fallback,
        ),
      ),
    );
  }
}

Future<void> _showSources(
  BuildContext context,
  List<_Source> sources,
  _ReplyAssets assets,
) async {
  final picked = await showPhoneSheet<_Source>(
    context: context,
    builder: (ctx) => PhoneSheetList(
      builder: (context, controller) => CustomScrollView(
        controller: controller,
        slivers: [
          SliverPersistentHeader(
            pinned: true,
            delegate: _SourceHeader(sources.length, context.dark),
          ),
          SliverSafeArea(
            top: false,
            sliver: SliverPadding(
              padding: const EdgeInsets.symmetric(horizontal: 23),
              sliver: SliverList.builder(
                itemCount: sources.length,
                itemBuilder: (context, i) {
                  final source = sources[i];
                  return Tap(
                    scale: .985,
                    onTap: () => Navigator.pop(context, source),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (i > 0) Divider(height: 1, color: context.wash),
                        Padding(
                          padding: EdgeInsets.only(
                            top: i == 0 ? 4 : 12,
                            bottom: 17,
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Row(
                                children: [
                                  _SourceIcon(source, 15),
                                  const SizedBox(width: 5),
                                  Expanded(
                                    child: Text(
                                      source.label,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        fontSize: 12,
                                        color: context.secondary,
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                              const SizedBox(height: 7),
                              Text(
                                source.title,
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: 15,
                                  fontWeight: FontWeight.w600,
                                  color: context.ink,
                                  height: 1.32,
                                ),
                              ),
                              if (source.snippet.isNotEmpty) ...[
                                const SizedBox(height: 6),
                                Text(
                                  source.snippet,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 14,
                                    color: context.secondary,
                                    height: 1.42,
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                      ],
                    ),
                  );
                },
              ),
            ),
          ),
        ],
      ),
    ),
  );
  if (picked == null || !context.mounted || !assets.current) return;
  if (picked.url != null) {
    await _openWeb(context, picked.url!);
  } else if (picked.file != null) {
    await assets.preview(context, picked.file!, source: picked);
  }
}

class _SourceHeader extends SliverPersistentHeaderDelegate {
  _SourceHeader(this.count, this.dark);
  final int count;
  final bool dark;
  @override
  double get minExtent => PhoneSheetHeader.height;
  @override
  double get maxExtent => PhoneSheetHeader.height;
  @override
  bool shouldRebuild(_SourceHeader old) =>
      count != old.count || dark != old.dark;
  @override
  Widget build(
    BuildContext context,
    double shrinkOffset,
    bool overlapsContent,
  ) => PhoneSheetHeader(
    context.tr('$count 个源', count == 1 ? '1 source' : '$count sources'),
  );
}
