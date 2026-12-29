part of 'transcript.dart';

/// Mounted by _Detail only while the step is open (including its exit).
/// A new snapshot can replace the pending call under the same row identity.
class _ToolOutput extends StatefulWidget {
  const _ToolOutput(this.item, this.fileTile);
  final ChatItem item;
  final Widget Function(ChatFile file) fileTile;

  @override
  State<_ToolOutput> createState() => _ToolOutputState();
}

class _ToolOutputState extends State<_ToolOutput> {
  ToolReport? _report;
  bool? _chinese;
  bool _jsonOpen = false;
  String? _formattedJson;
  int _digits = 1;

  @override
  void didUpdateWidget(_ToolOutput oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.item, oldWidget.item)) {
      _report = null;
      if (widget.item.id != oldWidget.item.id) _jsonOpen = false;
    }
  }

  ToolReport _resolve(bool zh) {
    if (_report != null && _chinese == zh) return _report!;
    _chinese = zh;
    _formattedJson = null;
    final item = widget.item;
    final detail = item.tool;
    final report = detail?.format?.call(zh) ?? ToolReport();
    // Older local items may only carry the preformatted text.
    if (detail?.format == null) {
      final target = detail?.target ?? '';
      if (target.isNotEmpty && target != item.label) {
        report.parameters.add(ToolText(target, style: ToolStyle.secondary));
      }
      final output = detail?.output.isNotEmpty == true
          ? detail!.output
          : item.text;
      if (output.isNotEmpty && output != target) {
        report.results.add(ToolText(output));
      }
    }
    _digits = 1;
    for (final l in report.results.whereType<ToolLine>()) {
      if (l.number != null) {
        _digits = math.max(_digits, l.number.toString().length);
      }
    }
    return _report = report;
  }

  @override
  Widget build(BuildContext context) {
    final report = _resolve(context.zh);
    final params = report.parameters;
    final results = report.results;
    final files = widget.item.files;
    final hasMedia = files.isNotEmpty;
    final height = MediaQuery.sizeOf(context).height;
    return Padding(
      key: ValueKey('tool-output:${widget.item.id}'),
      padding: const EdgeInsets.only(top: 2, bottom: 11),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final p in params)
            Padding(
              padding: const EdgeInsets.only(bottom: 4),
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: math.min(height * .26, 150),
                ),
                child: SingleChildScrollView(
                  primary: false,
                  child: _part(context, p, parameter: true),
                ),
              ),
            ),
          if (params.isNotEmpty && (results.isNotEmpty || hasMedia))
            Divider(height: 16, thickness: .5, color: context.wash),
          if (results.isNotEmpty || hasMedia)
            ConstrainedBox(
              constraints: BoxConstraints(maxHeight: height * .4),
              child: ListView.builder(
                key: ValueKey('tool-results:${widget.item.id}'),
                shrinkWrap: true,
                primary: false,
                padding: EdgeInsets.zero,
                itemCount: results.length + (hasMedia ? 1 : 0),
                itemBuilder: (context, i) {
                  if (i == results.length) {
                    return Padding(
                      padding: EdgeInsets.only(top: i == 0 ? 0 : 8),
                      child: Wrap(
                        spacing: 6,
                        runSpacing: 6,
                        children: files.map(widget.fileTile).toList(),
                      ),
                    );
                  }
                  final part = results[i];
                  final gap = i == 0 || part is ToolLine || part is ToolCopy
                      ? 0.0
                      : part is ToolLink ||
                            part is ToolText && part.style == ToolStyle.heading
                      ? 13.0
                      : 6.0;
                  return Padding(
                    padding: EdgeInsets.only(top: gap),
                    child: _part(context, part),
                  );
                },
              ),
            ),
        ],
      ),
    );
  }

  Widget _part(BuildContext context, ToolPart part, {bool parameter = false}) {
    switch (part) {
      case ToolStats():
        return Wrap(
          spacing: 14,
          runSpacing: 3,
          children: [
            for (final v in part.values)
              Text(
                v,
                style: TextStyle(
                  fontSize: 13,
                  height: 1.45,
                  color: context.secondary,
                ),
              ),
          ],
        );
      case ToolTask():
        return Semantics(
          checked: part.done,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 3, right: 9),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: part.done ? context.ink : null,
                    border: Border.all(
                      color: part.done ? context.ink : context.secondary,
                      width: 1.3,
                    ),
                    borderRadius: BorderRadius.circular(4),
                  ),
                  child: SizedBox.square(
                    dimension: 15,
                    child: part.done
                        ? WebIcon.named('check', size: 12, color: context.paper)
                        : null,
                  ),
                ),
              ),
              Expanded(
                child: Text(
                  part.title,
                  style: TextStyle(
                    fontSize: 14,
                    height: 1.5,
                    color: part.done ? context.secondary : context.ink,
                    decoration: part.done ? TextDecoration.lineThrough : null,
                    decorationColor: context.secondary,
                  ),
                ),
              ),
            ],
          ),
        );
      case ToolLine():
        return _line(context, part);
      case ToolCopy():
        return _copyHeader(context, part.label, part.text);
      case ToolLink():
        return _searchHit(context, part);
      case ToolJson():
        return _json(context, part.value);
      case ToolText():
        final mono = part.style == ToolStyle.code;
        final heading = part.style == ToolStyle.heading;
        final copy = mono || part.text.length > 128 || part.text.contains('\n');
        final color = switch (part.style) {
          ToolStyle.error => context.danger,
          ToolStyle.secondary => context.secondary,
          _ => context.ink,
        };
        final style = TextStyle(
          fontSize: mono
              ? 13
              : heading
              ? 15
              : parameter
              ? 13.5
              : 14,
          height: 1.48,
          color: color,
          fontFamily: mono ? 'monospace' : null,
          fontWeight: heading ? FontWeight.w600 : null,
        );
        Widget content = part.style == ToolStyle.markdown
            ? RichReply.markdown(part.text)
            : SelectableText(part.text, style: style);
        if (mono && part.text.contains('\n')) {
          content = SingleChildScrollView(
            primary: false,
            scrollDirection: Axis.horizontal,
            child: SelectionArea(child: Text(part.text, style: style)),
          );
        }
        if (copy) {
          final label = part.label.isEmpty
              ? context.tr('内容', 'Content')
              : part.label;
          if (mono && !part.text.contains('\n') && part.text.length < 72) {
            return Row(
              children: [
                Expanded(child: content),
                _copyButton(context, label, part.text),
              ],
            );
          }
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [_copyHeader(context, label, part.text), content],
          );
        }
        if (part.label.isEmpty) return content;
        return SelectableText.rich(
          TextSpan(
            style: style,
            children: [
              TextSpan(
                text: '${part.label}  ',
                style: TextStyle(fontSize: 13, color: context.secondary),
              ),
              TextSpan(
                text: part.text,
                style: TextStyle(color: parameter ? context.ink : color),
              ),
            ],
          ),
        );
    }
  }

  Widget _copyButton(BuildContext context, String label, String value) => Tap(
    key: ValueKey('copy-tool:$label'),
    size: 44,
    label: context.tr('复制$label', 'Copy $label'),
    onTap: () => copyText(context, value),
    child: WebIcon(
      CupertinoIcons.doc_on_doc,
      size: 17,
      color: context.secondary,
    ),
  );

  Widget _copyHeader(BuildContext context, String label, String value) => Row(
    children: [
      Expanded(
        child: Text(
          label,
          style: TextStyle(
            fontSize: 13,
            height: 1.45,
            color: context.secondary,
          ),
        ),
      ),
      _copyButton(context, label, value),
    ],
  );

  Widget _line(BuildContext context, ToolLine l) {
    final diff = switch (l.marker) {
      '+' => context.diffColors(added: true),
      '-' => context.diffColors(added: false),
      _ => null,
    };
    final color = diff?.foreground ?? (l.hit ? context.bubbleInk : context.ink);
    final mono = TextStyle(
      fontSize: 13,
      height: 1.5,
      fontFamily: 'monospace',
      color: color,
    );
    final gutter =
        MediaQuery.textScalerOf(context).scale(12) * .68 * _digits + 6;
    return ColoredBox(
      color:
          diff?.background ??
          (l.hit ? color.withValues(alpha: .09) : Colors.transparent),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (l.number != null)
            SizedBox(
              width: gutter,
              child: Text(
                l.number.toString(),
                textAlign: TextAlign.end,
                style: mono.copyWith(
                  fontSize: 12,
                  height: 1.625,
                  color: l.hit ? color : context.secondary,
                ),
              ),
            ),
          if (l.marker.isNotEmpty)
            SizedBox(
              width: MediaQuery.textScalerOf(context).scale(18),
              child: Text(l.marker, textAlign: TextAlign.center, style: mono),
            )
          else if (l.number != null)
            const SizedBox(width: 10),
          Expanded(child: Text(l.text, style: mono)),
        ],
      ),
    );
  }

  Widget _json(BuildContext context, Object value) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Semantics(
        expanded: _jsonOpen,
        child: Tap(
          key: const ValueKey('tool-json-toggle'),
          scale: .99,
          onTap: () => setState(() => _jsonOpen = !_jsonOpen),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 44),
            child: Row(
              children: [
                Flexible(
                  child: Text(
                    context.tr('结构化结果', 'Structured result'),
                    style: TextStyle(fontSize: 14, color: context.secondary),
                  ),
                ),
                const SizedBox(width: 5),
                AnimatedRotation(
                  duration: context.motion(quick),
                  turns: _jsonOpen ? 0 : -.25,
                  child: WebIcon.named(
                    'chevron-down',
                    size: 14,
                    color: context.secondary,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
      if (context.still)
        _jsonContent(context, value)
      else
        AnimatedSize(
          duration: quick,
          alignment: Alignment.topLeft,
          curve: Curves.easeOutCubic,
          child: _jsonContent(context, value),
        ),
    ],
  );

  Widget _jsonContent(BuildContext context, Object value) {
    if (!_jsonOpen) return const SizedBox.shrink();
    final text = _formattedJson ??= const JsonEncoder.withIndent(
      '  ',
    ).convert(value);
    return _part(context, ToolText(text, label: 'JSON', style: ToolStyle.code));
  }

  Widget _searchHit(BuildContext context, ToolLink link) {
    final host = link.url.host.replaceFirst(RegExp(r'^www\.'), '');
    final source = _Source(host, link.title, link.snippet, url: link.url);
    return Tap(
      scale: .99,
      onTap: () => _openWeb(context, link.url),
      onHold: () => copyText(context, link.url.toString()),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              _SourceIcon(source, 15),
              const SizedBox(width: 5),
              Expanded(
                child: Text(
                  host,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 12, color: context.secondary),
                ),
              ),
              if (link.date.isNotEmpty)
                Flexible(
                  child: Text(
                    link.date,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 12, color: context.secondary),
                  ),
                ),
            ],
          ),
          const SizedBox(height: 5),
          Text(
            link.title,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: 15,
              height: 1.32,
              fontWeight: FontWeight.w600,
              color: context.ink,
            ),
          ),
          if (link.snippet.isNotEmpty) ...[
            const SizedBox(height: 5),
            Text(
              link.snippet,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 14,
                height: 1.42,
                color: context.secondary,
              ),
            ),
          ],
        ],
      ),
    );
  }
}
