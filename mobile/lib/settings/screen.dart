part of '../ui/library.dart';

typedef _S = SettingSource;

enum _Page {
  personal('个性化', 'Personalization', 'user-pen', [_S.personal]),
  general('通用', 'General', 'settings', [
    _S.personal,
    _S.choices,
    _S.blocking,
    _S.crosspet,
    _S.hostPassword,
  ]),
  appearance('电脑端界面与消息显示', 'Desktop & message display', 'palette', [
    _S.personal,
  ]),
  chat('Chat 设置', 'Chat settings', 'message-circle-more', [_S.chat]),
  workspace('工作区与权限', 'Workspaces & permissions', 'folder-open', [
    _S.personal,
    _S.workspace,
    _S.sandbox,
    _S.paths,
    _S.dataAccess,
  ]),
  remote('远程控制', 'Remote control', 'screen-share', [_S.remote]),
  providers('提供商', 'Providers', 'cloud', [_S.providers]),
  models('模型', 'Models', 'atom', [_S.models, _S.personal, _S.custom]),
  defaults('模型偏好', 'Model preferences', 'brain-cog', [_S.personal, _S.choices]),
  codex('ChatGPT 订阅', 'ChatGPT subscription', 'codex', [
    _S.codex,
    _S.codexNetwork,
  ]),
  search('搜索与网页提取', 'Search & extraction', 'globe', [_S.personal]),
  tools('工具与技能', 'Tools & skills', 'wrench', [_S.personal]),
  mcp('MCP', 'MCP', 'mcp-logo', [_S.mcp]),
  memory('记忆与上下文', 'Memory & context', 'notebook', [_S.personal]),
  files('文件', 'Files', 'file', [_S.personal]),
  browser('内置浏览器', 'Built-in browser', 'browser', [_S.personal, _S.sites]),
  computer('桌面功能', 'Desktop features', 'computer-use', []),
  asta('Asta', 'Asta', 'asta', [_S.asta, _S.choices]),
  dream('Dream', 'Dream', 'moon', [_S.dream, _S.choices]),
  agents('子智能体', 'Subagents', 'bot', [_S.personal, _S.choices]),
  review('审核智能体', 'Review agents', 'eye-check', [_S.personal, _S.choices]),
  usage('用量统计', 'Usage', 'chart-column', [_S.usage]),
  storage('存储空间', 'Storage', 'hard-drive', [_S.storage]);

  const _Page(this.zh, this.en, this.icon, this.sources);
  final String zh, en, icon;
  final List<SettingSource> sources;
  String title(BuildContext context) => context.tr(zh, en);
}

class _SettingsIndex extends StatelessWidget {
  const _SettingsIndex(this.c);
  final Conversations c;
  @override
  Widget build(BuildContext context) {
    Widget group(String zh, String en, List<_Page> pages) =>
        _Section(context.tr(zh, en), [
          for (final p in pages)
            _SettingItem(
              p.title(context),
              icon: p.icon,
              onTap: () => _openSettings(context, (_) => _HostPage(c, p)),
            ),
        ]);
    return Column(
      children: [
        group('偏好', 'Preferences', [
          _Page.personal,
          _Page.general,
          _Page.appearance,
          _Page.chat,
        ]),
        group('提供商与模型', 'Providers & models', [
          _Page.providers,
          _Page.models,
          _Page.defaults,
          _Page.codex,
        ]),
        group('系统', 'System', [
          _Page.workspace,
          _Page.remote,
          _Page.search,
          _Page.tools,
          _Page.mcp,
          _Page.memory,
          _Page.files,
          _Page.browser,
          _Page.computer,
        ]),
        group('智能体', 'Agents', [
          _Page.asta,
          _Page.dream,
          _Page.agents,
          _Page.review,
        ]),
        group('账户', 'Account', [_Page.usage, _Page.storage]),
      ],
    );
  }
}

class _HostPage extends StatefulWidget {
  const _HostPage(this.c, this.page);
  final Conversations c;
  final _Page page;
  @override
  State<_HostPage> createState() => _HostState();
}

class _HostState extends State<_HostPage> {
  late final api = HostSettings(widget.c.remote);
  final snapshots = <_S, _Record>{};
  final errors = <_S, int>{};
  late String? workspace = widget.c.workspaceId;
  final _search = TextEditingController();
  String range = '7', origin = 'all', groupBy = 'name', actor = 'main';
  String? mcpWorkspace, account;
  _Record? quota;
  Timer? timer;
  bool loading = true, saving = false;
  int revision = 0;
  int modelCount = 36;
  int keepDays = 30;
  String t(String zh, String en) => context.tr(zh, en);
  _Record raw(_S source) => snapshots[source] ?? const {};
  _Record values(_S source) => source.unpack(raw(source));
  _Record get prefs => values(_S.personal);
  String get automatic => t('自动', 'Auto');
  void update(VoidCallback change) {
    if (mounted) setState(change);
  }

  @override
  void initState() {
    super.initState();
    unawaited(load());
  }

  @override
  void dispose() {
    revision++;
    timer?.cancel();
    _search.dispose();
    super.dispose();
  }

  String explain(int status) {
    return switch (status) {
      0 => t('暂时无法连接电脑。', 'The computer is offline.'),
      401 => t('请重新登录。', 'Please sign in again.'),
      403 => t('当前账号没有此项权限。', 'This account lacks permission.'),
      404 ||
      405 ||
      501 => t('这台电脑暂不支持此设置。', 'This Host does not support this setting.'),
      409 => t('设置已变化，请刷新后重试。', 'Settings changed. Refresh before editing.'),
      400 || 422 => t(
        '电脑未接受此配置，请检查填写内容。',
        'The Host rejected the configuration. Check the values.',
      ),
      429 => t('操作过于频繁，请稍后重试。', 'Too many requests. Try again later.'),
      _ => t('电脑暂时无法完成操作。', 'The Host could not finish this action.'),
    };
  }

  String sourceTitle(_S key) => switch (key) {
    _S.personal => t('个人偏好', 'Preferences'),
    _S.choices || _S.models => t('可用模型', 'Available models'),
    _S.custom => t('自定义模型', 'Custom models'),
    _S.codex => t('ChatGPT 账户', 'ChatGPT accounts'),
    _S.codexNetwork => t('ChatGPT 网络', 'ChatGPT network'),
    _S.workspace => t('工作区', 'Workspaces'),
    _S.paths => t('路径授权', 'Path access'),
    _S.dataAccess => t('数据目录', 'Data directory'),
    _S.sandbox => t('沙箱', 'Sandbox'),
    _S.hostPassword => t('电脑密码', 'Host password'),
    _S.blocking => t('命令拦截', 'Blocked commands'),
    _S.crosspet => 'CrossPet',
    _S.sites => t('网站权限', 'Site permissions'),
    _ => widget.page.title(context),
  };

  Future<_Record> _get(_S key) => api.read(
    key,
    workspace: key == _S.paths ? workspace : null,
    query: key == _S.usage
        ? {
            'source': origin,
            'model_group': groupBy,
            'tz_offset': DateTime.now().timeZoneOffset.inMinutes.toString(),
          }
        : null,
  );

  Future<void> load({bool silent = false}) async {
    if (saving) return;
    final generation = ++revision;
    timer?.cancel();
    if (!silent && !loading) setState(() => loading = true);
    final fetched = <_S, _Record>{};
    final failed = <_S, int>{};
    final list = widget.page.sources;
    if (list.any(
      (s) => const {_S.providers, _S.codex, _S.custom}.contains(s),
    )) {
      try {
        final session = await api.read(_S.session);
        if (_S.session.unpack(session)['role'] != 'admin') {
          throw const SettingsFailure(403);
        }
      } catch (e) {
        for (final s in list.where(
          (s) => const {
            _S.providers,
            _S.custom,
            _S.codex,
            _S.codexNetwork,
          }.contains(s),
        )) {
          failed[s] = e is SettingsFailure ? e.status : 403;
        }
      }
    }
    if (!mounted || generation != revision) return;
    await Future.wait(
      list.where((s) => !failed.containsKey(s)).map((s) async {
        try {
          fetched[s] = await _get(s);
        } catch (e) {
          failed[s] = e is SettingsFailure ? e.status : 500;
        }
      }),
    );
    if (!mounted || generation != revision) return;
    setState(() {
      snapshots
        ..clear()
        ..addAll(fetched);
      errors
        ..clear()
        ..addAll(failed);
      loading = false;
    });
    if (fetched.containsKey(_S.personal)) widget.c.setDisplayPreferences(prefs);
    schedule();
  }

  void schedule() {
    timer?.cancel();
    final storage = values(_S.storage);
    if (widget.page == _Page.storage && storage['scanning'] == true) {
      timer = Timer(const Duration(seconds: 2), () {
        if (mounted && ModalRoute.of(context)?.isCurrent == true) {
          load(silent: true);
        }
      });
    }
  }

  /// Disable competing edits during a save. The Host controls the visible
  /// result. A failed read-back is never retried as a second write.
  Future<void> commit(
    _S key,
    Future<_Record?> Function() operation, {
    bool models = false,
    String? success,
    String Function()? report,
    bool Function(_Record)? check,
  }) async {
    if (!mounted || loading || saving) return;
    revision++;
    timer?.cancel();
    setState(() => saving = true);
    try {
      final result = await operation() ?? await _get(key);
      if (!mounted) return;
      setState(() {
        snapshots[key] = result;
        errors.remove(key);
      });
      if (key == _S.personal) widget.c.setDisplayPreferences(prefs);
      if (check != null && !check(key.unpack(result))) {
        throw const SettingsFailure(409, changed: true);
      }
      if (models) {
        await widget.c.refreshSettings();
        if (!mounted) return;
        if (key == _S.custom && snapshots.containsKey(_S.models)) {
          final next = await api.read(_S.models);
          if (mounted) setState(() => snapshots[_S.models] = next);
        }
      }
      if (mounted) {
        hint(context, report?.call() ?? success ?? t('已保存', 'Saved'));
      }
    } catch (e) {
      if (!mounted) return;
      final error = e is SettingsFailure ? e : const SettingsFailure(500);
      hint(
        context,
        error.changed
            ? t('电脑保存的值有变化，正在重新读取', 'The saved value changed. Reloading.')
            : explain(error.status),
      );
      if (error.changed) {
        setState(() => saving = false);
        await load();
      }
    } finally {
      if (mounted) {
        setState(() => saving = false);
        schedule();
      }
    }
  }

  Future<void> patch(_S key, _Record data, {bool models = false}) =>
      commit(key, () => api.save(key, data), models: models);

  Future<void> action(
    _S key,
    String path, {
    String method = 'POST',
    _Record? body,
    bool models = false,
    String? success,
    bool Function(_Record)? check,
  }) => commit(
    key,
    () async {
      await api.request(
        method,
        path,
        body: body,
        workspace: key == _S.paths ? workspace : null,
      );
      return null;
    },
    models: models,
    success: success,
    check: check,
  );

  Future<bool> approve(String title, String detail, {String? label}) => confirm(
    context,
    title,
    detail,
    label ?? t('确认', 'Confirm'),
    danger: true,
  );

  @override
  Widget build(BuildContext context) {
    final refresh = Tap(
      onTap: loading ? null : load,
      label: t('刷新', 'Refresh'),
      size: 44,
      child: WebIcon(CupertinoIcons.refresh, size: 20, color: context.ink),
    );
    final list = loading && snapshots.isEmpty
        ? const <Widget>[]
        : switch (widget.page) {
            _Page.providers => providers(),
            _Page.models => models(),
            _Page.codex => codex(),
            _Page.workspace => workspaces(),
            _Page.general => general(),
            _Page.remote => remote(),
            _Page.mcp => mcp(),
            _Page.usage => usage(),
            _Page.storage => storage(),
            _ => preferences(),
          };
    return _SettingsFrame(
      title: widget.page.title(context),
      busy: saving || loading,
      trailing: refresh,
      body: PullRefresh(
        onRefresh: load,
        child: ListView(
          padding: EdgeInsets.fromLTRB(
            16,
            8,
            16,
            56 + MediaQuery.paddingOf(context).bottom,
          ),
          physics: const AlwaysScrollableScrollPhysics(),
          children: [
            for (final e in errors.entries)
              _Section(
                widget.page.sources.length > 1 ? sourceTitle(e.key) : '',
                [
                  _SettingItem(
                    explain(e.value),
                    onTap: load,
                    value: t('重试', 'Retry'),
                  ),
                ],
              ),
            if (loading && list.isEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 48),
                child: Text(
                  t('正在读取电脑设置…', 'Reading Host settings…'),
                  textAlign: TextAlign.center,
                  style: TextStyle(color: context.secondary),
                ),
              ),
            for (final item in list)
              IgnorePointer(ignoring: loading || saving, child: item),
          ],
        ),
      ),
    );
  }
}
