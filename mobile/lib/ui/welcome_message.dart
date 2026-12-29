import 'package:flutter/cupertino.dart';

import 'style.dart';
import 'welcome_copy.dart';

class WelcomeMessage extends StatelessWidget {
  const WelcomeMessage({
    super.key,
    required this.choice,
    required this.name,
    required this.short,
    this.workspace,
    this.chat = false,
    this.onPickWorkspace,
  });

  final WelcomeChoice choice;
  final String name;
  final bool short;
  final bool chat;
  final String? workspace;
  final VoidCallback? onPickWorkspace;

  static const headingStyle = TextStyle(
    fontSize: 19,
    fontWeight: FontWeight.w500,
    height: 1.5,
  );

  static TextStyle questionStyle(BuildContext context) => TextStyle(
    fontSize: 17.5,
    color: context.ink.withValues(alpha: .7),
    height: 1.45,
  );

  @override
  Widget build(BuildContext context) {
    final zh = context.zh;
    final label = workspace?.trim() ?? '';
    final style = questionStyle(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 22),
      child: LayoutBuilder(
        builder: (context, constraints) {
          // Match Text's inherited font, accessibility settings and actual
          // available width. Measure the sentence, not just the inserted name.
          bool fits(String text, TextStyle type) {
            var effective = DefaultTextStyle.of(context).style.merge(type);
            if (MediaQuery.boldTextOf(context)) {
              effective = effective.merge(
                const TextStyle(fontWeight: FontWeight.bold),
              );
            }
            final painter = TextPainter(
              text: TextSpan(text: text, style: effective),
              maxLines: 1,
              textDirection: Directionality.of(context),
              textScaler: MediaQuery.textScalerOf(context),
              locale: Localizations.localeOf(context),
            )..layout(maxWidth: constraints.maxWidth);
            final ok = !painter.didExceedMaxLines;
            painter.dispose();
            return ok;
          }

          var greeting = choice.heading(zh: zh, name: name);
          if (!short &&
              choice.named &&
              name.isNotEmpty &&
              !fits(greeting, headingStyle)) {
            greeting = choice.heading(zh: zh);
          }
          final scoped = choice.question(zh: zh, workspace: label);
          final inline = label.isNotEmpty && fits(scoped, style);
          final action = chat
              ? 'Chat'
              : label.isEmpty
              ? context.tr('选择工作区', 'Choose a workspace')
              : inline
              ? context.tr('切换工作区', 'Switch workspace')
              : label;
          return Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              if (!short)
                Text(
                  greeting,
                  key: const ValueKey('welcome-heading'),
                  textAlign: TextAlign.center,
                  style: headingStyle,
                ),
              Text(
                inline ? scoped : choice.question(zh: zh),
                key: const ValueKey('welcome-question'),
                textAlign: TextAlign.center,
                style: style,
              ),
              if (onPickWorkspace != null)
                Tap(
                  key: const ValueKey('welcome-workspace'),
                  onTap: onPickWorkspace,
                  child: Padding(
                    padding: const EdgeInsets.all(8),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        WebIcon(
                          chat
                              ? CupertinoIcons.chat_bubble
                              : CupertinoIcons.folder,
                          size: 19,
                          color: context.secondary,
                        ),
                        const SizedBox(width: 7),
                        Flexible(
                          child: Text(
                            action,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                        const SizedBox(width: 4),
                        WebIcon(
                          CupertinoIcons.chevron_down,
                          size: 13,
                          color: context.secondary,
                        ),
                      ],
                    ),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}
