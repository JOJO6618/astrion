import 'package:astrion_mobile/ui/welcome_copy.dart';
import 'package:astrion_mobile/ui/welcome_message.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final build = welcomeChoices(
    DateTime(2026, 12, 29, 15),
    agent: true,
    named: true,
  ).firstWhere((c) => c.headingId == 'H09' && c.questionId == 'A05');

  Future<void> show(
    WidgetTester t, {
    String? workspace = 'agents',
    String name = 'Harry',
    double width = 500,
    double scale = 1,
    bool en = false,
    bool short = false,
    bool agent = true,
    VoidCallback? onTap,
  }) async {
    await t.pumpWidget(
      MaterialApp(
        locale: Locale(en ? 'en' : 'zh'),
        supportedLocales: const [Locale('zh'), Locale('en')],
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        home: Scaffold(
          body: Center(
            child: SizedBox(
              width: width,
              child: MediaQuery(
                data: MediaQueryData(textScaler: TextScaler.linear(scale)),
                child: WelcomeMessage(
                  choice: agent
                      ? build
                      : welcomeChoices(
                          DateTime(2026, 12, 29, 15),
                          agent: false,
                          named: true,
                        ).first,
                  name: name,
                  short: short,
                  workspace: agent ? workspace : null,
                  onPickWorkspace: agent ? onTap ?? () {} : null,
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await t.pumpAndSettle();
    expect(t.takeException(), isNull);
  }

  testWidgets('a short workspace appears once and keeps a working selector', (
    t,
  ) async {
    var taps = 0;
    await show(t, onTap: () => taps++);
    expect(find.text('下午好，Harry 👋'), findsOneWidget);
    expect(find.text('今天我们在 agents 中构建什么？'), findsOneWidget);
    expect(find.textContaining('agents'), findsOneWidget);
    await t.tap(find.text('切换工作区'));
    await t.pumpAndSettle();
    expect(taps, 1);
    await show(t, workspace: null);
    expect(find.text('今天我们一起构建什么？'), findsOneWidget);
    expect(find.text('选择工作区'), findsOneWidget);
    expect(find.textContaining('agents'), findsNothing);
  });

  testWidgets(
    'width and text scaling control both insertions without clipping',
    (t) async {
      const long = '我的很长的工作区名称 abcdefghijklmnopqrstuvwxyz';
      await show(t, workspace: long, name: 'abcdefghijabcdefghij', width: 320);
      expect(find.text('下午好 👋'), findsOneWidget);
      expect(find.text('今天我们一起构建什么？'), findsOneWidget);
      expect(find.text(long), findsOneWidget);
      expect(t.widget<Text>(find.text(long)).overflow, TextOverflow.ellipsis);
      await show(t, scale: 2);
      expect(find.text('agents'), findsOneWidget);
      expect(find.text('今天我们一起构建什么？'), findsOneWidget);
      await show(t, short: true, width: 310);
      expect(find.byKey(const ValueKey('welcome-heading')), findsNothing);
      expect(
        find.byKey(const ValueKey('welcome-workspace')).hitTestable(),
        findsOneWidget,
      );
      await show(t, width: 500);
      expect(find.text('今天我们在 agents 中构建什么？'), findsOneWidget);
    },
  );

  testWidgets(
    'Chat has no workspace control and the language follows the app',
    (t) async {
      await show(t, agent: false, name: '');
      expect(find.text('今天想聊聊什么？'), findsOneWidget);
      expect(find.byKey(const ValueKey('welcome-workspace')), findsNothing);
      await show(t, en: true, agent: false);
      expect(find.text('Good afternoon, Harry 👋'), findsOneWidget);
      expect(find.text('What’s on your mind today?'), findsOneWidget);
      await show(t, en: true, workspace: null);
      expect(find.text('What are we building today?'), findsOneWidget);
      expect(find.text('Choose a workspace'), findsOneWidget);
    },
  );
}
