enum MediaKind { image, video, audio }

class ReplyMedia {
  const ReplyMedia(this.kind, this.src, this.name, this.poster);
  final MediaKind kind;
  final String src, name, poster;

  static final _root = RegExp(
    r'''^<show[_-]media\b((?:[^>"']|"[^"]*"|'[^']*')*?)\s*(/)?>''',
    caseSensitive: false,
  );
  static final _child = RegExp(
    r'''\s*<(image|video|audio)\b((?:[^>"']|"[^"]*"|'[^']*')*?)/\s*>''',
    caseSensitive: false,
  );
  static final _attr = RegExp(
    r'''\s+([a-z]+)\s*=\s*(?:"([^"]*)"|'([^']*)')''',
    caseSensitive: false,
  );
  static const _invalid = FormatException('invalid');

  static Map<String, String> _fields(String text) {
    final fields = <String, String>{};
    var pos = 0;
    final end = text.trimRight().length;
    while (pos < end) {
      final match = _attr.matchAsPrefix(text, pos);
      if (match == null) throw _invalid;
      final key = match[1]!.toLowerCase();
      if (fields.containsKey(key)) throw _invalid;
      fields[key] = (match[2] ?? match[3]!)
          .replaceAll('&quot;', '"')
          .replaceAll('&apos;', "'")
          .replaceAll('&lt;', '<')
          .replaceAll('&gt;', '>')
          .replaceAll('&amp;', '&');
      pos = match.end;
    }
    return fields;
  }

  static ReplyMedia _item(Map<String, String> data, [String? tag]) {
    final src = (data['src'] ?? '').trim();
    if (src.isEmpty || src.startsWith('//') || src.codeUnits.any((c) => c < 32)) {
      throw _invalid;
    }
    final ext = src.split(RegExp('[?#]')).first.toLowerCase();
    final known = RegExp(r'\.(mp4|m4v|mov|webm|mkv|ogv)$').hasMatch(ext)
        ? 'video'
        : RegExp(r'\.(mp3|m4a|wav|flac|ogg|oga|aac|opus|weba)$').hasMatch(ext)
        ? 'audio'
        : RegExp(
            r'\.(png|jpe?g|webp|svg|gif|avif|bmp|apng|heic|heif)$',
          ).hasMatch(ext)
        ? 'image'
        : null;
    final type = data['type']?.toLowerCase();
    final name = tag?.toLowerCase() ?? type ?? known ?? 'image';
    final kind = MediaKind.values.asNameMap()[name];
    if (kind == null ||
        (known != null && known != name) ||
        (type != null && type != name)) {
      throw _invalid;
    }
    return ReplyMedia(
      kind,
      src,
      data['title'] ?? data['alt'] ?? '',
      data['poster']?.trim() ?? '',
    );
  }

  static List<ReplyMedia> parse(String text) {
    final root = _root.firstMatch(text);
    if (root == null) throw _invalid;
    final header = _fields(root[1]!);
    var body = text.substring(root.end);
    if (root[2] == null) {
      final close = RegExp(
        r'</show[_-]media\s*>$',
        caseSensitive: false,
      ).firstMatch(body);
      if (close == null) throw _invalid;
      body = body.substring(0, close.start).trim();
    }
    if (body.isEmpty) return [_item(header)];
    if (header.containsKey('src') || root[2] != null) throw _invalid;
    final items = <ReplyMedia>[];
    var pos = 0;
    while (pos < body.length) {
      final match = _child.matchAsPrefix(body, pos);
      if (match == null) throw _invalid;
      items.add(_item(_fields(match[2]!), match[1]));
      if (items.last.kind != items.first.kind) {
        throw const FormatException('mixed');
      }
      pos = match.end;
    }
    return items;
  }
}
