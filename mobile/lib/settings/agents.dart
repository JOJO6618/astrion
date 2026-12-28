part of '../ui/library.dart';

extension _AgentPreferences on _HostState {
  List<Widget> tools() {
    final profile = raw(_S.personal);
    final categories = rows(
      profile['tool_categories'],
    ).where((e) => e['id'] != 'mcp');
    final skills = rows(profile['skills_catalog']);
    final enabled = strings(prefs['enabled_skills']).toSet();
    final deferred = strings(prefs['tool_loading_deferred']).toSet();
    return [
      _Section(t('工具调用', 'Tool calls'), [
        flag('omit_disabled_tools', t('不声明停用的工具', 'Omit disabled tools')),
        flag('tool_intent_enabled', t('显示工具调用意图', 'Show tool intent')),
        flag(
          'require_read_before_edit',
          t('编辑前必须读取文件', 'Require reading before editing'),
          warning: t(
            '会影响新任务的文件编辑检查。',
            'This changes file editing checks for new tasks.',
          ),
        ),
        flag('enhanced_tool_display', t('增强工具结果显示', 'Enhanced tool output')),
      ]),
      _Section(t('新对话默认工具', 'Defaults for new conversations'), [
        for (final e in categories)
          toggle(
            str(e['label'], str(e['id'])),
            e['enabled'] == true,
            e['locked'] == true || e['locked_state'] is bool
                ? null
                : (v) async {
                    final id = str(e['id']);
                    await patch(_S.personal, {
                      'enabled_tool_categories': _membership(
                        prefs['enabled_tool_categories'],
                        id,
                        v,
                      ),
                      'disabled_tool_categories': _membership(
                        prefs['disabled_tool_categories'],
                        id,
                        !v,
                      ),
                    });
                  },
            note: e['locked'] == true
                ? t('由管理员指定', 'Managed by administrator')
                : null,
          ),
      ]),
      _Section(t('延迟加载', 'Deferred tools'), [
        flag('tool_loading_enabled', t('按需加载工具', 'Load tools on demand')),
        if (prefs['tool_loading_enabled'] == true)
          for (final e in rows(profile['tool_loading_registry']))
            toggle(
              str(e['key']),
              deferred.contains(e['key']),
              (v) => patch(_S.personal, {
                'tool_loading_deferred': _membership(
                  deferred.toList(),
                  str(e['key']),
                  v,
                ),
              }),
              note: strings(e['tools']).join(', '),
            ),
      ]),
      _Section(t('可用技能', 'Available skills'), [
        if (skills.isEmpty) _SettingItem(t('未找到技能', 'No skills found')),
        for (final e in skills)
          toggle(
            str(e['label'], str(e['id'])),
            enabled.contains(e['id']),
            (v) => patch(_S.personal, {
              'enabled_skills': _membership(enabled.toList(), str(e['id']), v),
            }),
          ),
      ]),
    ];
  }

  List<Widget> agents() {
    switch (widget.page) {
      case _Page.asta:
        return [
          _Section('Asta', [
            flag(
              'enabled',
              t('启用 Asta', 'Enable Asta'),
              source: _S.asta,
              warning: t(
                '开启后 Asta 可主动工作，关闭会停止它的任务。',
                'Asta can act proactively when enabled. Disabling it stops its tasks.',
              ),
            ),
            edit('name', t('名称', 'Name'), source: _S.asta, optional: false),
            model('model', t('模型', 'Model'), source: _S.asta),
            flag(
              'notifications',
              t('允许 Asta 提醒', 'Asta notifications'),
              source: _S.asta,
            ),
            flag(
              'free_pokes',
              t('允许主动互动', 'Allow spontaneous interactions'),
              source: _S.asta,
            ),
          ]),
          _Section(t('上下文', 'Context'), [
            edit(
              'idle_compression_tokens',
              t('空闲压缩阈值', 'Idle compression threshold'),
              min: 1,
              optional: false,
              source: _S.asta,
            ),
            edit(
              'hard_compression_tokens',
              t('强制压缩阈值', 'Hard compression threshold'),
              min: 1,
              optional: false,
              source: _S.asta,
            ),
          ]),
          _tiers(_S.asta),
        ];
      case _Page.dream:
        final dream = values(_S.dream);
        final excluded = strings(dream['excluded_sources']);
        return [
          _Section(t('夜间整理', 'Nightly summaries'), [
            toggle(t('启用 Dream', 'Enable Dream'), dream['enabled'] == true, (
              next,
            ) async {
              final data = <String, dynamic>{'enabled': next};
              if (next && dream['initialized'] != true) {
                final input = await _editSetting(
                  context,
                  'Dream',
                  [
                    _Field(
                      'days',
                      t('首次回顾天数', 'Days to review'),
                      initial: '7',
                      numeric: true,
                      min: 0,
                      max: 36500,
                    ),
                  ],
                  note: t(
                    '整理选定来源的记录会使用模型额度。',
                    'Reviewing selected history uses model quota.',
                  ),
                );
                if (input == null || !mounted) return;
                data['initial_lookback_days'] = int.parse(input['days']!);
              }
              await patch(_S.dream, data);
            }),
            edit(
              'nightly_time',
              t('电脑本地时间', 'Computer local time'),
              source: _S.dream,
              optional: false,
              validate: (s) => RegExp(r'^([01]\d|2[0-3]):[0-5]\d$').hasMatch(s)
                  ? null
                  : t('请输入 24 小时制时间', 'Use 24-hour time, e.g. 03:00'),
            ),
            model('group_model', t('分组模型', 'Grouping model'), source: _S.dream),
            model(
              'summary_model',
              t('摘要模型', 'Summary model'),
              source: _S.dream,
            ),
          ]),
          _Section(t('来源', 'Sources'), [
            for (final source in rows(raw(_S.dream)['sources']))
              toggle(
                str(source['label'], str(source['id'])),
                !excluded.contains(source['id']),
                (v) => patch(_S.dream, {
                  'excluded_sources': _membership(
                    excluded,
                    str(source['id']),
                    !v,
                  ),
                }),
              ),
          ]),
        ];
      case _Page.agents:
        return [
          _tiers(_S.personal),
          _Section(t('运行限制', 'Limits'), [
            edit(
              'sub_agent_max_instances',
              t('同时存在的子智能体上限', 'Concurrent subagent limit'),
              min: 1,
              optional: false,
            ),
            edit(
              'sub_agent_compress_threshold_tokens',
              t('压缩阈值', 'Compression threshold'),
              min: 10000,
              max: 10000000,
              optional: false,
            ),
          ]),
        ];
      default:
        final reviewers = row(prefs['review_agents']);
        return [
          _Section(t('自动审核', 'Automated review'), [
            flag(
              'allow_auto_approve_full_access',
              t('允许自动批准完全访问', 'Allow automatic full access approval'),
              warning: t(
                '开启后，自动审核可以允许任务在沙箱之外执行。',
                'Automated review could allow tasks to run outside the sandbox.',
              ),
            ),
            choose('goal_review_mode', t('目标审核模式', 'Goal review mode'), {
              'readonly': t('只读', 'Read only'),
              'active': t('主动审核', 'Active'),
            }),
          ]),
          for (final reviewer in {
            'auto_approval': t('自动审批', 'Auto approval'),
            'goal_review': t('目标审核', 'Goal review'),
            'workflow_review': t('工作流审核', 'Workflow review'),
          }.entries)
            if (reviewers[reviewer.key] is Map)
              _reviewer(reviewer.key, reviewer.value, reviewers),
        ];
    }
  }

  Widget _tiers(_S source) => _Section(t('子智能体模型', 'Subagent models'), [
    for (final tier in levels.entries.toList().reversed)
      model('sub_agent_model_${tier.key}', tier.value, source: source),
  ]);

  Widget _reviewer(String id, String label, _Record reviewers) {
    final current = row(reviewers[id]);
    Future<void> save(_Record changes) => patch(_S.personal, {
      'review_agents': {
        ...reviewers,
        id: {...current, ...changes},
      },
    });
    final options = modelList();
    final key = str(current['model']);
    return _Section(label, [
      _SettingItem(
        t('模型', 'Model'),
        value: options[key] ?? key,
        onTap: () async {
          final choice = await _selectSetting(
            context,
            label,
            options,
            selected: key,
          );
          if (choice != null && choice != key && mounted) {
            await save({'model': choice});
          }
        },
      ),
      _SettingItem(
        t('最大轮数', 'Maximum rounds'),
        value: current['max_rounds']?.toString(),
        onTap: () async {
          final data = await _editSetting(context, label, [
            _Field(
              'n',
              t('最大轮数', 'Maximum rounds'),
              initial: '${current['max_rounds']}',
              numeric: true,
              min: 1,
              max: 50,
            ),
          ]);
          if (data != null && mounted) {
            await save({'max_rounds': int.parse(data['n']!)});
          }
        },
      ),
    ]);
  }
}
