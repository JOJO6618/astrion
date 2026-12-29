part of '../ui/library.dart';

extension _SystemSettings on _HostState {
  List<Widget> general() {
    final security = raw(_S.hostPassword);
    final block = raw(_S.blocking);
    return [
      if (prefs.isNotEmpty) ...[
        _Section(t('对话', 'Conversations'), [
          choose('send_shortcut', t('电脑发送快捷键', 'Send shortcut on computer'), {
            'enter': 'Enter',
            'mod_enter': '⌘ / Ctrl + Enter',
          }),
          choose('guidance_delivery', t('引导发送时机', 'Guidance delivery'), {
            'after_step': t('当前步骤结束', 'After a step'),
            'immediate': t('立即', 'Immediately'),
          }),
          flag(
            'auto_generate_title',
            t('自动生成标题', 'Generate titles automatically'),
          ),
          model('title_model', t('标题模型', 'Title model')),
          flag('thinking_summary_enabled', t('思考摘要', 'Thinking summaries')),
          model('thinking_summary_model', t('思考摘要模型', 'Summary model')),
          edit(
            'thinking_summary_interval_seconds',
            t('摘要间隔（秒）', 'Interval in seconds'),
            min: 1,
            max: 3600,
            optional: false,
          ),
        ]),
        _Section(t('订阅额度', 'Subscription quota'), [
          flag(
            'subscription_quota_enabled',
            t('显示订阅额度', 'Show subscription quota'),
          ),
          choose('subscription_quota_source', t('额度来源', 'Source'), {
            'auto': automatic,
            'chatgpt': 'ChatGPT',
            'opencode': 'OpenCode Go',
          }),
        ]),
      ],
      if (block.isNotEmpty)
        _Section(t('命令拦截', 'Command blocking'), [
          flag(
            'enabled',
            t('启用拦截', 'Enable blocking'),
            source: _S.blocking,
            warning: t(
              '更改会影响电脑上的命令检查。',
              'This changes command checks on the computer.',
            ),
          ),
          edit(
            'rules',
            t('拦截规则', 'Block rules'),
            source: _S.blocking,
            array: true,
            note: t(
              '每行一条规则。清空后不再使用这些规则。',
              'One rule per line. Saving an empty list removes these rules.',
            ),
          ),
          if (strings(block['recommended_rules']).isNotEmpty)
            _SettingItem(
              t('添加推荐规则', 'Add recommended rules'),
              onTap: () async {
                final rules = {
                  ...strings(block['rules']),
                  ...strings(block['recommended_rules']),
                }.toList();
                if (await approve(
                  t('合并推荐规则？', 'Merge recommended rules?'),
                  rules.join('\n'),
                )) {
                  await patch(_S.blocking, {'rules': rules});
                }
              },
            ),
        ]),
      if (security.isNotEmpty || raw(_S.crosspet).isNotEmpty)
        _Section(t('电脑服务', 'Computer services'), [
          if (security['applicable'] == true)
            _SettingItem(
              t('网页密码', 'Host password'),
              value: security['enabled'] == true
                  ? t('开启', 'On')
                  : t('关闭', 'Off'),
              detail: security['enabled'] == true
                  ? t('修改会使现有会话失效。', 'A change signs out existing sessions.')
                  : t(
                      '请在电脑上设置或重置密码。',
                      'Set or reset your password on the computer.',
                    ),
              onTap: security['enabled'] == true ? _disablePassword : null,
            ),
          if (security['applicable'] == false)
            _SettingItem(
              t('网页密码', 'Host password'),
              detail: t(
                '此桌面会话不支持管理密码。',
                'Unavailable for this desktop session.',
              ),
            ),
          if (raw(_S.crosspet)['supported'] == true)
            flag(
              'enabled',
              'CrossPet',
              source: _S.crosspet,
              warning: t(
                '允许在本机与 CrossPet 同步任务状态和额度信息。',
                'Share task status and quota with CrossPet on this computer.',
              ),
            ),
          if (raw(_S.crosspet)['supported'] == false)
            _SettingItem('CrossPet', value: t('不支持', 'Unavailable')),
        ]),
    ];
  }

  Future<void> _disablePassword() async {
    final title = t('关闭电脑网页密码', 'Disable Host password');
    if (!await approve(
          title,
          t(
            '现有会话将失效，已配对设备将不再需要该密码。',
            'Current sessions will expire. Paired devices will no longer require this password.',
          ),
        ) ||
        !mounted) {
      return;
    }
    final form = await _editSetting(context, title, [
      _Field('password', t('当前密码', 'Current password'), secret: true),
    ], submit: t('确认关闭', 'Disable password'));
    if (form == null || !mounted) return;
    await commit(
      _S.hostPassword,
      () async {
        final response = await api.request(
          'POST',
          '/api/host-password/disable',
          body: form,
        );
        if (response['enabled'] != false) {
          throw const SettingsFailure(409, changed: true);
        }
        return {...response, 'applicable': true};
      },
      success: t('密码已关闭，请重新连接。', 'Password disabled. Reconnect to continue.'),
    );
  }

  List<Widget> workspaces() {
    final data = values(_S.workspace);
    final entries = rows(data['workspaces']);
    final access = raw(_S.dataAccess);
    final sandbox = values(_S.sandbox);
    final paths = raw(_S.paths);
    final choices = {
      for (final e in entries)
        str(e['workspace_id']): str(e['label'], str(e['workspace_id'])),
    };
    return [
      if (prefs.isNotEmpty)
        _Section(t('新对话默认设置', 'New conversation defaults'), [
          choose(
            'default_permission_mode',
            t('权限', 'Permissions'),
            {
              'readonly': t('只读', 'Read only'),
              'approval': t('需要批准', 'Ask for approval'),
              'auto_approval': t('自动审批', 'Auto approval'),
              'unrestricted': t('无限制', 'Unrestricted'),
            },
            warning: t(
              '会影响新对话的文件写入和命令执行。',
              'This changes file and command permissions for new conversations.',
            ),
          ),
          choose('default_work_mode', t('运行模式', 'Work mode'), {
            'plan': t('计划', 'Plan'),
            'ask': t('先讨论', 'Ask'),
            'execute': t('执行', 'Execute'),
          }),
          flag(
            'versioning_enabled_by_default',
            t('启用版本管理', 'Track file versions'),
          ),
          flag('git_worktree_enabled', t('使用 Git 工作树', 'Use Git worktrees')),
          flag('modify_history_enabled', t('允许修改历史', 'Allow history edits')),
        ]),
      if (data.isNotEmpty)
        _Section(t('已注册工作区', 'Registered workspaces'), [
          for (final entry in entries)
            _SettingItem(
              str(entry['label']),
              detail: str(entry['path']),
              value: entry['workspace_id'] == data['default_workspace_id']
                  ? t('默认', 'Default')
                  : null,
              onTap: () => _workspaceMenu(entry),
            ),
          _SettingItem(
            t('添加工作区', 'Add workspace'),
            icon: 'folder-open',
            onTap: () => _workspaceMenu(null),
          ),
        ]),
      if (sandbox.isNotEmpty || access.isNotEmpty)
        _Section(t('沙箱', 'Sandbox'), [
          if (sandbox.isNotEmpty)
            _SettingItem(
              str(sandbox['platform'], 'Host'),
              value: sandbox['sandbox_available'] == true
                  ? t('可用', 'Available')
                  : t('未就绪', 'Not ready'),
              detail: str(sandbox['detail']),
            ),
          if (access.isNotEmpty)
            toggle(
              t('允许访问 Astrion 数据目录', 'Allow Astrion data access'),
              access['saved'] == true,
              (v) async {
                if (await approve(
                  t('修改数据目录权限？', 'Change data access?'),
                  v
                      ? t(
                          '允许智能体访问此电脑上的 Astrion 运行数据。重启电脑端程序后生效。',
                          'Allow agents to access this Host’s Astrion data after the app restarts.',
                        )
                      : t(
                          '重启电脑端程序后限制访问。',
                          'Access will be restricted when the Host restarts.',
                        ),
                )) {
                  await action(
                    _S.dataAccess,
                    _S.dataAccess.endpoint,
                    body: {'allowed': v},
                    check: (m) => m['saved'] == v,
                  );
                }
              },
              note: access['saved'] != access['effective']
                  ? t('重启程序后生效', 'Restart the Host to apply')
                  : null,
            ),
        ]),
      if (choices.isNotEmpty)
        _Section(t('路径授权', 'Path access'), [
          _SettingItem(
            t('当前工作区', 'Workspace'),
            value:
                choices[workspace ?? data['current_workspace_id']] ?? automatic,
            onTap: () async {
              final id = await _selectSetting(
                context,
                t('工作区', 'Workspace'),
                choices,
                selected: workspace,
              );
              if (id == null || !mounted) return;
              workspace = id;
              await load();
            },
          ),
          if (paths['enabled'] == true)
            for (final scope in ['workspace', 'global'])
              _pathAccess(scope, paths)
          else if (paths.isNotEmpty)
            _SettingItem(
              t(
                '此环境不支持编辑路径授权',
                'Path access cannot be edited in this environment.',
              ),
            ),
        ]),
      if (prefs.isNotEmpty)
        _Section(t('项目指令', 'Project instructions'), [
          flag(
            'agents_md_auto_inject',
            t('自动读取 AGENTS.md', 'Read AGENTS.md automatically'),
          ),
          flag(
            'claude_md_auto_inject',
            t('自动读取 CLAUDE.md', 'Read CLAUDE.md automatically'),
          ),
          flag(
            'agents_skills_scan_enabled',
            t('扫描工作区技能', 'Scan workspace skills'),
          ),
        ]),
    ];
  }

  Widget _pathAccess(String scope, _Record paths) {
    final prefix = scope == 'global' ? '' : 'workspace_';
    final label = scope == 'global'
        ? t('全部工作区', 'All workspaces')
        : t('此工作区', 'This workspace');
    final rw = strings(paths['${prefix}writable_paths']);
    final ro = strings(paths['${prefix}readable_extra_paths']);
    return _SettingItem(
      label,
      value: '${rw.length + ro.length}',
      onTap: () async {
        final data = await _editSetting(
          context,
          label,
          [
            _Field(
              'rw',
              t('可读可写', 'Read and write'),
              lines: 6,
              initial: rw.join('\n'),
              optional: true,
            ),
            _Field(
              'ro',
              t('仅可读', 'Read only'),
              lines: 6,
              initial: ro.join('\n'),
              optional: true,
            ),
          ],
          note: t(
            '每行一个电脑端绝对路径。不要授予包含敏感信息的目录。',
            'One absolute path on the computer per line. Avoid folders with private data.',
          ),
        );
        if (data == null || !mounted) return;
        if (!await approve(
          label,
          t(
            '保存将替换此范围内的路径授权，并关闭受影响的终端。',
            'Saving replaces grants in this scope and closes affected terminals.',
          ),
        )) {
          return;
        }
        await commit(
          _S.paths,
          () => api.savePaths(
            workspace: workspace,
            scope: scope,
            previous: paths,
            writable: _lines(data['rw']!),
            readable: _lines(data['ro']!),
          ),
        );
      },
    );
  }

  Future<void> _workspaceMenu(_Record? entry) async {
    final option = entry == null
        ? 'create'
        : await _selectSetting(context, str(entry['label']), {
            'rename': t('重命名', 'Rename'),
            'set-default': t('设为默认', 'Set as default'),
          });
    if (option == null || !mounted) return;
    final body = <String, dynamic>{
      if (entry != null) 'workspace_id': entry['workspace_id'],
    };
    if (option != 'set-default') {
      final form = await _editSetting(
        context,
        entry == null ? t('添加工作区', 'Add workspace') : t('重命名', 'Rename'),
        [
          _Field(
            'label',
            t('工作区名称', 'Workspace name'),
            initial: str(entry?['label']),
          ),
          if (entry == null)
            _Field('path', t('电脑上的文件夹路径', 'Folder path on computer')),
        ],
      );
      if (form == null || !mounted) return;
      body.addAll(form);
    }
    await action(_S.workspace, '/api/host/workspaces/$option', body: body);
    if (mounted) await widget.c.refreshSidebar();
  }

  List<Widget> remote() {
    final data = raw(_S.remote);
    if (data.isEmpty) return [];
    final device = row(data['device']);
    final policy = row(data['policy']);
    final current = device['id'] == widget.c.remote.deviceId;
    return [
      _Section(t('当前连接', 'Current connection'), [
        _SettingItem(
          widget.c.remote.deviceName,
          detail: widget.c.remote.origin,
        ),
      ]),
      if (device.isEmpty)
        _Section(t('中转服务器', 'Relay'), [
          _SettingItem(
            t('配对中转', 'Pair a relay'),
            onTap: () async {
              final form = await _editSetting(
                context,
                t('配对中转', 'Pair a relay'),
                [
                  _Field('relay', t('HTTPS 域名', 'HTTPS domain')),
                  _Field('name', t('电脑名称', 'Computer name'), limit: 120),
                  _Field(
                    'code',
                    t('一次性配对码', 'One-time pairing code'),
                    secret: true,
                  ),
                ],
                note: t(
                  '只配对可信中转。该服务会转发这台电脑的请求和响应。',
                  'Pair only a trusted relay. It will handle requests and responses from this computer.',
                ),
              );
              if (form == null || !mounted) return;
              if (await approve(
                t('确认配对？', 'Confirm pairing?'),
                form['relay']!,
              )) {
                await action(_S.remote, '/api/remote/device/pair', body: form);
              }
            },
          ),
        ])
      else ...[
        _Section(t('已配对电脑', 'Paired computer'), [
          _SettingItem(
            str(device['name']),
            detail: str(device['relay']),
            value: data['online'] == true
                ? t('在线', 'Online')
                : t('离线', 'Offline'),
          ),
          _SettingItem(
            t('设备指纹', 'Fingerprint'),
            detail: str(device['fingerprint']),
            selectable: true,
          ),
        ]),
        _Section(t('远程工作区', 'Remote workspace'), [
          for (final field in {
            'allow_direct': t('允许切换到完全访问', 'Allow full access mode'),
            'allow_single_full_access': t(
              '允许申请单次完全访问',
              'Allow one-time full access requests',
            ),
          }.entries)
            toggle(field.value, policy[field.key] == true, (v) async {
              if (v &&
                  !await approve(
                    field.value,
                    t(
                      '控制电脑可申请在此电脑的沙箱之外执行操作。',
                      'A controller may request operations outside this computer’s sandbox.',
                    ),
                  )) {
                return;
              }
              await action(
                _S.remote,
                '/api/remote/device/policy',
                method: 'PATCH',
                body: {'id': device['id'], field.key: v},
                check: (m) => row(m['policy'])[field.key] == v,
              );
            }),
        ]),
        _Section(t('长期授权', 'Persistent permissions'), [
          if (rows(data['grants']).isEmpty)
            _SettingItem(t('暂无长期授权', 'No persistent permissions')),
          for (final grant in rows(data['grants']))
            _SettingItem(
              str(grant['device_name']),
              detail: str(grant['workspace_name']),
              value: t('撤销', 'Revoke'),
              onTap: () async {
                if (await approve(
                  t('撤销授权？', 'Revoke access?'),
                  str(grant['workspace_name']),
                )) {
                  await action(
                    _S.remote,
                    '/api/remote/device/grants/${pathPart(str(grant['id']))}',
                    method: 'DELETE',
                  );
                }
              },
            ),
        ]),
        _Section(t('配对管理', 'Pairing'), [
          _SettingItem(
            t('解除配对', 'Unpair'),
            destructive: true,
            detail: current
                ? t(
                    '当前连接将中断。重新连接时需要在电脑上配对。',
                    'This will disconnect your phone. Pair again on the computer to reconnect.',
                  )
                : null,
            onTap: () async {
              final name = str(device['name']);
              if (!await approve(
                t('解除 $name 的中转配对？', 'Unpair $name?'),
                t(
                  '电脑上的共享和授权记录将被清除，相关远程任务可能中断。',
                  'This clears shared workspaces and access grants on the computer and can interrupt remote tasks.',
                ),
                label: t('解除配对', 'Unpair'),
              )) {
                return;
              }
              if (!mounted) return;
              if (current &&
                  !await approve(
                    t('断开当前连接？', 'Disconnect now?'),
                    t(
                      '操作后可能收不到确认信息，请在电脑上核对。',
                      'You may lose the connection before the reply arrives. Check on the computer to confirm.',
                    ),
                    label: t('断开并解除配对', 'Disconnect and unpair'),
                  )) {
                return;
              }
              await commit(
                _S.remote,
                () => api.request(
                  'POST',
                  '/api/remote/device/forget',
                  body: {'id': device['id']},
                ),
                success: t('已解除配对', 'Computer unpaired'),
                check: (s) => s.containsKey('device') && s['device'] == null,
              );
            },
          ),
        ]),
      ],
    ];
  }
}
