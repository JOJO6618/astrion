part of 'transcript.dart';

double _processGap(String previous, String role) {
  const compact = {'thinking', 'toolGroup', 'tool', 'notice'};
  return compact.contains(previous) && compact.contains(role) ? 0 : 10;
}

/// Work and tool disclosures live inside the message list, with a common
/// reading anchor. No offstage tool output is constructed while collapsed.
class _Detail extends StatefulWidget {
  const _Detail(
    this.item, {
    required this.nested,
    required this.finishing,
    required this.tailBusy,
    required this.opened,
    required this.row,
    required this.fileTile,
  });
  final ChatItem item;
  final Widget Function(ChatFile file) fileTile;
  final bool finishing, tailBusy, nested;
  final Set<String> opened;
  final Widget Function(ChatItem child) row;
  @override
  State<_Detail> createState() => _DetailState();
}

class _DetailState extends State<_Detail> with SingleTickerProviderStateMixin {
  ChatItem get item => widget.item;
  String get handle => '${item.role}:${item.id}';
  bool get expanded => widget.opened.contains(handle);
  bool get work => item.role == 'work';
  bool get group => item.role == 'toolGroup';
  bool get notice => item.role == 'notice';
  bool get compression => item.category == 'compression';
  late final AnimationController motion;
  late final CurvedAnimation height, fade;

  @override
  void initState() {
    super.initState();
    motion =
        AnimationController(
          vsync: this,
          value: expanded || widget.finishing ? 1 : 0,
          duration: const Duration(milliseconds: 355),
          reverseDuration: Duration(milliseconds: work ? 505 : 285),
        )..addStatusListener((s) {
          if (mounted && s == AnimationStatus.dismissed) {
            // Release the expanded subtree after the closing animation.
            setState(() {});
          }
        });

    height = CurvedAnimation(
      parent: motion,
      curve: const Cubic(.22, .10, .19, 1),
      reverseCurve: const FlippedCurve(Cubic(.46, .02, .10, 1)),
    );
    fade = CurvedAnimation(
      parent: motion,
      curve: const Interval(.11, .76, curve: Curves.easeInOut),
      reverseCurve: const Interval(.48, 1, curve: Curves.easeIn),
    );
    if (widget.finishing && !expanded) motion.reverse();
  }

  @override
  void didUpdateWidget(_Detail oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.item.id != item.id) {
      motion.value = expanded ? 1 : 0;
    }
  }

  @override
  void dispose() {
    height.dispose();
    fade.dispose();
    motion.dispose();
    super.dispose();
  }

  void toggle() {
    final opening = !expanded;
    setState(() {
      if (opening) {
        widget.opened.add(handle);
      } else {
        dismissNativeMenus();
        void closeTree(ChatItem row) {
          widget.opened.remove('${row.role}:${row.id}');
          for (final child in row.children) {
            closeTree(child);
          }
        }

        closeTree(item);
      }
    });
    if (context.still) {
      motion.value = opening ? 1 : 0;
    } else if (opening) {
      motion.forward();
    } else {
      motion.reverse();
    }
  }

  String title(BuildContext context) {
    if (item.label?.isNotEmpty == true) return item.label!;
    if (work) return context.tr('工作过程', 'Work details');
    if (notice) return context.tr('通知', 'Notice');
    if (compression) return context.tr('上下文摘要', 'Context summary');
    if (item.role == 'thinking') return context.tr('思考过程', 'Reasoning');
    return context.tr('工具调用', 'Tool');
  }

  Widget body(BuildContext context) {
    if (item.children.isEmpty) {
      if (item.role == 'tool') {
        return _ToolOutput(item, widget.fileTile);
      }
      return Padding(
        padding: const EdgeInsets.only(top: 5, bottom: 8),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(context).height * .38,
          ),
          child: _DetailText(
            key: ValueKey('detail-body:${item.id}'),
            text: item.text,
            thinking: item.role == 'thinking' && !compression,
            summary: compression,
            liveSummary: compression && item.streaming,
          ),
        ),
      );
    }
    return Padding(
      padding: EdgeInsets.only(top: work ? 9 : 2, bottom: work ? 10 : 3),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (index, child) in item.children.indexed)
            Padding(
              key: ValueKey(child.id),
              padding: EdgeInsets.only(
                top: index == 0 || group
                    ? 0
                    : _processGap(item.children[index - 1].role, child.role),
              ),
              child: widget.row(child),
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final label = title(context);
    if (notice && (item.text == label || item.text.isEmpty)) {
      return Row(
        children: [
          Expanded(
            child: Text(
              label,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                color: context.secondary,
                fontSize: 14,
                height: 1.4,
              ),
            ),
          ),
        ],
      );
    }
    final expandable =
        item.children.isNotEmpty ||
        item.files.isNotEmpty ||
        item.text.trim().isNotEmpty ||
        (item.tool?.output.isNotEmpty ?? false) ||
        (item.tool?.target.isNotEmpty ?? false);
    // A group and its first step share their message id. Only a nested leaf
    // gets a glyph. Never infer this from the id, live state or group metadata.
    final glyph = !widget.nested || compression
        ? null
        : switch (item.role) {
            'thinking' => 'brain',
            'tool' => toolIcon(
              item.tool?.name ?? '',
              item.tool?.category ?? item.category,
            ),
            _ => null,
          };
    final head = SummaryMotion(
      key: ValueKey('summary:${item.id}'),
      item: item,
      label: label,
      live: widget.tailBusy || (compression && item.streaming),
      accessory: expandable
          ? RotationTransition(
              turns: Tween(
                begin: -.25,
                end: 0.0,
              ).animate(motion.drive(CurveTween(curve: Curves.easeOut))),
              child: WebIcon.named(
                'chevron-down',
                size: 14,
                color: context.secondary,
              ),
            )
          : const SizedBox.shrink(),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          expanded: expandable ? expanded : null,
          child: Tap(
            key: ValueKey('disclose:${item.id}'),
            scale: .99,
            onTap: expandable ? toggle : null,
            child: ConstrainedBox(
              constraints: BoxConstraints(minHeight: work ? 37 : 35.6),
              child: Align(
                alignment: Alignment.centerLeft,
                child: compression
                    ? LayoutBuilder(
                        builder: (ctx, box) => Row(
                          key: ValueKey('summary-rule:${item.id}'),
                          children: [
                            Expanded(child: Divider(color: context.wash)),
                            const SizedBox(width: 10),
                            ConstrainedBox(
                              constraints: BoxConstraints(
                                maxWidth: box.maxWidth * .75,
                              ),
                              child: head,
                            ),
                            const SizedBox(width: 10),
                            Expanded(child: Divider(color: context.wash)),
                          ],
                        ),
                      )
                    : glyph == null
                    ? head
                    : Row(
                        children: [
                          WebIcon.named(
                            glyph,
                            key: ValueKey('step-icon:${item.id}'),
                            size: 16,
                            color: context.secondary,
                          ),
                          const SizedBox(width: 7),
                          Flexible(child: head),
                        ],
                      ),
              ),
            ),
          ),
        ),
        if (expandable && (expanded || !motion.isDismissed))
          AnimatedBuilder(
            animation: motion,
            child: IgnorePointer(ignoring: !expanded, child: body(context)),
            builder: (ctx, child) {
              final extent = height.value;
              final opacity = fade.value;
              return ClipRect(
                child: Align(
                  alignment: Alignment.topLeft,
                  heightFactor: extent,
                  child: Opacity(
                    opacity: opacity,
                    child: Transform.translate(
                      offset: Offset(0, 5 * (1 - extent)),
                      child: child,
                    ),
                  ),
                ),
              );
            },
          ),
      ],
    );
  }
}

/// The summary stops growing at 38% of the screen. Its scroll position
/// remains independent from the transcript, including when reading history.
class _DetailText extends StatefulWidget {
  const _DetailText({
    super.key,
    required this.text,
    required this.thinking,
    required this.summary,
    required this.liveSummary,
  });
  final String text;
  final bool thinking, summary, liveSummary;

  @override
  State<_DetailText> createState() => _DetailTextState();
}

class _DetailTextState extends State<_DetailText> {
  late final reading = ReadingController()..follow = widget.liveSummary;
  static final _paragraphBreak = RegExp(r'\n(?:[ \t]*\n)+');

  Widget plainText(BuildContext context) {
    final style = TextStyle(
      color: context.secondary,
      height: 1.55,
      fontSize: 14.5,
    );
    if (!widget.thinking) return SelectableText(widget.text, style: style);
    // Older Hosts include response-wide separators at the start of a block.
    // Remove blank lines only. Keep leading spaces and single line breaks.
    final lines = widget.text.replaceAll('\r\n', '\n').split('\n');
    final first = lines.indexWhere((line) => line.trim().isNotEmpty);
    if (first < 0) return const SizedBox.shrink();
    final last = lines.lastIndexWhere((line) => line.trim().isNotEmpty);
    final paragraphs = lines
        .getRange(first, last + 1)
        .join('\n')
        .split(_paragraphBreak);
    return SelectionArea(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 10,
        children: [for (final text in paragraphs) Text(text, style: style)],
      ),
    );
  }

  @override
  void dispose() {
    reading.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollNotification>(
        onNotification: (event) {
          if (widget.liveSummary) reading.track(event);
          return false;
        },
        child: SingleChildScrollView(
          primary: false,
          controller: reading,
          child: widget.summary
              ? SelectionArea(
                  child: RichReply.markdown(
                    widget.text,
                    streaming: widget.liveSummary,
                  ),
                )
              : plainText(context),
        ),
      );
}

class _ToolOutput extends StatelessWidget {
  const _ToolOutput(this.item, this.fileTile);
  final ChatItem item;
  final Widget Function(ChatFile file) fileTile;
  @override
  Widget build(BuildContext context) {
    final detail = item.tool;
    final output = detail?.output.isNotEmpty == true
        ? detail!.output
        : item.text;
    final meta = <String>{
      if (detail != null &&
          detail.intent.isNotEmpty &&
          detail.intent != item.label)
        detail.intent,
      if (detail != null &&
          detail.target.isNotEmpty &&
          detail.target != item.label)
        detail.target,
    };
    final command =
        detail?.name == 'run_command' || detail?.name == 'terminal_input';
    return Padding(
      padding: const EdgeInsets.only(top: 2, bottom: 11),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (item.files.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 7),
              child: Wrap(
                spacing: 6,
                runSpacing: 6,
                children: item.files.map(fileTile).toList(),
              ),
            ),
          for (final value in meta)
            Padding(
              padding: const EdgeInsets.only(bottom: 4),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 126),
                child: SingleChildScrollView(
                  primary: false,
                  child: SelectableText(
                    value,
                    style: TextStyle(
                      fontSize: 13.5,
                      height: 1.45,
                      color: context.secondary,
                      fontFamily: command && value == detail?.target
                          ? 'monospace'
                          : null,
                    ),
                  ),
                ),
              ),
            ),
          if (output.isNotEmpty && !meta.contains(output)) ...[
            if (meta.isNotEmpty) Divider(color: context.wash, height: 16),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(context).height * .4,
              ),
              child: SingleChildScrollView(
                primary: false,
                child: SelectableText(
                  output,
                  style: TextStyle(
                    fontSize: command ? 13 : 14,
                    height: 1.48,
                    color: context.ink,
                    fontFamily: command ? 'monospace' : null,
                  ),
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }
}
