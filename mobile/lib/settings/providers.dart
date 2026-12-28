part of '../ui/library.dart';

extension _ProviderSettings on _HostState {
  List<Widget> providers() {
    final entries = rows(raw(_S.providers)['catalog']);
    if (!snapshots.containsKey(_S.providers)) return [];
    final connected = entries.where((e) => e['entry_kind'] == 'connection');
    final available = entries.where(
      (e) => e['entry_kind'] == 'catalog' && e['can_add'] != false,
    );
    return [
      _Section(
        t('连接管理', 'Connections'),
        [
          if (connected.isEmpty)
            _SettingItem(t('尚未连接提供商', 'No providers connected')),
          for (final e in connected)
            _SettingItem(
              str(e['name']),
              value: t(
                '${e['models_count'] ?? 0} 个模型',
                '${e['models_count'] ?? 0} models',
              ),
              detail: e['credential_missing'] == true
                  ? t('需要重新登录', 'Sign in again')
                  : e['models_error_present'] == true
                  ? t('模型同步失败', 'Model sync failed')
                  : str(e['base_url']),
              onTap: () => _provider(e),
            ),
          if (connected.any((e) => e['auth'] != 'codex_oauth'))
            _SettingItem(
              t('刷新 API 模型列表', 'Refresh API models'),
              onTap: () => action(
                _S.providers,
                '/api/providers/refresh-all',
                models: true,
              ),
            ),
        ],
        footer: t(
          '密钥由电脑保存。请核对提供商和服务器地址。',
          'Keys are stored by the computer. Verify the provider and server address.',
        ),
      ),
      _Section(t('添加提供商', 'Add a provider'), [
        _SettingItem(
          t('自定义服务', 'Custom endpoint'),
          icon: 'cloud',
          onTap: () => _connectApi(null),
        ),
        for (final e in available)
          _SettingItem(
            str(e['name']),
            detail: e['auth'] == 'codex_oauth'
                ? t('使用 ChatGPT 授权', 'Sign in with ChatGPT')
                : str(e['base_url']),
            onTap: () =>
                e['auth'] == 'codex_oauth' ? _oauth(null) : _connectApi(e),
          ),
      ]),
    ];
  }

  Future<void> _provider(_Record entry) async {
    final id = str(entry['id']);
    final name = str(entry['name']);
    final oauth = entry['auth'] == 'codex_oauth';
    final choice = await _selectSetting(context, name, {
      'refresh': t('刷新模型', 'Refresh models'),
      if (oauth) 'login': t('重新登录', 'Sign in again'),
      'remove': t('断开连接', 'Disconnect'),
    });
    if (!mounted || choice == null) return;
    final path = '/api/providers/${pathPart(id)}';
    if (choice == 'login') {
      await _oauth(id);
      return;
    }
    if (choice == 'remove') {
      if (!await approve(
        t('断开 $name？', 'Disconnect $name?'),
        t(
          '会移除这台电脑上的连接和对应的模型。',
          'This removes this connection and its models from the computer.',
        ),
      )) {
        return;
      }
      await action(
        _S.providers,
        oauth ? '/api/codex/logout' : path,
        method: oauth ? 'POST' : 'DELETE',
        body: oauth ? {'account_id': id} : null,
        models: true,
        check: (s) => !rows(
          s['catalog'],
        ).any((e) => e['id'] == id && e['connection'] == true),
      );
    } else {
      await action(
        _S.providers,
        oauth
            ? '/api/codex/models/refresh?account_id=${Uri.encodeQueryComponent(id)}'
            : '$path/refresh',
        models: true,
        success: t('模型列表已更新', 'Model list updated'),
      );
    }
  }

  String? _endpoint(String s) {
    final uri = Uri.tryParse(s);
    if (uri != null &&
        {'http', 'https'}.contains(uri.scheme) &&
        uri.host.isNotEmpty &&
        uri.userInfo.isEmpty &&
        !uri.hasQuery &&
        !uri.hasFragment) {
      return null;
    }
    return t(
      '请填写不含凭证、参数或片段的 HTTP(S) 地址',
      'Use an HTTP(S) URL without credentials, query or fragment.',
    );
  }

  Future<void> _connectApi(_Record? entry) async {
    final local = entry?['auth'] == 'none';
    final custom = entry == null;
    final name = custom ? t('自定义服务', 'Custom endpoint') : str(entry['name']);
    _Record payload = {
      if (!custom) 'catalog_id': entry['catalog_id'] ?? entry['id'],
    };
    if (!local) {
      final form = await _editSetting(
        context,
        name,
        [
          if (custom) ...[
            _Field(
              'provider_id',
              t('标识', 'Provider ID'),
              placeholder: 'my-provider',
              validate: (s) => RegExp(r'^[a-z0-9][a-z0-9_-]*$').hasMatch(s)
                  ? null
                  : t(
                      '请使用小写字母、数字、下划线或短横线',
                      'Use lowercase letters, digits, hyphens or underscores.',
                    ),
            ),
            _Field('name', t('显示名称', 'Display name'), optional: true),
            _Field(
              'base_url',
              t('服务地址', 'Base URL'),
              placeholder: 'https://example.com/v1',
              validate: _endpoint,
            ),
          ],
          _Field(
            'api_key',
            'API Key',
            secret: true,
            optional: custom,
            placeholder: custom
                ? t('免验证的本地服务可留空', 'Optional for local services')
                : null,
          ),
        ],
        note: custom
            ? t(
                '电脑会连接此地址并读取模型。请核对地址后填写密钥。',
                'Your computer will fetch models from this address. Verify it before adding a key.',
              )
            : str(entry['base_url']),
        submit: t('连接', 'Connect'),
      );
      if (form == null || !mounted) return;
      payload.addAll(form);
    }
    if (local &&
        !await confirm(
          context,
          name,
          str(entry?['base_url']),
          t('连接', 'Connect'),
        )) {
      return;
    }
    if (custom &&
        str(payload['api_key']).isNotEmpty &&
        !str(payload['base_url']).startsWith('https://')) {
      if (!mounted ||
          !await approve(
            t('使用未加密的地址？', 'Use an unencrypted URL?'),
            t(
              '电脑会通过 HTTP 发送你的密钥。',
              'The computer will send your key using HTTP.',
            ),
          )) {
        return;
      }
    }
    await action(
      _S.providers,
      '/api/providers/connect',
      body: payload,
      models: true,
      success: t('连接已保存', 'Connection saved'),
    );
  }

  Future<void> _oauth(String? id) async {
    final completed = await _openSettings<bool>(
      context,
      (_) => _DeviceAuthorization(api, id),
    );
    if (mounted && completed == true) {
      await load();
      if (mounted) await widget.c.refreshSettings();
    }
  }

  List<Widget> models() {
    final hidden = strings(prefs['hidden_models']);
    final query = _search.text.trim().toLowerCase();
    final items = rows(raw(_S.models)['items'])
        .where(
          (m) => [
            m['name'],
            m['model_key'],
            m['provider_name'],
          ].any((s) => str(s).toLowerCase().contains(query)),
        )
        .toList();
    final custom = rows(raw(_S.custom)['models']);
    return [
      if (snapshots.containsKey(_S.custom))
        _Section(t('自定义模型', 'Custom models'), [
          for (final m in custom)
            _SettingItem(
              str(m['model_name']),
              detail: str(m['model_id']),
              onTap: () => _customMenu(m),
            ),
          _SettingItem(
            t('添加模型', 'Add model'),
            icon: 'atom',
            onTap: () => _custom(null),
          ),
        ]),
      if (snapshots.containsKey(_S.models)) ...[
        const SizedBox(height: 18),
        CupertinoSearchTextField(
          controller: _search,
          placeholder: t('搜索模型或提供商', 'Search models or providers'),
          style: TextStyle(color: context.ink),
          onChanged: (_) => update(() => modelCount = 36),
        ),
        _Section(t('显示在模型列表中', 'Visible in model lists'), [
          if (items.isEmpty) _SettingItem(t('未找到模型', 'No models found')),
          for (final m in items.take(modelCount))
            toggle(
              str(m['name'], str(m['model_key'])),
              m['visible'] != false && !hidden.contains(m['model_key']),
              prefs.isEmpty || m['visible'] == false
                  ? null
                  : (v) => patch(_S.personal, {
                      'hidden_models': _membership(
                        hidden,
                        str(m['model_key']),
                        !v,
                      ),
                    }),
              note: [
                str(m['provider_name']),
                str(m['api_protocol']),
                if (m['context_window'] != null)
                  '${m['context_window']} tokens',
              ].where((s) => s.isNotEmpty).join(' · '),
            ),
          if (items.length > modelCount)
            _SettingItem(
              t('更多模型', 'More models'),
              onTap: () => update(() => modelCount += 36),
            ),
        ]),
      ],
    ];
  }

  Future<void> _customMenu(_Record m) async {
    final name = str(m['model_name']);
    final choice = await _selectSetting(context, name, {
      'edit': t('编辑', 'Edit'),
      'delete': t('删除模型', 'Delete model'),
    });
    if (!mounted || choice == null) return;
    if (choice == 'edit') {
      await _custom(m);
      return;
    }
    if (await approve(
      t('从电脑删除自定义模型？', 'Delete this custom model from the computer?'),
      name,
    )) {
      await action(
        _S.custom,
        '/api/custom-models/${pathPart(name)}',
        method: 'DELETE',
        models: true,
        check: (data) =>
            !rows(data['models']).any((e) => e['model_name'] == name),
      );
    }
  }

  Future<void> _custom(_Record? model) async {
    final item = model ?? const <String, dynamic>{};
    final original = model == null ? null : str(model['model_name']);
    final yesNo = {'1': t('是', 'Yes'), '0': t('否', 'No')};
    final form = await _editSetting(
      context,
      t('自定义模型', 'Custom model'),
      [
        _Field(
          'model_name',
          t('名称', 'Name'),
          initial: original ?? '',
          validate: (v) => RegExp(r'[\s\\/]').hasMatch(v)
              ? t('名称不能包含空格和斜线', 'No spaces or slashes.')
              : null,
        ),
        _Field(
          'model_id',
          t('模型 ID', 'Model ID'),
          initial: str(item['model_id']),
        ),
        _Field(
          'url',
          t('请求地址', 'Request URL'),
          initial: str(item['url']),
          validate: _endpoint,
        ),
        _Field(
          'apikey',
          'API Key',
          secret: true,
          optional: original != null,
          placeholder: original == null
              ? null
              : t('留空可保留原密钥', 'Leave blank to keep current key'),
        ),
        _Field(
          'description',
          t('说明', 'Description'),
          initial: str(item['description']),
          optional: true,
        ),
        _Field(
          'multimodal',
          t('多模态', 'Media support'),
          initial: item['supports_gpt_video'] == true
              ? 'gpt_video'
              : str(item['multimodal'], 'none'),
          choices: {
            'none': t('无', 'None'),
            'image': t('图片', 'Image'),
            'video': t('视频', 'Video'),
            'image,video': t('图片与视频', 'Images and video'),
            'gpt_video': t('GPT 视频', 'GPT video'),
          },
        ),
        _Field(
          'reasoning_capability',
          t('推理能力', 'Reasoning'),
          initial: str(item['reasoning_capability'], 'fast'),
          choices: {
            'fast': t('快速', 'Fast'),
            'thinking': t('思考', 'Thinking'),
            'fast,thinking': t('快速与思考', 'Fast and thinking'),
          },
        ),
        _Field(
          'reasoning_effort',
          t('支持推理强度', 'Reasoning effort'),
          initial: item['reasoning_effort'] == true ? '1' : '0',
          choices: yesNo,
        ),
        _Field(
          'visible',
          t('允许选择', 'Available for selection'),
          initial: item['visible'] == false ? '0' : '1',
          choices: yesNo,
        ),
        _Field(
          'context_window',
          t('上下文窗口', 'Context window'),
          numeric: true,
          min: 1,
          optional: true,
          initial: item['context_window']?.toString() ?? '',
        ),
        _Field(
          'max_output_tokens',
          t('最大输出', 'Maximum output tokens'),
          numeric: true,
          min: 1,
          optional: true,
          initial: item['max_output_tokens']?.toString() ?? '',
        ),
      ],
      note: t(
        '修改请求地址时，请重新填写密钥。',
        'Enter a new key when you change the request URL.',
      ),
    );
    if (form == null || !mounted) return;
    if (original != null &&
        (form['url'] != item['url'] || item['url_redacted'] == true) &&
        form['apikey']!.isEmpty) {
      hint(
        context,
        t('地址有变化，请重新填写密钥。', 'The address changed. Enter a new key.'),
      );
      return;
    }
    if (form['url'] != item['url'] &&
        item['extra_parameter_present'] == true &&
        !await approve(
          t('更换请求地址？', 'Change the request URL?'),
          t(
            '原有额外参数将被移除，避免发送到新地址。',
            'Existing extra parameters will be removed to keep them private.',
          ),
        )) {
      return;
    }
    if (!mounted) return;
    if (form['url']!.startsWith('http://') &&
        !await approve(
          t('使用未加密的地址？', 'Use an unencrypted URL?'),
          t(
            '电脑会通过 HTTP 发送你的密钥。',
            'The computer will send your key using HTTP.',
          ),
        )) {
      return;
    }
    final video = form['multimodal'] == 'gpt_video';
    await commit(
      _S.custom,
      () async {
        await api.storeCustomModel(original, {
          ...form,
          'multimodal': video ? 'image' : form['multimodal'],
          'supports_gpt_video': video,
          'reasoning_effort': form['reasoning_effort'] == '1',
          'visible': form['visible'] == '1',
          'context_window': int.tryParse(form['context_window']!),
          'max_output_tokens': int.tryParse(form['max_output_tokens']!),
        });
        return null;
      },
      models: true,
      check: (data) => rows(data['models']).any(
        (e) =>
            e['model_name'] == form['model_name'] &&
            e['model_id'] == form['model_id'],
      ),
    );
  }

  List<Widget> codex() {
    final accounts = rows(raw(_S.codex)['accounts']);
    final network = raw(_S.codexNetwork);
    return [
      if (snapshots.containsKey(_S.codex))
        _Section(
          t('账户', 'Accounts'),
          [
            if (accounts.isEmpty)
              _SettingItem(t('尚未连接 ChatGPT', 'No ChatGPT accounts')),
            for (final item in accounts)
              _SettingItem(
                str(item['display_name'], str(item['name'], str(item['id']))),
                detail: item['is_primary'] == true ? t('主账户', 'Primary') : null,
                value: item['connected'] == false
                    ? t('未连接', 'Offline')
                    : t('查询额度', 'Check quota'),
                onTap: item['connected'] == false
                    ? null
                    : () => _fetchQuota(str(item['id'])),
              ),
          ],
          footer: t(
            '请在「提供商」管理登录、断开和同步模型。',
            'Use Providers to connect, disconnect or refresh models.',
          ),
        ),
      if (quota != null && accounts.any((e) => e['id'] == account))
        _Section(str(quota!['plan_type'], 'ChatGPT'), [
          for (final key in ['primary_window', 'secondary_window'])
            if (row(quota!['rate_limit'])[key] is Map)
              _quotaWindow(row(row(quota!['rate_limit'])[key])),
        ]),
      if (network.isNotEmpty)
        _Section(t('网络', 'Network'), [
          flag(
            'proxy_enabled',
            t('使用代理', 'Use proxy'),
            source: _S.codexNetwork,
            warning: t(
              '此配置由本机所有 ChatGPT 账户共用。',
              'This setting applies to all ChatGPT accounts on the Host.',
            ),
          ),
          _SettingItem(
            t('手动代理', 'Manual proxy'),
            value: network['proxy_redacted'] == true
                ? t('已配置', 'Configured')
                : str(network['proxy'], automatic),
            onTap: () async {
              final result = await _editSetting(
                context,
                t('手动代理', 'Manual proxy'),
                [
                  _Field(
                    'proxy',
                    t('地址', 'Address'),
                    optional: true,
                    secret: true,
                  ),
                ],
                note: t(
                  '已有地址不会回显。留空保存将清除手动代理。',
                  'The stored URL is hidden. Save an empty field to remove it.',
                ),
              );
              if (result == null || !mounted) return;
              if (await approve(
                t('更新代理？', 'Update proxy?'),
                t(
                  '此设置会影响所有 ChatGPT 账户。',
                  'This applies to every ChatGPT account.',
                ),
              )) {
                await action(
                  _S.codexNetwork,
                  _S.codexNetwork.endpoint,
                  body: result,
                );
              }
            },
          ),
          _SettingItem(
            t('代理来源', 'Proxy source'),
            value: str(network['proxy_source'], automatic),
          ),
          _SettingItem(
            t('客户端版本', 'Client version'),
            value: str(network['client_version'], automatic),
          ),
        ]),
    ];
  }

  Future<void> _fetchQuota(String id) async {
    final generation = ++revision;
    update(() {
      account = id;
      quota = null;
      saving = true;
    });
    try {
      final response = await api.request(
        'GET',
        '/api/codex/usage?account_id=${Uri.encodeQueryComponent(id)}&refresh=1',
      );
      if (response['account_id'] != id ||
          row(response['usage'])['rate_limit'] is! Map) {
        throw const SettingsFailure(422);
      }
      if (revision == generation) update(() => quota = row(response['usage']));
    } on SettingsFailure catch (error) {
      if (mounted) hint(context, explain(error.status));
    } finally {
      if (revision == generation) update(() => saving = false);
    }
  }

  Widget _quotaWindow(_Record data) {
    final hours = ((data['limit_window_seconds'] as num? ?? 0) / 3600).round();
    final used = data['used_percent'] as num?;
    final stamp = data['reset_at'] as num?;
    final reset = stamp == null
        ? null
        : DateTime.fromMillisecondsSinceEpoch(
            stamp.toInt() * 1000,
          ).toLocal().toString().substring(0, 16);
    return _SettingItem(
      hours == 168 ? t('每周', 'Weekly') : t('$hours 小时', '$hours hours'),
      value: used == null
          ? '—'
          : t(
              '剩余 ${(100 - used).clamp(0, 100).round()}%',
              '${(100 - used).clamp(0, 100).round()}% left',
            ),
      detail: reset == null ? null : t('$reset 重置', 'Resets $reset'),
    );
  }
}

class _DeviceAuthorization extends StatefulWidget {
  const _DeviceAuthorization(this.api, this.id);
  final HostSettings api;
  final String? id;
  @override
  State<_DeviceAuthorization> createState() => _DeviceAuthState();
}

/// The short-lived login code is shown only for this explicitly requested
/// device flow. Do not persist it, log it, or put it in a URL.
class _DeviceAuthState extends State<_DeviceAuthorization> {
  Timer? timer;
  String? code;
  bool failed = false, started = false;
  static const target = 'https://auth.openai.com/codex/device';
  @override
  void initState() {
    super.initState();
    unawaited(poll());
  }

  @override
  void dispose() {
    timer?.cancel();
    super.dispose();
  }

  Future<void> poll() async {
    final query = widget.id == null
        ? ''
        : '?account_id=${Uri.encodeQueryComponent(widget.id!)}';
    try {
      final response = await widget.api.request(
        started ? 'GET' : 'POST',
        started
            ? '/api/codex/login/poll'
            : '/api/codex/login/device/start$query',
      );
      if (!mounted) return;
      if (response['status'] == 'completed') {
        Navigator.pop(context, true);
        return;
      }
      if (response['status'] != 'pending' ||
          response['flow_mode'] != 'device' ||
          response['reused'] == true) {
        throw const SettingsFailure(409);
      }
      started = true;
      final next = str(response['user_code']);
      if (next.isNotEmpty) {
        if (response['verification_uri'] != target ||
            (code != null && code != next)) {
          throw const SettingsFailure(409);
        }
        if (code != next) setState(() => code = next);
      }
      timer = Timer(const Duration(seconds: 3), poll);
    } catch (_) {
      if (mounted) {
        setState(() {
          failed = true;
          code = null;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => _SettingsFrame(
    title: context.tr('连接 ChatGPT', 'Connect ChatGPT'),
    body: ListView(
      padding: EdgeInsets.fromLTRB(
        23,
        32,
        23,
        32 + MediaQuery.paddingOf(context).bottom,
      ),
      children: [
        WebIcon.named('codex', size: 50, color: context.ink),
        const SizedBox(height: 20),
        if (failed)
          _SettingItem(
            context.tr('暂时无法完成登录', 'Could not finish sign-in'),
            detail: context.tr(
              '请检查电脑网络或确认没有其他登录正在进行。',
              'Check the computer’s network and any other pending sign-in.',
            ),
          )
        else if (code == null)
          const WaitPulse()
        else ...[
          Text(
            context.tr(
              '仅在下方官方授权页面输入此代码，不要转发给他人。',
              'Use this code only on the official authorization page below. Do not share it.',
            ),
            style: TextStyle(color: context.secondary),
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 22),
          Text(
            code!,
            textAlign: TextAlign.center,
            style: const TextStyle(
              fontSize: 32,
              fontWeight: FontWeight.w600,
              letterSpacing: 2,
            ),
          ),
          const SizedBox(height: 22),
          _Group(
            children: [
              _SettingItem(
                context.tr('打开授权页', 'Open authorization page'),
                detail: target,
                onTap: () async {
                  try {
                    if (!await launchUrl(
                      Uri.parse(target),
                      mode: LaunchMode.externalApplication,
                    )) {
                      throw const SettingsFailure(0);
                    }
                  } catch (_) {
                    if (context.mounted) {
                      hint(
                        context,
                        context.tr(
                          '请在系统浏览器打开上述地址。',
                          'Open the address above in your browser.',
                        ),
                      );
                    }
                  }
                },
              ),
            ],
          ),
          const SizedBox(height: 20),
          Text(
            context.tr('验证完成后返回此处。', 'Return here after authorizing.'),
            textAlign: TextAlign.center,
          ),
        ],
      ],
    ),
  );
}
