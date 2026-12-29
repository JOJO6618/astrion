part of '../ui/library.dart';

List<String> _lines(String text) => text
    .split('\n')
    .map((s) => s.trim())
    .where((s) => s.isNotEmpty)
    .toSet()
    .toList();
List<String> _membership(Object? old, String id, bool selected) {
  final current = strings(old).toSet();
  if (selected) {
    current.add(id);
  } else {
    current.remove(id);
  }
  return current.toList();
}

extension _Controls on _HostState {
  Widget toggle(
    String title,
    bool enabled,
    FutureOr<void> Function(bool)? onChange, {
    String? note,
  }) => _SettingItem(
    title,
    detail: note,
    trailing: PhoneSwitch(label: title, value: enabled, onChanged: onChange),
  );
  Widget flag(
    String key,
    String title, {
    _S source = _S.personal,
    String? note,
    String? warning,
  }) {
    final entry = values(source);
    return toggle(
      title,
      entry[key] == true,
      entry[key] is! bool
          ? null
          : (next) async {
              if (warning != null && !await approve(title, warning)) return;
              if (mounted) await patch(source, {key: next});
            },
      note: note,
    );
  }

  Widget choose(
    String key,
    String title,
    Map<String, String> options, {
    _S source = _S.personal,
    bool nullable = false,
    String? warning,
  }) {
    final value = str(values(source)[key]);
    return _SettingItem(
      title,
      value: options[value] ?? (value.isEmpty ? automatic : value),
      onTap: () async {
        final selected = await _selectSetting(
          context,
          title,
          options,
          selected: value,
        );
        if (selected == null || selected == value || !mounted) return;
        if (warning != null && !await approve(title, warning)) return;
        if (mounted) {
          await patch(source, {
            key: nullable && selected.isEmpty ? null : selected,
          });
        }
      },
    );
  }

  Widget edit(
    String key,
    String title, {
    _S source = _S.personal,
    int? min,
    int? max,
    int? limit,
    bool multiline = false,
    bool array = false,
    bool optional = true,
    bool secret = false,
    String? note,
    String? Function(String)? validate,
  }) {
    final data = values(source);
    final value = data[key];
    final initial = secret
        ? ''
        : array
        ? strings(value).join('\n')
        : value?.toString() ?? '';
    final present = data['${key}_set'] == true;
    final display = secret
        ? (present ? t('已配置', 'Configured') : t('未配置', 'Not set'))
        : initial.isEmpty
        ? t('未设置', 'Not set')
        : array
        ? '${strings(value).length}'
        : initial;
    return _SettingItem(
      title,
      value: display,
      onTap: () async {
        final result = await _editSetting(
          context,
          title,
          [
            _Field(
              'text',
              title,
              initial: initial,
              optional: optional,
              numeric: min != null,
              min: min,
              max: max,
              secret: secret,
              lines: multiline || array ? 7 : 1,
              limit: limit,
              validate: validate,
            ),
          ],
          note: secret
              ? t(
                  '只输入新密钥。留空并保存会清除现有密钥。',
                  'Enter a new key. Saving an empty field removes the current key.',
                )
              : note ?? (array ? t('每行一项', 'One per line') : null),
        );
        if (result == null || !mounted) return;
        final text = result['text']!;
        if (secret &&
            text.isEmpty &&
            (!present ||
                !await approve(
                  title,
                  t('清除当前密钥？', 'Remove the current key?'),
                ))) {
          return;
        }
        if (!secret && text == initial) return;
        if (mounted) {
          await patch(source, {
            key: array
                ? _lines(text)
                : min != null
                ? int.tryParse(text)
                : text,
          });
        }
      },
    );
  }

  Map<String, String> modelList({
    _S source = _S.personal,
    bool allowDefault = true,
  }) {
    final models = source == _S.chat
        ? row(raw(_S.chat)['data'])['models']
        : raw(_S.choices)['models'];
    final hidden = strings(prefs['hidden_models']).toSet();
    return {
      if (allowDefault) '': automatic,
      for (final m in rows(models))
        if (!hidden.contains(m['key']))
          str(m['key']): [
            str(m['name'], str(m['key'])),
            if (str(m['provider_name']).isNotEmpty) str(m['provider_name']),
          ].join(' · '),
    };
  }

  Widget model(
    String key,
    String title, {
    _S source = _S.personal,
    bool allowDefault = true,
  }) {
    final options = modelList(source: source, allowDefault: allowDefault);
    if (!options.keys.any((e) => e.isNotEmpty)) {
      return _SettingItem(title, value: t('没有可用模型', 'No models available'));
    }
    return choose(key, title, options, source: source);
  }

  Map<String, String> get strengths => {
    '': automatic,
    'low': t('低', 'Low'),
    'medium': t('中', 'Medium'),
    'high': t('高', 'High'),
    'xhigh': t('极高', 'Extra high'),
    'max': t('最高', 'Maximum'),
  };
  Map<String, String> get levels => {
    'low': t('低', 'Low'),
    'medium': t('中', 'Medium'),
    'high': t('高', 'High'),
  };
  List<Widget> preferences() {
    if (widget.page.sources.isNotEmpty &&
        !snapshots.containsKey(widget.page.sources.first)) {
      return [];
    }
    switch (widget.page) {
      case _Page.personal:
        return [
          _Section(t('个人偏好', 'Personal preferences'), [
            flag('enabled', t('启用个性化', 'Personalize responses')),
            choose('reply_language', t('回复语言', 'Response language'), {
              'auto': automatic,
              'zh-CN': '简体中文',
              'zh-TW': '繁體中文',
              'en': 'English',
              'ja': '日本語',
              'ko': '한국어',
              'es': 'Español',
              'fr': 'Français',
              'de': 'Deutsch',
              'pt': 'Português',
              'it': 'Italiano',
              'ru': 'Русский',
              'ar': 'العربية',
            }),
            edit('self_identify', t('助手名称', 'Assistant name'), limit: 20),
            edit('user_name', t('我的称呼', 'My name'), limit: 20),
            edit('profession', t('职业', 'Occupation'), limit: 20),
            flag('use_custom_names', t('使用自定义称呼', 'Use custom names')),
          ]),
          _Section(
            t('交流方式', 'Conversation'),
            [
              edit('tone', t('语气', 'Tone'), limit: 20),
              choose('communication_style', t('沟通风格', 'Style'), {
                'default': t('默认', 'Default'),
                'human_like': t('自然', 'Natural'),
                'auto': automatic,
              }),
              choose(
                'conversation_continuity',
                t('对话连贯性', 'Continuity'),
                levels,
              ),
              choose(
                'morality_level',
                t('道德约束', 'Ethical constraints'),
                levels,
              ),
              choose(
                'adult_content_restriction',
                t('成人内容限制', 'Adult content restrictions'),
                {'none': t('无', 'None'), ...levels},
              ),
              edit(
                'considerations',
                t('需要记住的事', 'Things to keep in mind'),
                multiline: true,
              ),
            ],
            footer: t(
              '这些偏好由电脑保存，新的对话会使用最新内容。',
              'These preferences are saved on your computer and applied to new conversations.',
            ),
          ),
        ];
      case _Page.appearance:
        return [
          _Section(
            t('消息', 'Messages'),
            [
              choose(
                'compact_message_display',
                t('系统消息显示', 'System messages'),
                {
                  'full': t('完整信息', 'Full'),
                  'brief': t('简略信息', 'Brief'),
                  'hidden': t('不显示', 'Hidden'),
                  'hide_all': t('全部隐藏', 'Hide all'),
                },
              ),
            ],
            footer: t(
              '与电脑同步。压缩摘要仍然可以展开。',
              'Synced with your computer. Compression summaries remain available.',
            ),
          ),
          _Section(t('电脑端外观', 'Computer appearance'), [
            choose('theme', t('主题', 'Theme'), {
              'classic': t('经典', 'Classic'),
              'light': t('浅色', 'Light'),
              'dark': t('深色', 'Dark'),
            }),
            choose('ui_locale', t('语言', 'Language'), {
              'zh-CN': '简体中文',
              'en-US': 'English',
            }),
            choose('display_currency', t('显示货币', 'Currency'), {
              'USD': 'USD',
              'CNY': 'CNY',
            }),
            choose('conversation_font_family', t('字体', 'Typeface'), {
              'serif': t('衬线', 'Serif'),
              'sans-serif': t('无衬线', 'Sans serif'),
            }),
            edit(
              'conversation_font_size',
              t('字号', 'Text size'),
              min: 13,
              max: 24,
              optional: false,
            ),
            choose('block_display_mode', t('工具块显示', 'Tool layout'), {
              'traditional': t('传统', 'Classic'),
              'stacked': t('堆叠', 'Stacked'),
              'minimal': t('极简', 'Minimal'),
            }),
            flag('stacked_hide_borders', t('隐藏堆叠边框', 'Hide stacked borders')),
            flag(
              'minimal_expand_height_limited',
              t('限制展开高度', 'Limit expanded height'),
            ),
            flag(
              'group_sidebar_by_workspace',
              t('按工作区分组', 'Group by workspace'),
            ),
            flag('show_status_avatar', t('显示状态头像', 'Show status avatar')),
            flag('show_git_status_bar', t('显示 Git 状态栏', 'Show Git status bar')),
            flag(
              'auto_open_terminal_panel',
              t('自动打开终端面板', 'Open terminal automatically'),
            ),
            flag(
              'quick_dock_auto_expand',
              t('自动展开快捷栏', 'Expand shortcuts automatically'),
            ),
            flag(
              'preview_auto_open',
              t('自动打开预览', 'Open previews automatically'),
            ),
            flag(
              'edit_summary_live_display',
              t('实时显示编辑摘要', 'Live edit summaries'),
            ),
            flag('file_preview_auto_wrap', t('预览自动换行', 'Wrap file previews')),
          ]),
        ];
      case _Page.chat:
        return [
          _Section(t('新 Chat 对话', 'New chats'), [
            model(
              'chat_default_model',
              t('默认模型', 'Default model'),
              source: _S.chat,
              allowDefault: false,
            ),
            flag(
              'chat_default_thinking_mode',
              t('默认思考', 'Thinking'),
              source: _S.chat,
            ),
            choose(
              'chat_default_reasoning_effort',
              t('推理强度', 'Reasoning effort'),
              strengths,
              source: _S.chat,
              nullable: true,
            ),
            flag(
              'chat_network_enabled',
              t('默认联网', 'Network access'),
              source: _S.chat,
            ),
            edit(
              'chat_deep_compress_trigger_tokens',
              t('深度压缩阈值', 'Compression threshold'),
              min: 1000,
              max: 2000000,
              source: _S.chat,
              optional: false,
            ),
            edit(
              'chat_instructions',
              t('自定义指令', 'Custom instructions'),
              multiline: true,
              limit: 20000,
              source: _S.chat,
            ),
          ]),
        ];
      case _Page.defaults:
        return [
          _Section(t('新 Agent 对话', 'New Agent conversations'), [
            model(
              'default_model',
              t('默认模型', 'Default model'),
              allowDefault: false,
            ),
            choose('default_run_mode', t('思考模式', 'Thinking mode'), {
              '': automatic,
              'fast': t('快速', 'Fast'),
              'thinking': t('思考', 'Thinking'),
            }, nullable: true),
            choose(
              'default_reasoning_effort',
              t('推理强度', 'Reasoning effort'),
              strengths,
              nullable: true,
            ),
          ]),
        ];
      case _Page.tools:
        return tools();
      case _Page.search:
        return [
          _Section(t('搜索', 'Search'), [
            choose('search_provider', t('搜索服务', 'Search service'), {
              'tavily': 'Tavily',
              'bocha': 'Bocha',
              'exa': 'Exa',
              'parallel': 'Parallel',
              'searxng': 'SearXNG',
            }),
            choose(
              'webpage_extract_provider',
              t('网页提取', 'Extraction service'),
              {
                'jina': 'Jina',
                'tavily': 'Tavily',
                'exa': 'Exa',
                'parallel': 'Parallel',
              },
            ),
            flag(
              'webpage_direct_extract_enabled',
              t('允许直接提取网页', 'Allow direct extraction'),
            ),
            edit(
              'webpage_direct_extract_domains',
              t('直接提取域名', 'Direct extraction domains'),
              array: true,
            ),
          ]),
          _Section(
            t('连接凭证', 'Credentials'),
            [
              for (final name in ['Tavily', 'Bocha', 'Exa', 'Parallel', 'Jina'])
                edit(
                  '${name.toLowerCase()}_api_key',
                  '$name API Key',
                  secret: true,
                  limit: 512,
                ),
              edit(
                'searxng_base_url',
                t('SearXNG 地址', 'SearXNG URL'),
                limit: 512,
              ),
            ],
            footer: t(
              '密钥保存在电脑端。已有密钥不会显示在手机页面。',
              'The computer stores keys. Existing keys are not displayed.',
            ),
          ),
        ];
      case _Page.files:
        return [
          _Section(t('上传', 'Uploads'), [
            choose('image_compression', t('图片压缩', 'Image compression'), {
              'original': t('原图', 'Original'),
              '1080p': '1080p',
              '720p': '720p',
              '540p': '540p',
            }),
          ]),
        ];
      case _Page.memory:
        return [
          _Section(t('工作区记忆', 'Workspace memory'), [
            flag(
              'recent_conversations_prompt_enabled',
              t('注入最近对话', 'Include recent conversations'),
            ),
            edit(
              'recent_conversations_prompt_limit',
              t('对话数量', 'Conversation count'),
              min: 1,
              max: 30,
              optional: false,
            ),
            edit(
              'project_memory_inject_limit',
              t('记忆注入上限', 'Memory limit'),
              min: 5,
              max: 100000,
              note: t('留空可取消上限。', 'Leave blank for no limit.'),
            ),
          ]),
          _Section(t('上下文压缩', 'Context compression'), [
            flag(
              'adaptive_compress_enabled',
              t('自适应压缩', 'Adaptive compression'),
            ),
            flag(
              'auto_shallow_compress_enabled',
              t('自动浅压缩', 'Automatic light compression'),
            ),
            flag(
              'auto_deep_compress_enabled',
              t('自动深度压缩', 'Automatic deep compression'),
            ),
            edit(
              'shallow_compress_trigger_tokens',
              t('浅压缩阈值', 'Light threshold'),
              min: 1000,
              max: 2000000,
              optional: false,
            ),
            edit(
              'deep_compress_trigger_tokens',
              t('深度压缩阈值', 'Deep threshold'),
              min: 1000,
              max: 2000000,
              optional: false,
            ),
            edit(
              'shallow_compress_keep_recent_tools',
              t('保留最近的工具调用', 'Recent tool calls to keep'),
              min: 0,
              max: 500,
              optional: false,
            ),
            edit(
              'shallow_compress_keep_user_turn_tools',
              t('每轮保留工具数', 'Tools per turn'),
              min: 0,
              max: 50,
              optional: false,
            ),
            edit(
              'shallow_compress_max_replace_per_round',
              t('每次压缩的工具数上限', 'Maximum tools per pass'),
              min: 1,
              max: 200,
              optional: false,
            ),
            edit(
              'shallow_compress_trigger_tool_calls_interval',
              t('工具调用间隔', 'Tool call interval'),
              min: 1,
              max: 200,
              optional: false,
            ),
          ]),
        ];
      case _Page.browser:
        final sites = raw(_S.sites);
        return [
          _Section(t('电脑浏览器', 'Host browser'), [
            flag(
              'browser_tools_default',
              t('默认启用浏览器工具', 'Enable browser tools by default'),
            ),
            flag(
              'browser_auto_open',
              t('自动打开浏览器', 'Open browser automatically'),
            ),
            edit(
              'browser_download_dir',
              t('下载目录', 'Download folder'),
              limit: 1024,
            ),
          ]),
          if (sites.isNotEmpty)
            _Section(t('已授权网站', 'Allowed sites'), [
              if (sites['supported'] != true)
                _SettingItem(
                  t(
                    '当前电脑不支持网站授权管理',
                    'Site permissions unavailable on this Host',
                  ),
                )
              else if (rows(sites['sites']).isEmpty)
                _SettingItem(t('没有长期授权的网站', 'No sites with permanent access'))
              else
                for (final site in rows(sites['sites']))
                  _SettingItem(
                    str(site['site']),
                    value: t('撤销', 'Revoke'),
                    onTap: () async {
                      if (await approve(
                        t('撤销此网站的权限？', 'Revoke site access?'),
                        str(site['site']),
                      )) {
                        await action(
                          _S.sites,
                          _S.sites.endpoint,
                          method: 'DELETE',
                          body: {'site': site['site']},
                        );
                      }
                    },
                  ),
            ]),
        ];
      case _Page.computer:
        return [
          _Section(t('在电脑上的 Astrion 中管理', 'Manage in Astrion on your computer'), [
            _SettingItem(
              t('电脑操作', 'Computer use'),
              icon: 'computer-use',
              detail: t(
                '屏幕录制、辅助功能与控制授权需要电脑的系统权限面板。',
                'Screen recording, accessibility and control permissions require your computer’s system settings.',
              ),
            ),
            _SettingItem(
              t('快捷对话', 'Quick Chat'),
              icon: 'zap',
              detail: t(
                '全局快捷键、默认工作区和唤起方式保存在桌面应用中。',
                'Global shortcuts and Quick Chat defaults are saved by the desktop app.',
              ),
            ),
            _SettingItem(
              t('桌面语音输入', 'Desktop dictation'),
              icon: 'mic',
              detail: t(
                'Mac 上的识别引擎与麦克风权限由桌面端管理，手机权限由系统管理。',
                'The Mac manages desktop speech recognition. Phone permissions are controlled by the mobile OS.',
              ),
            ),
          ]),
        ];
      default:
        return agents();
    }
  }
}
