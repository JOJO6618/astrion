part of '../ui/library.dart';

int _count(Object? n) => n is num ? n.toInt() : 0;

String _digits(Object? value) => _count(value).toString().replaceAllMapped(
  RegExp(r'(\d)(?=(\d{3})+(?!\d))'),
  (match) => '${match[1]},',
);

String _size(int bytes) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  double n = bytes.toDouble();
  int i = 0;
  while (n >= 1024 && i < units.length - 1) {
    n /= 1024;
    i++;
  }
  return '${n.toStringAsFixed(i == 0 ? 0 : 1)} ${units[i]}';
}

extension _StatsSettings on _HostState {
  List<Widget> usage() {
    final data = values(_S.usage);
    if (data.isEmpty) return [];
    final total = row(data['overview']);
    final ranges = row(data['ranges']);
    final segment = row(ranges[range]);
    final sources = {
      for (final item in rows(data['sources']))
        str(item['id']): str(item['label']),
      'all': t('全部来源', 'All sources'),
    };
    final groupings = {
      'name': t('按模型', 'Model'),
      'provider': t('按提供商', 'Provider'),
    };
    final spans = {
      '7': t('7 天', '7 days'),
      '30': t('30 天', '30 days'),
      'all': t('全部', 'All time'),
    };
    final days = {for (final day in rows(data['days'])) str(day['date']): day};
    // 'today' already refers to the user's day in the requested UTC offset.
    final calendarDate = DateTime.tryParse(str(data['today']));
    final today = calendarDate == null
        ? null
        : DateTime.utc(calendarDate.year, calendarDate.month, calendarDate.day);
    final chart = [
      if (today != null)
        for (int i = 13; i >= 0; i--)
          days[today
                  .subtract(Duration(days: i))
                  .toIso8601String()
                  .substring(0, 10)] ??
              <String, dynamic>{},
    ];
    final models = rows(segment['models']);
    final unpriced = _count(total['unpriced_requests']);
    final rate = double.tryParse(total['cost_usd']?.toString() ?? '');
    int tokens(_Record day) =>
        _count(day['input_tokens']) + _count(day['output_tokens']);
    final max = chart.fold<int>(
      0,
      (peak, e) => tokens(e) > peak ? tokens(e) : peak,
    );
    return [
      _Section(t('统计范围', 'Filter'), [
        _SettingItem(
          t('来源', 'Source'),
          value: sources[origin],
          onTap: () async {
            final next = await _selectSetting(
              context,
              t('来源', 'Source'),
              sources,
              selected: origin,
            );
            if (!mounted || next == null) return;
            origin = next;
            await load();
          },
        ),
      ]),
      if (chart.isNotEmpty)
        _Section(t('最近 14 天', 'Last 14 days'), [
          Padding(
            padding: const EdgeInsets.all(17),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  '${_digits(chart.fold<int>(0, (sum, e) => sum + tokens(e)))} tokens',
                  style: const TextStyle(
                    fontSize: 25,
                    fontWeight: FontWeight.w600,
                    letterSpacing: -.6,
                  ),
                ),
                const SizedBox(height: 18),
                SizedBox(
                  height: 74,
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.end,
                    children: [
                      for (final day in chart)
                        Expanded(
                          child: Semantics(
                            label: '${str(day['date'])} ${tokens(day)} tokens',
                            child: AnimatedContainer(
                              duration: context.motion(quick),
                              height: max == 0 ? 3 : 3 + 71 * tokens(day) / max,
                              margin: const EdgeInsets.symmetric(horizontal: 2),
                              decoration: BoxDecoration(
                                borderRadius: BorderRadius.circular(5),
                                color: tokens(day) == 0
                                    ? context.wash
                                    : context.tint.withValues(alpha: .8),
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
                const SizedBox(height: 8),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Text(
                      t('两周前', 'Two weeks ago'),
                      style: TextStyle(fontSize: 12, color: context.secondary),
                    ),
                    Text(
                      t('今天', 'Today'),
                      style: TextStyle(fontSize: 12, color: context.secondary),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ]),
      _Section(
        t('累计用量', 'All-time usage'),
        [
          _SettingItem('Tokens', value: _digits(total['total_tokens'])),
          _SettingItem(t('输入', 'Input'), value: _digits(total['input_tokens'])),
          _SettingItem(
            t('缓存命中', 'Cache hits'),
            value: _digits(total['cached_tokens']),
          ),
          _SettingItem(
            t('输出', 'Output'),
            value: _digits(total['output_tokens']),
          ),
          _SettingItem(t('请求', 'Requests'), value: _digits(total['requests'])),
          _SettingItem(
            t('已计价费用', 'Priced usage'),
            value: rate == null || _count(total['priced_requests']) == 0
                ? '—'
                : 'USD ${rate.toStringAsFixed(4)}',
          ),
          _SettingItem(
            t('活跃天数', 'Active days'),
            value: _digits(total['active_days']),
          ),
          _SettingItem(
            t('最长连续天数', 'Longest streak'),
            value: _digits(total['longest_streak']),
          ),
        ],
        footer: unpriced > 0
            ? t(
                '另有 $unpriced 次请求未计价，涉及 ${_digits(total['unpriced_tokens'])} tokens。',
                '$unpriced unpriced requests using ${_digits(total['unpriced_tokens'])} tokens are excluded from cost.',
              )
            : null,
      ),
      _Section(t('模型用量', 'Model usage'), [
        _SettingItem(
          t('时间范围', 'Period'),
          value: spans[range],
          onTap: () async {
            final next = await _selectSetting(
              context,
              t('时间范围', 'Period'),
              spans,
              selected: range,
            );
            if (next != null) update(() => range = next);
          },
        ),
        _SettingItem(
          t('分组', 'Group by'),
          value: groupings[groupBy],
          onTap: () async {
            final next = await _selectSetting(
              context,
              t('分组', 'Group by'),
              groupings,
              selected: groupBy,
            );
            if (!mounted || next == null) return;
            groupBy = next;
            await load();
          },
        ),
        if (models.isEmpty)
          _SettingItem(t('这段时间没有记录', 'No records for this period')),
        for (final m in models)
          _SettingItem(
            str(m['model_key']),
            value: '${_digits(m['tokens'])} tokens',
            detail: t(
              '${_digits(m['requests'])} 次请求',
              '${_digits(m['requests'])} requests',
            ),
          ),
      ]),
      _Section(t('按模式', 'By mode'), [
        for (final e in row(segment['modes']).entries)
          _SettingItem(e.key, value: '${_digits(e.value)} tokens'),
      ]),
    ];
  }

  List<Widget> storage() {
    final data = values(_S.storage);
    if (data.isEmpty) return [];
    if (data['available'] != true) {
      return [
        _Section(t('电脑存储', 'Computer storage'), [
          _SettingItem(
            t(
              '当前服务不支持存储空间管理。',
              'Storage management is unavailable on this Host.',
            ),
          ),
        ]),
      ];
    }
    final names = {
      'logs': t('日志', 'Logs'),
      'backups': t('文件备份', 'File backups'),
      'mcp_profiles': 'MCP',
      'agent_conversations': t('Agent 对话', 'Agent conversations'),
      'media': t('媒体', 'Media'),
      'sub_agents': t('子智能体', 'Subagents'),
      'chat': 'Chat',
      'asta': 'Asta',
      'dream': 'Dream',
      'other': t('其他', 'Other'),
    };
    final categories = rows(data['categories']);
    final logs = categories.where((e) => e['id'] == 'logs').firstOrNull;
    final cutoff = DateTime.now().subtract(Duration(days: keepDays));
    final backups = rows(data['backups']).where(
      (e) => DateTime.tryParse(str(e['updated_at']))?.isBefore(cutoff) == true,
    );
    final planned = backups.fold<int>(0, (sum, e) => sum + _count(e['bytes']));
    final total = _count(data['total_bytes']);
    final scanning = data['scanning'] == true;
    return [
      _Section(
        t('电脑存储', 'Computer storage'),
        [
          _SettingItem(
            t('已使用', 'Used'),
            value: _size(total),
            detail: str(data['root']),
          ),
          if (scanning)
            _SettingItem(t('正在扫描…', 'Scanning…'), trailing: const WaitPulse())
          else
            _SettingItem(
              t('重新扫描', 'Scan again'),
              onTap: () => action(
                _S.storage,
                '/api/storage-stats/refresh',
                body: {},
                success: t('已请求扫描', 'Scan requested'),
              ),
            ),
        ],
        footer: t(
          '以下是电脑端 Astrion 使用的存储空间。',
          'Storage used by Astrion on your computer.',
        ),
      ),
      _Section(t('分类', 'Categories'), [
        for (final item in categories)
          Padding(
            padding: const EdgeInsets.only(bottom: 14),
            child: Column(
              children: [
                _SettingItem(
                  names[item['id']] ?? str(item['id']),
                  value: _size(_count(item['bytes'])),
                ),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(3),
                    child: LinearProgressIndicator(
                      value: total <= 0
                          ? 0
                          : (_count(item['bytes']) / total).clamp(0, 1),
                      minHeight: 5,
                      color: context.tint,
                      backgroundColor: context.wash,
                    ),
                  ),
                ),
              ],
            ),
          ),
      ]),
      _Section(t('清理', 'Cleanup'), [
        _SettingItem(
          t('日志', 'Logs'),
          value: _size(_count(logs?['bytes'])),
          onTap: scanning || _count(logs?['bytes']) == 0
              ? null
              : () => _clean(
                  'logs',
                  _count(logs?['files']),
                  _count(logs?['bytes']),
                ),
        ),
        _SettingItem(
          t('保留最近的备份', 'Keep recent backups'),
          value: t('$keepDays 天', '$keepDays days'),
          onTap: () async {
            final value =
                await _editSetting(context, t('保留最近的备份', 'Backup retention'), [
                  _Field(
                    'days',
                    t('保留天数', 'Days to retain'),
                    numeric: true,
                    min: 1,
                    max: 3650,
                    initial: '$keepDays',
                  ),
                ]);
            if (value != null) {
              update(() => keepDays = int.parse(value['days']!));
            }
          },
        ),
        _SettingItem(
          t('清理旧备份', 'Remove old backups'),
          value: _size(planned),
          destructive: backups.isNotEmpty,
          detail: t(
            '预计删除 ${backups.length} 份',
            '${backups.length} backups eligible',
          ),
          onTap: scanning || backups.isEmpty
              ? null
              : () => _clean('backups', backups.length, planned),
        ),
      ]),
    ];
  }

  Future<void> _clean(String kind, int count, int amount) async {
    final backups = kind == 'backups';
    final size = _size(amount);
    if (!await approve(
      backups
          ? t('清理旧备份？', 'Remove old backups?')
          : t('清理电脑日志？', 'Clear Host logs?'),
      backups
          ? t(
              '将永久删除超过 $keepDays 天的 $count 份备份，预计释放 $size。',
              'Permanently delete $count backups older than $keepDays days and free approximately $size.',
            )
          : t(
              '将清空或删除电脑上的 $count 份日志，预计释放 $size。此操作无法撤销。',
              'Permanently clear or remove $count logs and free approximately $size.',
            ),
      label: t('清理', 'Clear'),
    )) {
      return;
    }
    String report = '';
    await commit(_S.storage, () async {
      final outcome = await api.request(
        'POST',
        '/api/storage-stats/clean/$kind',
        body: {if (backups) 'keep_days': keepDays},
      );
      final data = row(outcome['data']);
      final failed = rows(data['failed']).length;
      final released = _size(_count(data['freed_bytes']));
      if (mounted) {
        report = failed == 0
            ? t('已释放 $released', 'Freed $released')
            : t(
                '已释放 $released，有 $failed 项未能清理。',
                'Freed $released. $failed items could not be cleared.',
              );
      }
      return null;
    }, report: () => report);
  }
}
