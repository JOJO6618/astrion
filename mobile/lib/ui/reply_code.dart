part of 'transcript.dart';

/// Build from the Markdown parser's pre node. Inline code and literal fences
/// inside a longer code fence must never acquire their own copy buttons.
class _CodeBuilder extends MarkdownElementBuilder {
  _CodeBuilder(this.live);
  final bool live;

  @override
  Widget visitElementAfterWithContext(
    BuildContext context,
    md.Element element,
    TextStyle? preferredStyle,
    TextStyle? parentStyle,
  ) {
    final node = element.children?.whereType<md.Element>().firstOrNull;
    final language = (node?.attributes['class'] ?? '').replaceFirst(
      RegExp(r'^language-'),
      '',
    );
    // Markdown adds a single newline at the end of a code block. Preserve
    // indentation, trailing spaces, deliberately blank lines and literal HTML.
    final code = element.textContent.replaceFirst(RegExp(r'\n$'), '');
    return _CodeBlock(code: code, language: language, live: live);
  }
}

class _CodeBlock extends StatelessWidget {
  const _CodeBlock({
    required this.code,
    required this.language,
    required this.live,
  });
  final String code, language;
  final bool live;

  @override
  Widget build(BuildContext context) {
    final style = TextStyle(
      fontFamily: 'monospace',
      fontSize: 14,
      height: 1.45,
      color: context.ink,
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            const SizedBox(width: 13),
            Expanded(
              child: Text(
                language,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(fontSize: 13, color: context.secondary),
              ),
            ),
            Tap(
              key: const ValueKey('copy-code'),
              label: context.tr('复制代码', 'Copy code'),
              size: 44,
              onTap: code.isEmpty ? null : () => copyText(context, code),
              child: WebIcon(
                CupertinoIcons.doc_on_doc,
                size: 17,
                color: context.secondary,
              ),
            ),
          ],
        ),
        SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          primary: false,
          padding: const EdgeInsets.fromLTRB(13, 0, 13, 13),
          child: live && !context.still
              ? _IncomingText(code, style)
              : Text(code, style: style),
        ),
      ],
    );
  }
}
