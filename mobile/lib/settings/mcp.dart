part of '../ui/library.dart';

extension _McpSettings on _HostState {
  List<Widget> mcp() {
    final data = values(_S.mcp);
    if (data.isEmpty) return [];
    final services = rows(data['servers']);
    final choices = {
      for (final w in rows(data['workspaces'])) str(w['id']): str(w['label']),
    };
    final selected = rows(
      data['workspaces'],
    ).where((e) => e['id'] == mcpWorkspace).firstOrNull;
    final access = row(row(selected?['access'])[actor]);
    final inherit = selected != null && access['inherit'] != false;
    final defaults = strings(row(data['defaults'])[actor]);
    final local = access.containsKey('server_ids')
        ? strings(access['server_ids'])
        : defaults;
    final grants = selected == null || inherit ? defaults : local;
    final suffix = selected == null ? '' : '/${pathPart(mcpWorkspace!)}';
    Future<void> saveAccess(List<String> ids, {bool inherited = false}) =>
        action(
          _S.mcp,
          '/api/mcp/access/$actor$suffix',
          method: 'PUT',
          body: {'server_ids': ids, if (selected != null) 'inherit': inherited},
        );
    return [
      _Section(
        t('服务', 'Servers'),
        [
          for (final item in services)
            _SettingItem(
              str(item['name'], str(item['id'])),
              detail:
                  '${str(item['transport'])} · ${item['tools_cache_count'] ?? 0} tools',
              value: item['enabled'] == true ? t('开启', 'On') : t('关闭', 'Off'),
              onTap: () => _mcpMenu(item),
            ),
          _SettingItem(t('添加服务', 'Add server'), onTap: () => _mcpForm()),
        ],
        footer: data['bridge_enabled'] == true
            ? t(
                '只添加信任的服务。外部服务有自己的读写权限。',
                'Only add trusted servers. External services have their own access rights.',
              )
            : t('此电脑的 MCP 桥接服务未开启。', 'The MCP bridge is off on this computer.'),
      ),
      _Section(t('使用权限', 'Access'), [
        _SettingItem(
          t('工作区', 'Workspace'),
          value: choices[mcpWorkspace] ?? t('全局默认', 'Global defaults'),
          onTap: () async {
            final next = await _selectSetting(context, t('工作区', 'Workspace'), {
              '': t('全局默认', 'Global defaults'),
              ...choices,
            }, selected: mcpWorkspace ?? '');
            if (next != null) {
              update(() => mcpWorkspace = next.isEmpty ? null : next);
            }
          },
        ),
        _SettingItem(
          t('智能体', 'Agent'),
          value: actor == 'main'
              ? t('主智能体', 'Main agent')
              : t('子智能体', 'Subagents'),
          onTap: () async {
            final next = await _selectSetting(context, t('智能体', 'Agent'), {
              'main': t('主智能体', 'Main agent'),
              'sub': t('子智能体', 'Subagents'),
            }, selected: actor);
            if (next != null) update(() => actor = next);
          },
        ),
        if (selected != null)
          toggle(
            t('继承全局默认', 'Inherit global defaults'),
            inherit,
            (v) => saveAccess(local, inherited: v),
          ),
        for (final item in services)
          toggle(
            str(item['name'], str(item['id'])),
            grants.contains(item['id']),
            inherit || item['enabled'] != true
                ? null
                : (v) => saveAccess(_membership(grants, str(item['id']), v)),
          ),
      ]),
    ];
  }

  Future<void> _mcpMenu(_Record item) async {
    final id = str(item['id']);
    final name = str(item['name'], id);
    final enabled = item['enabled'] == true;
    final choice = await _selectSetting(context, name, {
      'toggle': enabled
          ? t('停用服务', 'Disable server')
          : t('启用服务', 'Enable server'),
      'edit': t('编辑服务', 'Edit server'),
      'sync': t('同步工具', 'Sync tools'),
      'remove': t('删除服务', 'Delete server'),
    });
    if (choice == null || !mounted) return;
    switch (choice) {
      case 'toggle':
        if (!enabled &&
            !await approve(
              name,
              t(
                '启用后，获授权的智能体可以使用此服务。',
                'Enabling this server makes it available to authorized agents.',
              ),
            )) {
          return;
        }
        await commit(_S.mcp, () async {
          await api.saveMcp(id, {'enabled': !enabled});
          return null;
        });
      case 'edit':
        await _mcpForm(item);
      case 'sync':
        if (await approve(
          name,
          t(
            '这会启动或连接服务以获取工具列表。',
            'This will start or connect to the server to retrieve its tools.',
          ),
        )) {
          await action(
            _S.mcp,
            '/api/mcp/sync',
            body: {'id': id},
            success: t('已同步', 'Synced'),
          );
        }
      case 'remove':
        if (await approve(t('删除服务？', 'Delete this server?'), name)) {
          await action(
            _S.mcp,
            '/api/mcp/servers/${pathPart(id)}',
            method: 'DELETE',
          );
        }
    }
  }

  Future<void> _mcpForm([_Record? item]) async {
    final id = item?['id'] as String?;
    final type = id == null
        ? await _selectSetting(context, t('传输方式', 'Transport'), {
            'streamable_http': 'Streamable HTTP',
            'stdio': 'Stdio',
          })
        : str(item?['transport']);
    if (type == null || !mounted) return;
    _Record current = {};
    if (id != null) {
      try {
        current = row(
          (await api.request(
            'GET',
            '/api/mcp/servers/${pathPart(id)}',
          ))['data'],
        );
      } on SettingsFailure catch (e) {
        if (mounted) hint(context, explain(e.status));
        return;
      }
    }
    if (!mounted) return;
    final http = type == 'streamable_http';
    final form = await _editSetting(
      context,
      'MCP',
      [
        if (id == null)
          _Field(
            'id',
            t('服务 ID', 'Server ID'),
            validate: (s) => RegExp(r'^[A-Za-z][A-Za-z0-9_-]*$').hasMatch(s)
                ? null
                : t(
                    '字母开头，只能含字母、数字、下划线和短横线',
                    'Use letters, digits, underscores and hyphens. Start with a letter.',
                  ),
          ),
        _Field('name', t('名称', 'Name'), initial: str(current['name'])),
        _Field(
          'description',
          t('描述', 'Description'),
          optional: true,
          initial: str(current['description']),
        ),
        if (id == null && http)
          _Field('url', t('服务地址', 'Server URL'))
        else if (id == null) ...[
          _Field('command', t('启动命令', 'Command')),
          _Field(
            'args',
            t('启动参数，每行一个', 'Arguments, one per line'),
            optional: true,
            lines: 5,
          ),
          _Field('cwd', t('工作目录', 'Working directory'), optional: true),
        ],
        _Field(
          'seconds',
          t('超时秒数', 'Timeout in seconds'),
          initial: '${current['timeout_seconds'] ?? 30}',
          numeric: true,
          min: 3,
          max: 3600,
        ),
        _Field(
          'include',
          t('仅使用的工具，每行一个', 'Allowed tools, one per line'),
          optional: true,
          lines: 4,
          initial: strings(current['include_tools']).join('\n'),
        ),
        _Field(
          'exclude',
          t('排除的工具，每行一个', 'Excluded tools, one per line'),
          optional: true,
          lines: 4,
          initial: strings(current['exclude_tools']).join('\n'),
        ),
      ],
      note: id == null
          ? t(
              '服务将以停用状态添加。请核对电脑上的配置后再启用。',
              'New servers start disabled. Check the configuration before enabling.',
            )
          : t(
              '保留原有连接地址、参数和凭据。',
              'The existing connection, arguments and credentials will be preserved.',
            ),
    );
    if (form == null || !mounted) return;
    await commit(_S.mcp, () async {
      await api.saveMcp(id, {
        if (id == null) ...{
          'id': form['id'],
          'enabled': false,
          'transport': type,
          if (http)
            'url': form['url']
          else ...{
            'command': form['command'],
            'cwd': form['cwd'],
            'args': form['args']!
                .split('\n')
                .where((s) => s.isNotEmpty)
                .toList(),
          },
        },
        'name': form['name'],
        'description': form['description'],
        'timeout_seconds': int.parse(form['seconds']!),
        'include_tools': _lines(form['include']!),
        'exclude_tools': _lines(form['exclude']!),
      });
      return null;
    });
  }
}
