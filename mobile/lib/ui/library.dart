import 'dart:async';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart'
    show PaintingContext, RenderStack, StackParentData;
import 'package:flutter/services.dart';
import 'package:url_launcher/url_launcher.dart' show LaunchMode, launchUrl;
import '../data/wire.dart' show str, row, rows, strings, pathPart;
import '../settings/app_icon_picker.dart';
import '../settings/app_icons.dart';
import '../settings/host_settings.dart';
import '../updates/controller.dart';
import '../updates/surface.dart';
import '../data/session.dart' show deviceStorage;
import '../data/conversations.dart';
import 'navigation.dart';
import 'phone_switch.dart';
import 'floating_menu.dart';
import 'ios_surface.dart';
import 'style.dart';
import 'editor.dart';

part 'conversation_controls.dart';
part 'context_usage.dart';
part '../settings/screen.dart';
part '../settings/agents.dart';
part '../settings/mcp.dart';
part '../settings/settings_sheet.dart';
part '../settings/widgets.dart';
part '../settings/preferences.dart';
part '../settings/providers.dart';
part '../settings/system.dart';
part '../settings/statistics.dart';
part '../settings/updates.dart';

class Appearance extends ChangeNotifier {
  static const store = deviceStorage;
  ThemeMode mode = ThemeMode.system;
  Locale? locale;
  bool pinned = false;
  bool showChat = true;
  bool reduced = false;
  bool haptic = true;
  bool foldWork = true;
  bool mediaPages = false;
  int _edit = 0;
  Future<void> load() async {
    final before = _edit;
    try {
      final value = (await store.read(key: 'mobile.appearance.v1'))?.split('/');
      if (value == null || before != _edit || value.length < 5) return;
      mode = ThemeMode.values.firstWhere(
        (m) => m.name == value.first,
        orElse: () => ThemeMode.system,
      );
      locale = value[1].isEmpty ? null : Locale(value[1]);
      pinned = value[2] == '1';
      reduced = value[3] == '1';
      haptic = value[4] == '1';
      foldWork = value.length < 6 || value[5] == '1';
      mediaPages = value.length > 6 && value[6] == '1';
      showChat = value.length < 8 || value[7] == '1';
      notifyListeners();
    } catch (_) {
      /* Keep system defaults when secure storage is locked. */
    }
  }

  Future<void> change({
    ThemeMode? theme,
    String? language,
    bool? pin,
    bool? chat,
    bool? less,
    bool? vibration,
    bool? fold,
    bool? pages,
  }) async {
    ++_edit;
    mode = theme ?? mode;
    if (language != null) locale = language.isEmpty ? null : Locale(language);
    pinned = pin ?? pinned;
    showChat = chat ?? showChat;
    reduced = less ?? reduced;
    haptic = vibration ?? haptic;
    foldWork = fold ?? foldWork;
    mediaPages = pages ?? mediaPages;
    notifyListeners();
    try {
      await store.write(
        key: 'mobile.appearance.v1',
        value: [
          mode.name,
          locale?.languageCode ?? '',
          pinned ? '1' : '0',
          reduced ? '1' : '0',
          haptic ? '1' : '0',
          foldWork ? '1' : '0',
          mediaPages ? '1' : '0',
          showChat ? '1' : '0',
        ].join('/'),
      );
    } catch (_) {
      /* The current session still uses the chosen appearance. */
    }
  }
}

String displayModel(Conversations c, BuildContext context) =>
    c.models.where((m) => m.key == c.model).firstOrNull?.name ??
    c.model ??
    context.tr('模型', 'Model');

Future<void> providerSettings(
  BuildContext context,
  Conversations c, {
  bool models = false,
}) async {
  await _openSettings<void>(
    context,
    (_) => _HostPage(c, models ? _Page.models : _Page.providers),
  );
}

Future<void> settingsSheet(
  BuildContext context,
  Conversations c,
  Appearance appearance,
  VoidCallback exit,
  bool enabled,
  Future<bool> Function(bool) notifications,
) async {
  await _openSettings(
    context,
    (ctx) => StatefulBuilder(
      builder: (ctx, update) => _SettingsFrame(
        title: ctx.tr('设置', 'Settings'),
        body: SingleChildScrollView(
          padding: EdgeInsets.fromLTRB(
            16,
            8,
            16,
            8 + MediaQuery.paddingOf(ctx).bottom,
          ),
          child: _SettingsContent(
            children: [
              Row(
                children: [
                  const CurrentAppIcon(52),
                  const SizedBox(width: 14),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          c.remote.deviceName,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            fontWeight: FontWeight.w600,
                            fontSize: 17,
                          ),
                        ),
                        Text(
                          c.remote.origin,
                          style: TextStyle(color: ctx.secondary, fontSize: 13),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ],
                    ),
                  ),
                ],
              ),
              _SettingsLabel(ctx.tr('这台手机', 'This phone')),
              _Group(
                children: [
                  MenuRow(
                    CupertinoIcons.desktopcomputer,
                    c.remote.deviceId == 'host'
                        ? ctx.tr('退出登录', 'Sign out')
                        : ctx.tr('切换电脑', 'Switch computer'),
                    () {
                      _SettingsPanel.of(ctx).close();
                      exit();
                    },
                    arrow: true,
                  ),
                  _Switch(
                    'bell',
                    ctx.tr('任务通知', 'Task notifications'),
                    enabled,
                    (next) async {
                      final status = await notifications(next);
                      if (ctx.mounted) update(() => enabled = status);
                    },
                    note: ctx.tr(
                      '系统会安排后台检查。重新打开应用可立即同步。',
                      'The system schedules background checks. Reopen to sync now.',
                    ),
                  ),
                  _Switch(
                    'message-circle-more',
                    ctx.tr('显示 Chat 模式', 'Show Chat mode'),
                    appearance.showChat,
                    (v) => update(() {
                      appearance.change(chat: v);
                    }),
                  ),
                  if (appearance.showChat)
                    _Switch(
                      'pin',
                      ctx.tr('在底部固定 Agent', 'Pin Agent to dock'),
                      appearance.pinned,
                      (v) => update(() {
                        appearance.change(pin: v);
                      }),
                    ),
                ],
              ),
              const SizedBox(height: 12),
              _Group(
                children: [
                  Builder(
                    builder: (origin) => MenuRow(
                      CupertinoIcons.circle_lefthalf_fill,
                      ctx.tr('外观', 'Appearance'),
                      () async {
                        final choice = await _quickSetting(
                          origin,
                          ctx.tr('外观', 'Appearance'),
                          {
                            'system': ctx.tr('跟随系统', 'System'),
                            'light': ctx.tr('浅色', 'Light'),
                            'dark': ctx.tr('深色', 'Dark'),
                          },
                          appearance.mode.name,
                          CupertinoIcons.circle,
                        );
                        if (choice == null || !ctx.mounted) return;
                        appearance.change(
                          theme: ThemeMode.values.byName(choice),
                        );
                        update(() {});
                      },
                      value: switch (appearance.mode) {
                        ThemeMode.system => ctx.tr('系统', 'System'),
                        ThemeMode.dark => ctx.tr('深色', 'Dark'),
                        _ => ctx.tr('浅色', 'Light'),
                      },
                      arrow: true,
                    ),
                  ),
                  Builder(
                    builder: (origin) {
                      final choices = {
                        'gallery': ctx.tr('横向画廊', 'Horizontal gallery'),
                        'pages': ctx.tr('单张翻页', 'One per page'),
                      };
                      final selected = appearance.mediaPages
                          ? 'pages'
                          : 'gallery';
                      final title = ctx.tr('多图展示方式', 'Multiple images');
                      return MenuRow(
                        CupertinoIcons.photo_on_rectangle,
                        title,
                        () async {
                          final choice = await _quickSetting(
                            origin,
                            title,
                            choices,
                            selected,
                            CupertinoIcons.photo,
                          );
                          if (choice == null || !ctx.mounted) return;
                          appearance.change(pages: choice == 'pages');
                          update(() {});
                        },
                        value: choices[selected]!,
                        arrow: true,
                      );
                    },
                  ),
                  MenuRow(
                    CupertinoIcons.square_grid_2x2,
                    ctx.tr('应用图标', 'App icon'),
                    () => _openSettings<void>(
                      ctx,
                      (context) => _SettingsFrame(
                        title: context.tr('应用图标', 'App icon'),
                        body: const AppIconPicker(),
                      ),
                    ),
                    arrow: true,
                  ),
                  Builder(
                    builder: (origin) => MenuRow(
                      CupertinoIcons.globe,
                      ctx.tr('语言', 'Language'),
                      () async {
                        final choice = await _quickSetting(
                          origin,
                          ctx.tr('语言', 'Language'),
                          {
                            '': ctx.tr('跟随系统', 'System'),
                            'zh': '简体中文',
                            'en': 'English',
                          },
                          appearance.locale?.languageCode ?? '',
                          CupertinoIcons.globe,
                        );
                        if (choice == null || !ctx.mounted) return;
                        appearance.change(language: choice);
                        update(() {});
                      },
                      value: switch (appearance.locale?.languageCode) {
                        'zh' => '简体中文',
                        'en' => 'English',
                        _ => ctx.tr('系统', 'System'),
                      },
                      arrow: true,
                    ),
                  ),
                  if (updates.supported)
                    ListenableBuilder(
                      listenable: updates,
                      builder: (context, _) => MenuRow(
                        CupertinoIcons.refresh,
                        ctx.tr('软件更新', 'Software update'),
                        () => openUpdateSettings(ctx),
                        value: updates.available == null
                            ? updates.version
                            : '●  ${updates.available!.version}',
                        arrow: true,
                      ),
                    ),
                  _Switch(
                    'layers',
                    ctx.tr('完成后折叠工作过程', 'Collapse work when finished'),
                    appearance.foldWork,
                    (v) => update(() {
                      appearance.change(fold: v);
                    }),
                  ),
                  _Switch(
                    'eye',
                    ctx.tr('减弱动态效果', 'Reduce motion'),
                    appearance.reduced,
                    (v) => update(() {
                      appearance.change(less: v);
                    }),
                  ),
                  _Switch(
                    'zap',
                    ctx.tr('触感反馈', 'Haptics'),
                    appearance.haptic,
                    (v) => update(() {
                      appearance.change(vibration: v);
                    }),
                  ),
                ],
              ),
              _SettingsIndex(c),
              const SizedBox(height: 26),
              Text(
                'Astrion Remote   ${updates.supported ? updates.version : '1.0.0'}',
                style: TextStyle(color: ctx.secondary, fontSize: 13),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}

// Scroll the existing display list. The native switches follow their anchors
// during composition, independently of the labels and group backgrounds.
class _SettingsContent extends RepaintBoundary {
  _SettingsContent({required List<Widget> children})
    : super(child: Column(children: children));
}

class _Switch extends StatelessWidget {
  const _Switch(this.icon, this.label, this.isOn, this.changed, {this.note});
  final String label, icon;
  final String? note;
  final bool isOn;
  final FutureOr<void> Function(bool) changed;
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Row(
          children: [
            WebIcon.named(icon, size: 20, color: context.ink),
            const SizedBox(width: 13),
            Expanded(
              child: Text(
                label,
                style: TextStyle(
                  fontSize: 16,
                  color: context.ink,
                  height: 1.24,
                ),
              ),
            ),
            PhoneSwitch(label: label, value: isOn, onChanged: changed),
          ],
        ),
        if (note != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(33, 3, 4, 4),
            child: Text(
              note!,
              style: TextStyle(
                color: context.secondary,
                fontSize: 12,
                height: 1.4,
              ),
            ),
          ),
      ],
    ),
  );
}

class _Group extends StatelessWidget {
  const _Group({required this.children});
  final List<Widget> children;
  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.cell,
      borderRadius: BorderRadius.circular(22),
    ),
    child: Column(
      children: [
        for (final (i, child) in children.indexed) ...[
          if (i > 0)
            Divider(height: 1, thickness: .5, indent: 14, color: context.wash),
          child,
        ],
      ],
    ),
  );
}

Future<void> workspacesSheet(
  BuildContext context,
  Conversations c,
  VoidCallback before, {
  bool fromWelcome = false,
}) async {
  final owner = c.modelOwner;
  final offerChat = fromWelcome && c.showChat;
  final id = await panel<String>(
    context,
    context.tr('工作区', 'Workspaces'),
    (ctx) => ListView(
      shrinkWrap: true,
      padding: const EdgeInsets.symmetric(horizontal: 12),
      children: [
        if (offerChat)
          ListTile(
            leading: const WebIcon(CupertinoIcons.chat_bubble),
            title: const Text('Chat'),
            trailing: c.lane == Lane.chat
                ? WebIcon(CupertinoIcons.checkmark, color: context.tint)
                : null,
            onTap: () => Navigator.pop(ctx, ''),
          ),
        if (c.workspaces.isEmpty)
          Padding(
            padding: const EdgeInsets.all(20),
            child: Text(
              context.tr(
                '请先在电脑端添加工作区',
                'Add a workspace on your computer first.',
              ),
            ),
          ),
        for (final w in c.workspaces)
          ListTile(
            leading: const WebIcon(CupertinoIcons.folder),
            title: Text(w.name),
            subtitle: Text(
              w.path,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            trailing:
                (!offerChat || c.lane == Lane.agent) && w.id == c.workspaceId
                ? WebIcon(CupertinoIcons.checkmark, color: context.tint)
                : null,
            onTap: () => Navigator.pop(ctx, w.id),
          ),
      ],
    ),
    expandable: c.workspaces.length + (offerChat ? 1 : 0) > 4,
  );
  if (id != null && context.mounted && identical(c.modelOwner, owner)) {
    if (id.isEmpty && offerChat) {
      await c.switchWelcomeChat();
      return;
    }
    if (!fromWelcome) before();
    await c.switchWorkspace(id, fromWelcome: fromWelcome);
  }
}

Future<void> activitySheet(
  BuildContext context,
  Conversations c,
  ValueChanged<ThreadInfo> open,
) async {
  final item = await panel<ThreadInfo>(
    context,
    context.tr('任务动态', 'Activity'),
    (ctx) => ListenableBuilder(
      listenable: c,
      builder: (ctx, _) => ListView(
        shrinkWrap: true,
        children: [
          if (c.visibleTasks.isEmpty)
            Padding(
              padding: const EdgeInsets.all(26),
              child: Center(child: Text(context.tr('暂无任务', 'No tasks yet'))),
            ),
          for (final t in c.visibleTasks)
            ListTile(
              leading: t.waiting
                  ? WebIcon(CupertinoIcons.question_circle, color: ctx.tint)
                  : t.running
                  ? const WaitPulse()
                  : t.status == 'failed'
                  ? WebIcon(
                      CupertinoIcons.exclamationmark_circle,
                      color: ctx.secondary,
                    )
                  : const WebIcon(CupertinoIcons.checkmark_circle),
              title: Text(
                t.title.isEmpty ? t.lane.name : t.title,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
              ),
              subtitle: Text(
                [
                  if (t.workspaceName.isNotEmpty) t.workspaceName,
                  t.waiting
                      ? ctx.tr('等待处理', 'Waiting for you')
                      : t.running
                      ? ctx.tr('运行中', 'Running')
                      : t.status,
                ].join('   '),
              ),
              onTap: () => Navigator.pop(ctx, t.thread),
            ),
        ],
      ),
    ),
    expandable: c.visibleTasks.length > 4,
  );
  if (item != null && context.mounted) open(item);
}

class Explore extends StatelessWidget {
  const Explore({
    super.key,
    required this.query,
    required this.top,
    required this.bottom,
    required this.c,
    required this.select,
    required this.pin,
    required this.workspaces,
    required this.tasks,
    required this.settings,
    required this.history,
    required this.connect,
  });
  final double top, bottom;
  final Conversations c;
  final ValueChanged<TabPage> select;
  final ValueChanged<Rect?> pin;
  final VoidCallback workspaces, tasks, settings, history, connect;
  final String query;
  @override
  Widget build(BuildContext context) {
    final entries =
        <({String title, IconData icon, Color color, VoidCallback action})>[
              (
                title: 'Agent',
                icon: Icons.terminal_rounded,
                color: const Color(0xff275eff),
                action: () => select(TabPage.agent),
              ),
              (
                title: context.tr('工作区', 'Workspaces'),
                icon: CupertinoIcons.folder_fill,
                color: const Color(0xff4bbaf4),
                action: workspaces,
              ),
              (
                title: context.tr('聊天记录', 'History'),
                icon: CupertinoIcons.chat_bubble_2_fill,
                color: const Color(0xffe2962b),
                action: history,
              ),
              (
                title: context.tr('任务动态', 'Activity'),
                icon: CupertinoIcons.clock_fill,
                color: const Color(0xff733fe2),
                action: tasks,
              ),
              (
                title: 'Asta',
                icon: CupertinoIcons.burst_fill,
                color: const Color(0xff8a77d4),
                action: () => select(TabPage.asta),
              ),
              (
                title: c.remote.deviceId == 'host'
                    ? context.tr('退出登录', 'Sign out')
                    : context.tr('设备', 'Computers'),
                icon: CupertinoIcons.desktopcomputer,
                color: const Color(0xff16b998),
                action: connect,
              ),
              if (c.lane != Lane.asta)
                (
                  title: context.tr('模型', 'Models'),
                  icon: CupertinoIcons.slider_horizontal_3,
                  color: const Color(0xff9b62ff),
                  action: () => chooseModel(context, c),
                ),
              (
                title: context.tr('设置', 'Settings'),
                icon: CupertinoIcons.gear_alt_fill,
                color: context.secondary,
                action: settings,
              ),
            ]
            .where(
              (e) => e.title.toLowerCase().contains(query.trim().toLowerCase()),
            )
            .toList();
    return GridView.builder(
      padding: EdgeInsets.fromLTRB(22, top, 22, bottom),
      itemCount: entries.length,
      gridDelegate: const SliverGridDelegateWithFixedCrossAxisCount(
        crossAxisCount: 2,
        mainAxisSpacing: 15,
        crossAxisSpacing: 15,
        mainAxisExtent: 110,
      ),
      itemBuilder: (context, i) {
        final item = entries[i];
        return Tap(
          onTap: item.action,
          onHold: item.title == 'Agent' && c.showChat
              ? () => pin(menuBounds(context))
              : null,
          scale: .965,
          child: Glass(
            blur: 0,
            opacity: .84,
            radius: 23,
            child: Padding(
              padding: const EdgeInsets.all(18),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Text(
                    item.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 16,
                      fontWeight: FontWeight.w500,
                    ),
                  ),
                  WebIcon(item.icon, color: item.color, size: 24),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}
