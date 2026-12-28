part of 'decision_card.dart';

extension _DecisionControls on _DecisionState {
  String get _symbol => _question
      ? 'message-circle-question-mark'
      : action.kind == 'plan'
      ? 'clipboard-check'
      : 'clipboard';
  String _title(BuildContext c) {
    if (_question) return c.tr('问题', 'Question');
    if (action.kind == 'plan') return c.tr('执行计划', 'Plan');
    if (action.fullAccess) return c.tr('单次完全访问', 'Full access once');
    return switch (action.approval?.type) {
      'remote_workspace' => c.tr('连接工作区', 'Connect workspace'),
      'browser_action' => c.tr('浏览器操作', 'Browser action'),
      'direct_execution' => c.tr('直接执行', 'Direct execution'),
      _ =>
        action.title == 'edit_file'
            ? c.tr('批准修改', 'Review changes')
            : c.tr('操作批准', 'Approval'),
    };
  }

  Widget _compact(BuildContext context) {
    final label = _question
        ? context.tr('待回答', 'Reply')
        : action.kind == 'plan'
        ? context.tr('待审核', 'Review')
        : action.fullAccess
        ? _title(context)
        : context.tr('待批准', 'Approval');
    return Semantics(
      button: true,
      expanded: false,
      child: GestureDetector(
        key: const ValueKey('decision-expand'),
        behavior: HitTestBehavior.opaque,
        onTap: () => _fold(false),
        child: Container(
          height: _DecisionState.compact,
          padding: const EdgeInsets.symmetric(horizontal: 15),
          child: Row(
            children: [
              WebIcon.named(_symbol, size: 18),
              const SizedBox(width: 8),
              Text(
                label,
                style: const TextStyle(
                  fontWeight: FontWeight.w500,
                  fontSize: 14,
                ),
              ),
              const SizedBox(width: 9),
              Expanded(
                child: Text(
                  action.title.isEmpty ? action.planFile ?? '' : action.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 13, color: context.secondary),
                ),
              ),
              const SizedBox(width: 8),
              RotatedBox(
                quarterTurns: 2,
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
    );
  }

  Widget _header(BuildContext context, bool short) {
    final batch =
        action.batchId == null
              ? <PendingAction>[]
              : _data.pending
                    .where(
                      (a) =>
                          a.kind == 'question' && a.batchId == action.batchId,
                    )
                    .toList()
          ..sort((a, b) => a.batchIndex.compareTo(b.batchIndex));
    final index = batch.indexOf(action);
    Widget arrow(int step) {
      final next = index + step;
      return IconButton(
        constraints: const BoxConstraints.tightFor(width: 36, height: 44),
        padding: EdgeInsets.zero,
        onPressed: _blocked || index < 0 || next < 0 || next >= batch.length
            ? null
            : () {
                widget.focus.unfocus();
                _update(() => _select(batch[next]));
              },
        icon: RotatedBox(
          quarterTurns: step < 0 ? 1 : 3,
          child: WebIcon.named(
            'chevron-down',
            size: 15,
            semanticLabel: step < 0
                ? context.tr('上一题', 'Previous')
                : context.tr('下一题', 'Next'),
          ),
        ),
      );
    }

    return _handle(
      Container(
        key: const ValueKey('decision-header'),
        height: short ? 44 : 50,
        padding: const EdgeInsets.only(left: 15, right: 4),
        child: IconTheme(
          data: IconThemeData(color: context.secondary),
          child: Row(
            children: [
              WebIcon.named(_symbol, size: 18),
              const SizedBox(width: 8),
              Expanded(
                child: Row(
                  children: [
                    ConstrainedBox(
                      constraints: BoxConstraints(
                        maxWidth: MediaQuery.sizeOf(context).width * .33,
                      ),
                      child: Text(
                        _title(context),
                        overflow: TextOverflow.ellipsis,
                        maxLines: 1,
                        style: TextStyle(
                          color: context.secondary,
                          fontSize: 14,
                        ),
                      ),
                    ),
                    if (action.kind == 'tool') ...[
                      const SizedBox(width: 9),
                      Expanded(
                        child: Text(
                          action.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 12,
                            color: context.secondary,
                            fontFamily: 'monospace',
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              if (action.batchTotal > 1) ...[
                arrow(-1),
                Text(
                  '${action.batchIndex} / ${action.batchTotal}',
                  style: TextStyle(fontSize: 13, color: context.secondary),
                ),
                arrow(1),
              ],
              IconButton(
                key: const ValueKey('decision-collapse'),
                constraints: const BoxConstraints.tightFor(
                  width: 44,
                  height: 44,
                ),
                onPressed: () => _fold(true),
                icon: WebIcon.named(
                  'x',
                  size: 18,
                  color: context.secondary,
                  semanticLabel: context.tr('收起', 'Collapse'),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _button(BuildContext context, bool yes, String label) {
    final enabled =
        !_blocked &&
        (!yes ||
            !_question ||
            _draft.selected >= 0 ||
            _draft.text.trim().isNotEmpty);
    final color = yes ? context.paper : context.ink;
    return TextButton(
      key: ValueKey(yes ? 'decision-send' : 'decision-decline'),
      onPressed: enabled ? () => _submit(yes) : null,
      style: TextButton.styleFrom(
        foregroundColor: color,
        disabledForegroundColor: color,
        backgroundColor: yes ? context.ink : Colors.transparent,
        disabledBackgroundColor: yes
            ? context.ink.withValues(alpha: _sending == yes ? 1 : .26)
            : Colors.transparent,
        side: yes
            ? null
            : BorderSide(color: context.ink.withValues(alpha: .18)),
        shape: const StadiumBorder(),
        minimumSize: const Size(72, 44),
        padding: const EdgeInsets.symmetric(horizontal: 17),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      ),
      child: Stack(
        alignment: Alignment.center,
        children: [
          Opacity(
            opacity: _sending == yes ? 0 : 1,
            child: Text(
              label,
              textAlign: TextAlign.center,
              style: const TextStyle(fontSize: 15, fontWeight: FontWeight.w600),
            ),
          ),
          if (_sending == yes)
            CupertinoActivityIndicator(color: color, radius: 8),
        ],
      ),
    );
  }

  Widget _actions(BuildContext c) => Padding(
    padding: const EdgeInsets.fromLTRB(15, 8, 15, 14),
    child: Align(
      alignment: Alignment.centerRight,
      child: Wrap(
        alignment: WrapAlignment.end,
        spacing: 8,
        runSpacing: 6,
        children: [
          if (action.kind != 'asta')
            _button(
              c,
              false,
              _question ? c.tr('跳过', 'Skip') : c.tr('拒绝', 'Deny'),
            ),
          _button(
            c,
            true,
            _question
                ? c.tr('发送', 'Send')
                : action.kind == 'plan'
                ? c.tr('批准计划', 'Approve plan')
                : action.fullAccess
                ? c.tr('允许本次完全访问', 'Allow full access once')
                : c.tr('允许本次', 'Allow once'),
          ),
        ],
      ),
    ),
  );

  Widget _input(BuildContext context, bool short) => Padding(
    padding: const EdgeInsets.fromLTRB(15, 6, 15, 4),
    child: TextField(
      key: const ValueKey('decision-input'),
      controller: _text,
      focusNode: widget.focus,
      readOnly: _sending != null,
      minLines: 1,
      maxLines: short ? 1 : 3,
      style: const TextStyle(fontSize: 15, height: 1.4),
      onTapOutside: (_) => widget.focus.unfocus(),
      onChanged: (value) => _update(() => _draft.text = value),
      decoration: InputDecoration(
        isDense: true,
        filled: false,
        contentPadding: const EdgeInsets.symmetric(
          horizontal: 12,
          vertical: 11,
        ),
        hintText: action.kind == 'plan'
            ? context.tr('补充意见（可选）', 'Optional comment')
            : _draft.selected >= 0
            ? context.tr('补充说明（可选）', 'Optional details')
            : context.tr('回复…', 'Reply…'),
        hintStyle: TextStyle(fontSize: 15, color: context.quiet),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(13),
          borderSide: BorderSide(color: context.ink.withValues(alpha: .13)),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(13),
          borderSide: BorderSide(color: context.ink.withValues(alpha: .32)),
        ),
      ),
    ),
  );

  Widget _panel(BuildContext context, double cap) {
    final hasInput = action.kind == 'question' || action.kind == 'plan';
    final short = cap < 310;
    // With a landscape IME or accessibility text, let the footer join the
    // scroll surface if fixed controls would consume the entire viewport.
    final scale = MediaQuery.textScalerOf(context).scale(15) / 15;
    final inline =
        cap < (hasInput ? 230 : 175) * math.max(1.0, scale) ||
        (action.fullAccess &&
            MediaQuery.sizeOf(context).width < 365 &&
            cap < 255);
    final body = TweenAnimationBuilder<double>(
      key: ValueKey(_key),
      tween: Tween(begin: _direction == 0 ? 1 : 0, end: 1),
      duration: context.motion(const Duration(milliseconds: 220)),
      curve: drift,
      builder: (_, t, child) => Opacity(
        opacity: t,
        child: Transform.translate(
          offset: Offset(22 * _direction * (1 - t), 0),
          child: child,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 15),
        child: _body(context),
      ),
    );
    return Material(
      color: Colors.transparent,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: cap),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _header(context, short),
            Flexible(
              child: Scrollbar(
                controller: _scroll,
                child: SingleChildScrollView(
                  key: const ValueKey('decision-scroll'),
                  controller: _scroll,
                  primary: false,
                  keyboardDismissBehavior:
                      ScrollViewKeyboardDismissBehavior.onDrag,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      body,
                      if (inline && hasInput) _input(context, short),
                      if (inline) _actions(context),
                    ],
                  ),
                ),
              ),
            ),
            if (!inline && hasInput) _input(context, short),
            if (!inline) _actions(context),
          ],
        ),
      ),
    );
  }
}
