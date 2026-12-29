import 'dart:convert';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:share_plus/share_plus.dart';
import '../data/conversations.dart';
import 'library.dart' show providerSettings;
import 'model_picker.dart';
import 'style.dart';
import 'floating_menu.dart';
import 'ios_surface.dart';

Future<void> copyText(BuildContext context, String text) async {
  await Clipboard.setData(ClipboardData(text: text));
  if (context.mounted) hint(context, context.tr('已复制', 'Copied'));
}

void shareText(BuildContext context, String text) {
  final size = MediaQuery.sizeOf(context);
  SharePlus.instance.share(
    ShareParams(
      text: text,
      sharePositionOrigin: Rect.fromCenter(
        center: size.center(Offset.zero),
        width: 1,
        height: 1,
      ),
    ),
  );
}

Future<String?> inputText(
  BuildContext context,
  String title,
  String text, {
  String? button,
  bool short = false,
}) async {
  var entry = text;
  return panel<String>(
    context,
    title,
    (ctx) => SingleChildScrollView(
      padding: const EdgeInsets.all(16),
      child: Column(
        children: [
          TextFormField(
            initialValue: text,
            autofocus: true,
            maxLines: short ? 1 : 9,
            minLines: short ? 1 : 3,
            style: TextStyle(fontSize: 17, color: context.ink),
            onChanged: (v) => entry = v,
            onFieldSubmitted: short
                ? (v) {
                    if (v.trim().isNotEmpty) Navigator.pop(ctx, v.trim());
                  }
                : null,
            decoration: InputDecoration(
              filled: true,
              fillColor: context.wash,
              border: OutlineInputBorder(
                borderRadius: BorderRadius.circular(20),
                borderSide: BorderSide.none,
              ),
            ),
          ),
          const SizedBox(height: 14),
          SizedBox(
            width: double.infinity,
            child: FilledButton(
              style: FilledButton.styleFrom(
                minimumSize: const Size(50, 48),
                backgroundColor: context.ink,
                foregroundColor: context.paper,
              ),
              onPressed: () {
                if (entry.trim().isNotEmpty) Navigator.pop(ctx, entry.trim());
              },
              child: Text(button ?? context.tr('保存', 'Save')),
            ),
          ),
        ],
      ),
    ),
  );
}

Future<void> messageOptions(
  BuildContext context,
  Conversations c,
  ChatItem item,
  VoidCallback speak, {
  Rect? source,
  VoidCallback? menuClosed,
}) async {
  final editable =
      c.lane == Lane.chat &&
      !c.running &&
      item.messageId != null &&
      !item.optimistic;
  final items = [
    MenuChoice('copy', CupertinoIcons.doc_on_doc, context.tr('复制', 'Copy')),
    MenuChoice(
      'select',
      CupertinoIcons.text_cursor,
      context.tr('选择文本', 'Select text'),
    ),
    MenuChoice('share', CupertinoIcons.share, context.tr('分享', 'Share')),
    MenuChoice(
      'speak',
      CupertinoIcons.speaker_2,
      context.tr('朗读', 'Read aloud'),
    ),
    if (editable)
      MenuChoice(
        'edit',
        CupertinoIcons.pencil,
        context.tr('编辑原消息', 'Edit message'),
      ),
    if (editable && item.role == 'user')
      MenuChoice(
        'resend',
        CupertinoIcons.arrow_turn_up_right,
        context.tr('编辑后重新发送', 'Edit and resend'),
      ),
    if (item.canRegenerate && c.canSend)
      MenuChoice(
        'regenerate',
        CupertinoIcons.refresh,
        context.tr('重新生成', 'Regenerate'),
      ),
  ];
  Widget options(BuildContext ctx) => menuChoices(ctx, items);
  final action = await (IosSurface.available
      ? nativeMenu(context, source ?? menuBounds(context), items)
      : source == null
      ? panel<String>(
          context,
          context.tr('消息', 'Message'),
          (ctx) => SingleChildScrollView(child: options(ctx)),
        )
      : cornerMenu<String>(context, '', source, options, inline: true));
  menuClosed?.call();
  if (!context.mounted) return;
  switch (action) {
    case 'copy':
      await copyText(context, item.text);
    case 'select':
      await panel<void>(
        context,
        context.tr('选择文本', 'Select text'),
        (ctx) => SingleChildScrollView(
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
          child: SelectableText(
            item.text,
            style: const TextStyle(fontSize: 17, height: 1.5),
          ),
        ),
      );
    case 'share':
      shareText(context, item.text);
    case 'speak':
      speak();
    case 'regenerate':
      await c.regenerate(item);
    case 'resend':
    case 'edit':
      final resend = action == 'resend';
      final value = await inputText(
        context,
        context.tr('编辑消息', 'Edit message'),
        item.text,
        button: resend ? context.tr('发送', 'Send') : null,
      );
      if (value != null && context.mounted) {
        await c.edit(item, value, resend: resend);
      }
  }
}

String effortLabel(BuildContext context, String? key) => switch (key) {
  'minimal' => context.tr('最低', 'Minimal'),
  'low' => context.tr('低', 'Low'),
  'medium' => context.tr('中', 'Medium'),
  'high' => context.tr('高', 'High'),
  'xhigh' || 'extra_high' => context.tr('极高', 'Extra high'),
  'max' => context.tr('最高', 'Max'),
  'none' => context.tr('关闭', 'None'),
  null || '' => context.tr('默认', 'Default'),
  _ => key,
};

Future<void> chooseModel(BuildContext context, Conversations c) async {
  final manage = await showModelPicker(context, c);
  if (manage != null && context.mounted) {
    await providerSettings(context, c, models: manage);
  }
}

Future<void> openPlanFile(
  BuildContext context,
  Conversations c,
  PendingAction action,
) async {
  final id = c.conversationId;
  final owner = c.modelOwner;
  final path = action.planPath!
      .replaceFirst(RegExp(r'^/workspace/'), '')
      .replaceFirst(RegExp(r'^\./'), '');
  bool current() =>
      identical(owner, c.modelOwner) &&
      c.lane == Lane.agent &&
      c.workspaceId == action.workspaceId &&
      c.taskId == action.taskId &&
      c.pending.any(
        (p) => p.id == action.id && p.kind == 'plan' && p.stamp == action.stamp,
      );
  if (id == null ||
      !current() ||
      c.offline ||
      c.cached ||
      !path.startsWith('.astrion/plan/') ||
      !path.toLowerCase().endsWith('.md') ||
      path.contains('\\') ||
      path.split('/').contains('..')) {
    hint(context, context.tr('计划文件不可用', 'Plan file unavailable'));
    return;
  }
  final file = ChatFile(
    name: path.split('/').last,
    mime: 'text/markdown',
    workspaceId: action.workspaceId,
    url: Uri(
      path: '/api/file/content',
      queryParameters: {'path': path, 'conversation_id': id},
    ).toString(),
  );
  final loaded = c
      .download(file)
      .then((bytes) => utf8.decode(bytes, allowMalformed: true));
  await panel<void>(
    context,
    context.tr('完整计划文件', 'Full plan file'),
    (ctx) => FutureBuilder<String>(
      future: loaded,
      builder: (ctx, result) {
        if (result.connectionState != ConnectionState.done) {
          return const Center(heightFactor: 3, child: WaitPulse());
        }
        final text = result.data;
        final valid =
            current() &&
            text != null &&
            text.startsWith(action.planPrefix!) &&
            text.length > action.planPrefix!.length;
        return SingleChildScrollView(
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 12),
          child: SelectableText(
            valid
                ? text
                : ctx.tr(
                    '计划已变化或暂时无法读取，请在电脑端核对。',
                    'The plan changed or is unavailable. Check it on the computer.',
                  ),
          ),
        );
      },
    ),
  );
}
