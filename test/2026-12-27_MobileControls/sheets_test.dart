import 'dart:convert';
import 'dart:typed_data';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/decision_card.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;
import 'controller_test.dart' show LocalHost, agent;

class PanelHost extends LocalHost {
  static int _serial = 0;
  @override
  final String scope = 'panel-${++_serial}';
  @override
  String get deviceName => 'Test Mac';
  @override
  Future<Uint8List> bytes(String path, {String? workspace}) async {
    final uri = Uri.parse(path);
    expect(workspace, 'one');
    expect(uri.path, '/api/file/content');
    expect(uri.queryParameters, {
      'conversation_id': 'conv_a',
      'path': '.astrion/plan/test.md',
    });
    return utf8.encode('开头与预览一致，完整文件结尾');
  }
}

Future<BuildContext> mount(WidgetTester t, {Widget? body}) async {
  late BuildContext ctx;
  await t.pumpWidget(
    MaterialApp(
      theme: phoneTheme(Brightness.light),
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: Builder(
        builder: (context) {
          ctx = context;
          return Scaffold(body: body);
        },
      ),
    ),
  );
  return ctx;
}

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));
  testWidgets(
    'direct confirmation can be cancelled or accepted and Plan locks both controls',
    (t) async {
      final c = fixture.controller(PanelHost());
      // History maintenance owns an actual filesystem and a periodic timer.
      await t.runAsync(c.start);
      await c.switchLane(Lane.agent);
      final ctx = await mount(t);
      final sheet = conversationControls(ctx, c);
      await t.pumpAndSettle();
      for (final button in ['取消', '确认切换']) {
        await t.tap(find.text('执行环境'));
        await t.pumpAndSettle();
        await t.tap(find.text('完全访问').last);
        await t.pumpAndSettle();
        expect(find.text('切换到完全访问？'), findsOneWidget);
        await t.tap(find.text(button));
        await t.pumpAndSettle();
        expect(
          c.modeValue(ConversationMode.execution),
          button == '取消' ? 'sandbox' : 'direct',
        );
      }
      await t.tap(find.text('运行模式'));
      await t.pumpAndSettle();
      await t.tap(find.text('计划'));
      await t.pumpAndSettle();
      expect(find.text('只读'), findsOneWidget);
      expect(find.text('沙箱'), findsOneWidget);
      expect(c.canSetMode(ConversationMode.network, 'none'), isTrue);
      Navigator.pop(ctx);
      await t.pumpAndSettle();
      await sheet;
    },
  );
  testWidgets('an active request may open only its own full plan file', (
    t,
  ) async {
    final host = PanelHost()
      ..snapshot = () => agent(
        running: true,
        state: {
          'pending_plan_approvals': [
            {
              'approval_id': 'p',
              'plan_file': '.astrion/plan/test.md',
              'plan_content': '开头与预览一致',
              'summary': '计划',
              'plan_content_truncated': true,
            },
          ],
        },
      );
    final c = fixture.controller(host);
    await t.runAsync(c.start);
    await t.runAsync(() => c.open(fixture.first));
    final extent = AnimationController.unbounded(vsync: t);
    final focus = FocusNode();
    addTearDown(extent.dispose);
    addTearDown(focus.dispose);
    await mount(
      t,
      body: DecisionCard(
        data: c,
        scope: 'agent/one/conv_a',
        extent: extent,
        focus: focus,
        available: 540,
        hidden: false,
      ),
    );
    await t.pumpAndSettle();
    await t.tap(find.text('查看完整计划文件'));
    await t.pumpAndSettle();
    expect(find.textContaining('完整文件结尾'), findsOneWidget);
    Navigator.pop(t.element(find.textContaining('完整文件结尾')));
    await t.pumpAndSettle();
    await t.tap(find.text('拒绝'));
    for (var i = 0; i < 100 && (host.posts.isEmpty || c.modelBusy); i++) {
      await t.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await t.pump(const Duration(milliseconds: 16));
    }
    expect(host.posts.single.$2['approved'], isFalse);
    expect(c.error, isNull);
    await t.pumpAndSettle();
  });
  test(
    'automatic approvals have progress but never acquire a human decision',
    () async {
      final host = PanelHost()
        ..snapshot = () => agent(
          running: true,
          state: {
            'pending_tool_approvals': [
              {
                'approval_id': 'a',
                'human_approval_required': false,
                'auto_review_required': true,
                'auto_review_progress': [
                  {'round': 3},
                ],
              },
            ],
          },
        );
      final c = fixture.controller(host);
      await c.start();
      await c.open(fixture.first);
      expect(c.pending, isEmpty);
      expect(c.automatedReview, contains('第 3 轮'));
      host.snapshot = () => agent();
      await c.refresh();
      expect(c.automatedReview, isNull);
    },
  );
}
