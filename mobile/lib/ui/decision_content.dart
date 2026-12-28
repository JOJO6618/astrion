part of 'decision_card.dart';

extension _DecisionContent on _DecisionState {
  Widget _body(BuildContext context) {
    if (_question) return _choices(context);
    if (action.kind == 'plan') {
      return SelectionArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (action.planPrefix != null) ...[
              _caption(
                context,
                context.tr('计划预览已截断', 'Plan preview truncated'),
              ),
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: _blocked
                      ? null
                      : () {
                          widget.focus.unfocus();
                          openPlanFile(context, _data, action);
                        },
                  child: Text(context.tr('查看完整计划文件', 'View full plan file')),
                ),
              ),
            ],
            if (action.title.isNotEmpty) _paragraph(action.title),
            if (action.planFile != null) _caption(context, action.planFile!),
            if (action.detail.isNotEmpty) RichReply.markdown(action.detail),
          ],
        ),
      );
    }
    return _approval(context);
  }

  Widget _paragraph(String text) => Padding(
    padding: const EdgeInsets.only(bottom: 10),
    child: Text(text, style: const TextStyle(fontSize: 15, height: 1.5)),
  );

  Widget _caption(BuildContext context, String text) => Padding(
    padding: const EdgeInsets.only(bottom: 6),
    child: Text(
      text,
      style: TextStyle(color: context.secondary, fontSize: 13.5, height: 1.5),
    ),
  );

  Widget _choices(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Text(
        action.title,
        style: const TextStyle(
          fontSize: 16.5,
          height: 1.45,
          fontWeight: FontWeight.w600,
        ),
      ),
      const SizedBox(height: 7),
      if (action.detail.isNotEmpty && action.detail != action.title)
        _caption(context, action.detail),
      for (final (index, label) in action.options.indexed) ...[
        if (index != 0)
          Divider(
            indent: 32,
            height: 1,
            thickness: .5,
            color: context.ink.withValues(alpha: .12),
          ),
        _option(context, index, label),
      ],
    ],
  );

  Widget _option(BuildContext context, int index, String label) {
    final selected = _draft.selected == index;
    final detail = index < action.descriptions.length
        ? action.descriptions[index]
        : '';
    return Semantics(
      checked: selected,
      inMutuallyExclusiveGroup: true,
      child: InkWell(
        key: ValueKey('decision-option-$index'),
        onTap: _blocked
            ? null
            : () => _update(() => _draft.selected = selected ? -1 : index),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 12),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.only(top: 1),
                child: AnimatedContainer(
                  width: 21,
                  height: 21,
                  duration: context.motion(quick),
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    border: Border.all(
                      color: selected
                          ? context.ink
                          : context.ink.withValues(alpha: .17),
                      width: 1.7,
                    ),
                    color: selected ? context.ink : Colors.transparent,
                  ),
                  child: AnimatedScale(
                    scale: selected ? 1 : 0,
                    duration: context.motion(quick),
                    child: WebIcon.named(
                      'check',
                      color: context.paper,
                      size: 14,
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 11),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      label,
                      style: const TextStyle(fontSize: 15.5, height: 1.45),
                    ),
                    if (detail.isNotEmpty)
                      Padding(
                        padding: const EdgeInsets.only(top: 3),
                        child: Text(
                          detail,
                          style: TextStyle(
                            color: context.secondary,
                            fontSize: 13.5,
                            height: 1.5,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  String _fieldLabel(BuildContext c, String key) => switch (key) {
    'full_access_reason' => c.tr('申请原因', 'Reason'),
    'file_path' || 'path' => c.tr('文件路径', 'Path'),
    'modified_files' => c.tr('涉及文件', 'Affected files'),
    'command' => c.tr('命令', 'Command'),
    'content' || 'content_preview' => c.tr('写入内容', 'Content'),
    'browser_site' => c.tr('网站', 'Site'),
    'browser_url' => c.tr('页面地址', 'URL'),
    'remote_source' => c.tr('执行位置', 'Execution target'),
    'target' => c.tr('目标', 'Target'),
    'action' => c.tr('操作', 'Action'),
    'summary' => c.tr('摘要', 'Summary'),
    'intent' => c.tr('操作意图', 'Intent'),
    'append' => c.tr('追加写入', 'Append'),
    'timeout' => c.tr('超时（秒）', 'Timeout (s)'),
    'run_in_background' => c.tr('后台运行', 'Background'),
    _ => key,
  };

  Widget _field(BuildContext context, MapEntry<String, String> entry) {
    final prose = const {
      'full_access_reason',
      'intent',
      'summary',
    }.contains(entry.key);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _caption(context, _fieldLabel(context, entry.key)),
        if (prose)
          _paragraph(entry.value)
        else
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Text(
              entry.value.isEmpty ? '""' : entry.value,
              style: const TextStyle(
                fontFamily: 'monospace',
                fontSize: 13.5,
                height: 1.5,
              ),
            ),
          ),
      ],
    );
  }

  Widget _diff(BuildContext context, String text, {required bool added}) {
    final color = added
        ? (context.dark ? const Color(0xff81d7a1) : const Color(0xff227348))
        : context.danger;
    final sign = added ? '+' : '−';
    return ColoredBox(
      color: color.withValues(alpha: .09),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 5, horizontal: 6),
        child: Text(
          '$sign ${text.replaceAll('\n', '\n$sign ')}',
          style: TextStyle(
            fontFamily: 'monospace',
            fontSize: 13,
            height: 1.5,
            color: color,
          ),
        ),
      ),
    );
  }

  Widget _approval(BuildContext context) {
    final details = action.approval;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (action.fullAccess)
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: Text(
              context.tr(
                '仅本次操作会在沙箱外以电脑当前账户的权限执行。',
                'Only this operation will run outside the sandbox with the computer account’s privileges.',
              ),
              style: TextStyle(
                color: context.danger,
                fontSize: 13.5,
                height: 1.45,
              ),
            ),
          ),
        if (action.reviewProgress != null)
          _caption(context, action.reviewProgress!),
        SelectionArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (action.detail.isNotEmpty) _paragraph(action.detail),
              if (details != null) ...[
                for (final e in details.important.entries) _field(context, e),
                for (final edit in details.edits) ...[
                  if (edit.all)
                    _caption(
                      context,
                      context.tr('替换所有匹配项', 'Replace all matches'),
                    ),
                  _diff(context, edit.before, added: false),
                  _diff(context, edit.after, added: true),
                  const SizedBox(height: 10),
                ],
              ],
            ],
          ),
        ),
        if (details != null && details.other.isNotEmpty) ...[
          InkWell(
            key: const ValueKey('decision-details'),
            onTap: () => _update(() => _draft.details = !_draft.details),
            child: SizedBox(
              height: 44,
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      context.tr(
                        '其他参数 · ${details.other.length} 项',
                        'Other parameters · ${details.other.length}',
                      ),
                      style: TextStyle(fontSize: 14, color: context.secondary),
                    ),
                  ),
                  AnimatedRotation(
                    turns: _draft.details ? .5 : 0,
                    duration: context.motion(quick),
                    child: WebIcon.named(
                      'chevron-down',
                      size: 16,
                      color: context.secondary,
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (_draft.details)
            SelectionArea(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  for (final e in details.other.entries) _field(context, e),
                ],
              ),
            ),
        ],
      ],
    );
  }
}
