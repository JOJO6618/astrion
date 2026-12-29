part of 'library.dart';

String _modeName(BuildContext ctx, String? value) => switch (value) {
  'plan' => ctx.tr('计划', 'Plan'),
  'ask' => ctx.tr('询问', 'Ask'),
  'execute' => ctx.tr('执行', 'Execute'),
  'readonly' => ctx.tr('只读', 'Read only'),
  'approval' => ctx.tr('需要批准', 'Ask for approval'),
  'auto_approval' => ctx.tr('自动审批', 'Auto approval'),
  'unrestricted' => ctx.tr('无限制', 'Unrestricted'),
  'sandbox' => ctx.tr('沙箱', 'Sandbox'),
  'direct' => ctx.tr('完全访问', 'Full access'),
  'none' => ctx.tr('禁止', 'Blocked'),
  'restricted' => ctx.tr('受限', 'Restricted'),
  'full' => ctx.tr('完全访问', 'Full access'),
  _ => '—',
};

Future<bool?> _fullAccessWarning(BuildContext context, String device) {
  var remember = false;
  return showCupertinoDialog<bool>(
    context: context,
    builder: (ctx) => CupertinoAlertDialog(
      title: Text(ctx.tr('切换到完全访问？', 'Switch to full access?')),
      content: StatefulBuilder(
        builder: (ctx, update) {
          final label = ctx.tr('不再提示', 'Don’t ask again');
          return Column(
            children: [
              Text(
                ctx.tr(
                  '此对话的命令将在 $device 上以当前系统账户的权限运行，不受沙箱保护。此设置会持续生效。',
                  'Commands in this conversation will run outside the sandbox on $device with your account’s privileges until changed.',
                ),
              ),
              const SizedBox(height: 12),
              Row(
                children: [
                  Expanded(child: Text(label, textAlign: TextAlign.start)),
                  PhoneSwitch(
                    label: label,
                    value: remember,
                    onChanged: (v) => update(() => remember = v),
                  ),
                ],
              ),
            ],
          );
        },
      ),
      actions: [
        CupertinoDialogAction(
          onPressed: () => Navigator.pop(ctx),
          child: Text(ctx.tr('取消', 'Cancel')),
        ),
        CupertinoDialogAction(
          isDestructiveAction: true,
          onPressed: () => Navigator.pop(ctx, remember),
          child: Text(ctx.tr('确认切换', 'Switch')),
        ),
      ],
    ),
  );
}

Future<void> conversationControls(BuildContext context, Conversations c) async {
  if (c.lane != Lane.agent) return;
  final owner = c.modelOwner;
  await panel<void>(
    context,
    context.tr('权限与执行环境', 'Permissions & execution'),
    (ctx) => ListenableBuilder(
      listenable: c,
      builder: (ctx, _) {
        if (!identical(owner, c.modelOwner)) return const SizedBox.shrink();
        return SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 14),
          child: _Section('', [
            for (final mode in ConversationMode.values)
              Builder(
                builder: (source) {
                  final (title, glyph, icon) = switch (mode) {
                    ConversationMode.work => (
                      ctx.tr('运行模式', 'Work mode'),
                      'list-todo',
                      CupertinoIcons.list_bullet,
                    ),
                    ConversationMode.permission => (
                      ctx.tr('权限', 'Permissions'),
                      'shield',
                      CupertinoIcons.shield,
                    ),
                    ConversationMode.execution => (
                      ctx.tr('执行环境', 'Execution'),
                      'monitor',
                      CupertinoIcons.desktopcomputer,
                    ),
                    ConversationMode.network => (
                      ctx.tr('网络权限', 'Network'),
                      'globe',
                      CupertinoIcons.globe,
                    ),
                  };
                  final active = c.modeValue(mode);
                  final pending = c.queuedMode(mode);
                  final label = _modeName(ctx, pending);
                  final enabled = mode.options.any(
                    (v) => c.canSetMode(mode, v),
                  );
                  final detail = pending != null
                      ? ctx.tr('待生效 · $label', 'Pending · $label')
                      : switch (mode) {
                          ConversationMode.work when c.running => ctx.tr(
                            '运行中暂不可切换',
                            'Locked during a task',
                          ),
                          ConversationMode.permission when c.planLocked =>
                            ctx.tr('计划模式下只读', 'Read only in Plan mode'),
                          ConversationMode.execution when c.sandboxLocked =>
                            ctx.tr('只读时使用沙箱', 'Sandbox required for read only'),
                          ConversationMode.execution when !c.directAvailable =>
                            ctx.tr('电脑不支持完全访问', 'Full access unavailable'),
                          ConversationMode.network when !c.networkAvailable =>
                            ctx.tr('电脑不支持切换', 'Unavailable on this Host'),
                          _ => null,
                        };
                  return _SettingItem(
                    title,
                    icon: glyph,
                    detail: detail,
                    value: _modeName(ctx, active),
                    onTap: !enabled
                        ? null
                        : () async {
                            bool current() =>
                                source.mounted &&
                                identical(owner, c.modelOwner) &&
                                (ModalRoute.of(source)?.isCurrent ?? false) &&
                                c.modeValue(mode) == active &&
                                c.queuedMode(mode) == pending;
                            final value = await _quickSetting(
                              source,
                              title,
                              {
                                for (final v in mode.options)
                                  if (v == active ||
                                      v == pending ||
                                      c.canSetMode(mode, v))
                                    v: _modeName(ctx, v),
                              },
                              pending ?? active,
                              icon,
                            );
                            if (value == null ||
                                !current() ||
                                !c.canSetMode(mode, value)) {
                              return;
                            }
                            var remember = false;
                            if (value == 'direct' && c.warnFullAccess) {
                              if (!source.mounted) return;
                              final consent = await _fullAccessWarning(
                                source,
                                c.remote.deviceName,
                              );
                              if (consent == null || !current()) return;
                              remember = consent;
                            }
                            await c.setMode(
                              mode,
                              value,
                              rememberWarning: remember,
                            );
                          },
                  );
                },
              ),
          ]),
        );
      },
    ),
  );
}

String contextTokenCount(int? tokens) {
  if (tokens == null) return '—';
  // Keep sub-K counts exact. Round larger values before choosing the unit
  // so a value just below one million never appears as 1000K.
  final hundredthsK = (tokens + 5) ~/ 10;
  final millions = hundredthsK >= 100000;
  final amount = tokens < 1000
      ? (tokens / 1000).toStringAsFixed(3)
      : millions
      ? (((tokens + 5000) ~/ 10000) / 100).toStringAsFixed(2)
      : (hundredthsK / 100).toStringAsFixed(2);
  final text = amount.replaceFirst(RegExp(r'\.?0+$'), '');
  return '$text${millions ? 'M' : 'K'}';
}

String contextMenuTitle(BuildContext ctx, Conversations c) {
  final label = ctx.tr('上下文', 'Context');
  final ratio = c.contextRatio;
  return ratio == null ? label : '$label ${(ratio * 100).round()}%';
}

Future<void> _changeThreshold(BuildContext context, Conversations c) async {
  final owner = c.modelOwner;
  var tokens = c.contextThreshold;
  final result = await panel<int>(
    context,
    context.tr('深度压缩阈值', 'Compression threshold'),
    (ctx) => SingleChildScrollView(
      padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 8),
      child: StatefulBuilder(
        builder: (ctx, update) {
          final valid = tokens >= 1000 && tokens <= 2000000;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              TextFormField(
                autofocus: true,
                initialValue: '${c.contextThreshold}',
                keyboardType: TextInputType.number,
                inputFormatters: [
                  FilteringTextInputFormatter.digitsOnly,
                  LengthLimitingTextInputFormatter(7),
                ],
                decoration: InputDecoration(
                  suffixText: 'tokens',
                  helperText: '1K – 2M',
                  errorText: valid
                      ? null
                      : ctx.tr('请输入范围内的整数', 'Enter an integer in range'),
                ),
                onChanged: (text) =>
                    update(() => tokens = int.tryParse(text) ?? -1),
                onFieldSubmitted: (_) {
                  if (valid) Navigator.pop(ctx, tokens);
                },
              ),
              const SizedBox(height: 14),
              FilledButton(
                onPressed: valid ? () => Navigator.pop(ctx, tokens) : null,
                child: Text(ctx.tr('保存', 'Save')),
              ),
              TextButton(
                onPressed: () => Navigator.pop(ctx, 0),
                child: Text(ctx.tr('使用当前默认值', 'Use current default')),
              ),
            ],
          );
        },
      ),
    ),
  );
  if (result != null && context.mounted && identical(owner, c.modelOwner)) {
    await c.setContextThreshold(result == 0 ? null : result);
  }
}

Future<void> contextDetails(BuildContext context, Conversations c) async {
  final owner = c.modelOwner;
  await panel<void>(
    context,
    context.tr('上下文', 'Context'),
    (sheet) => ListenableBuilder(
      listenable: c,
      builder: (ctx, _) {
        if (!identical(owner, c.modelOwner)) return const SizedBox.shrink();
        final ratio = c.contextRatio;
        final amount = contextTokenCount(c.contextUsed);
        final total = contextTokenCount(c.contextCapacity);
        return SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(16, 6, 16, 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Center(
                child: SizedBox.square(
                  dimension: 108,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      CircularProgressIndicator(
                        value: ratio ?? 0,
                        strokeWidth: 7,
                        strokeCap: StrokeCap.round,
                        backgroundColor: ctx.wash,
                        color: (ratio ?? 0) >= .95 ? ctx.danger : ctx.tint,
                      ),
                      Center(
                        child: Text(
                          ratio == null ? '—' : '${(ratio * 100).round()}%',
                          style: const TextStyle(
                            fontWeight: FontWeight.w600,
                            fontSize: 23,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 15),
              Text(
                '$amount / $total tokens',
                textAlign: TextAlign.center,
                style: const TextStyle(
                  fontSize: 16,
                  fontWeight: FontWeight.w500,
                ),
              ),
              const SizedBox(height: 18),
              _UsageDetails(
                key: ValueKey((owner, c.conversationId, c.quotaSource)),
                data: c,
                source: c.quotaSource,
              ),
              _Section('', [
                _SettingItem(
                  ctx.tr('深度压缩阈值', 'Compression threshold'),
                  value: contextTokenCount(c.contextThreshold),
                  onTap: c.canSetThreshold
                      ? () => _changeThreshold(ctx, c)
                      : null,
                ),
                if (c.contextOverhead > 0)
                  _SettingItem(
                    ctx.tr('固定开销', 'Fixed overhead'),
                    value: contextTokenCount(c.contextOverhead),
                  ),
                if (!c.autoCompress)
                  _SettingItem(
                    ctx.tr('自动深度压缩', 'Automatic compression'),
                    value: ctx.tr('已关闭', 'Off'),
                  ),
              ]),
              if (c.lane == Lane.agent && c.conversationId != null) ...[
                const SizedBox(height: 12),
                SizedBox(
                  height: 48,
                  child: FilledButton(
                    style: FilledButton.styleFrom(
                      backgroundColor: ctx.ink,
                      foregroundColor: ctx.paper,
                    ),
                    onPressed: c.canCompress
                        ? () async {
                            if (!identical(owner, c.modelOwner) ||
                                !c.canCompress) {
                              return;
                            }
                            await c.compressConversation();
                            if (sheet.mounted &&
                                identical(owner, c.modelOwner) &&
                                c.error == null &&
                                (ModalRoute.of(sheet)?.isCurrent ?? false)) {
                              Navigator.pop(sheet);
                            }
                          }
                        : null,
                    child: Text(
                      c.compressing
                          ? ctx.tr('正在压缩', 'Compressing')
                          : ctx.tr('手动压缩', 'Compress now'),
                    ),
                  ),
                ),
              ],
            ],
          ),
        );
      },
    ),
  );
}
