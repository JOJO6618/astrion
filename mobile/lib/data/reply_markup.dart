import 'package:markdown/markdown.dart' as md;

/// Only assistant prose is scanned. In particular, examples in backticks or
/// fenced code remain part of the Markdown document.
class ReplyPart {
  const ReplyPart(
    this.kind,
    this.body, {
    this.attrs = const {},
    this.closed = true,
  });
  final String kind, body;
  final Map<String, String> attrs;
  final bool closed;
  bool get scripted => attrs['js'] == 'on';
  double get ratio => switch (attrs['ratio']) {
    '16:9' => 16 / 9,
    '9:16' => 9 / 16,
    '4:3' => 4 / 3,
    '3:4' => 3 / 4,
    _ => 1,
  };
}

final _tokens = RegExp(
  r'^ {0,3}(`{3,}|~{3,})[^\n]*|`+|<show[_-](image|file|ui|html|media)(?=[\s/>]|$)',
  caseSensitive: false,
  multiLine: true,
);
final _attr = RegExp(r'''([\w-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))''');
const _openers = [
  '<show_image',
  '<show_media',
  '<show_file',
  '<show_ui',
  '<show_html',
  '【cite:',
  '【file:',
];

int _tagEnd(String text, int offset) {
  int? quote;
  for (var i = offset; i < text.length; i++) {
    final c = text.codeUnitAt(i);
    if (c == quote) {
      quote = null;
    } else if (quote == null) {
      if (c == 62) return i;
      if (c == 34 || c == 39) quote = c;
    }
  }
  return -1;
}

List<ReplyPart> replyParts(String text, {required bool streaming}) {
  final output = <ReplyPart>[];
  var start = 0, consumed = 0;
  String? fence;
  var ticks = 0;
  void prose(int end) {
    final body = text.substring(start, end);
    if (body.trim().isNotEmpty) output.add(ReplyPart('markdown', body));
  }

  for (final token in _tokens.allMatches(text)) {
    if (token.start < consumed) continue;
    final marker = token[1];
    if (marker != null) {
      if (fence == null) {
        fence = marker;
        ticks = 0;
      } else if (marker.startsWith(fence) && token[0]!.trim() == marker) {
        fence = null;
      }
      continue;
    }
    if (fence != null || (token.start > 0 && text[token.start - 1] == r'\')) {
      continue;
    }
    if (token[2] == null) {
      if (ticks == 0) {
        ticks = token[0]!.length;
      } else if (ticks == token[0]!.length) {
        ticks = 0;
      }
      continue;
    }
    if (ticks != 0) continue;
    final tag = token[2]!.toLowerCase();
    final end = _tagEnd(text, token.end);
    if (end < 0) {
      if (streaming) {
        prose(token.start);
        return output;
      }
      break;
    }
    final header = text.substring(token.end, end).trimRight();
    final attrs = <String, String>{
      for (final m in _attr.allMatches(header))
        m[1]!.toLowerCase(): (m[2] ?? m[3] ?? m[4] ?? '')
            .replaceAll('&amp;', '&')
            .replaceAll('&quot;', '"'),
    };
    final card = tag == 'ui' || tag == 'html';
    final close = header.endsWith('/')
        ? null
        : RegExp(
            '</show[_-]$tag\\s*>',
            caseSensitive: false,
          ).firstMatch(text.substring(end + 1));
    if (tag == 'media') {
      prose(token.start);
      final complete = header.endsWith('/') || close != null;
      if (!complete && streaming) return output;
      consumed = !complete ? text.length : end + 1 + (close?.end ?? 0);
      output.add(
        ReplyPart(tag, text.substring(token.start, consumed), closed: complete),
      );
      start = consumed;
      continue;
    }
    if (card && close == null && !streaming) continue;
    prose(token.start);
    final body = card
        ? text.substring(
            end + 1,
            close == null ? text.length : end + 1 + close.start,
          )
        : '';
    output.add(
      ReplyPart(tag, body, attrs: attrs, closed: !card || close != null),
    );
    consumed = end + 1;
    if (close != null &&
        (card ||
            close.start == 0 ||
            text.substring(consumed, consumed + close.start).trim().isEmpty)) {
      consumed += close.end;
    } else if (card) {
      consumed = text.length;
    }
    start = consumed;
  }
  var end = text.length;
  if (streaming && fence == null && ticks == 0) {
    final mark = text.lastIndexOf(RegExp('[<【]'));
    if (mark >= start) {
      final suffix = text.substring(mark).toLowerCase().replaceFirst('-', '_');
      if (_openers.any((tag) => tag.startsWith(suffix)) ||
          RegExp(r'^【(?:cite|file):[^】\n]*$').hasMatch(suffix)) {
        end = mark;
      }
    }
  }
  prose(end);
  return output;
}

class ReplyInlineSyntax extends md.InlineSyntax {
  ReplyInlineSyntax()
    : super(
        // A price must not borrow a closing dollar sign from inline code.
        r'(?:【(?:cite|file):[^】\n]+】)+|\$\$[\s\S]+?\$\$|'
        r'(?<![\\$])\$(?![\s$])(?:\\.|[^$`\n\\])+?(?<!\s)\$(?![\d$])',
      );
  @override
  bool onMatch(md.InlineParser parser, Match match) {
    final raw = match[0]!;
    final reference = raw.startsWith('【');
    final element = md.Element.empty(
      reference ? 'astrion-ref' : 'astrion-math',
    );
    element.attributes['raw'] = raw;
    parser.addNode(element);
    return true;
  }
}
