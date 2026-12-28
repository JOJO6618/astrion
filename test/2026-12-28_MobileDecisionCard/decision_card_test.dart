import 'dart:async';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart' show parseActions;
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;
import '../2026-12-27_MobileControls/controller_test.dart'
    show LocalHost, agent;
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileFrontend/scene.dart';

Finder key(String name) => find.byKey(ValueKey('decision-$name'));
Map<String, dynamic> question(int n) => {
  'question_id': 'q$n',
  'batch_index': n,
  'batch_id': 'batch',
  'batch_total': 2,
  'question': '问题 $n',
  'context': '背景 $n',
  if (n == 1)
    'options': [
      for (var i = 0; i < 8; i++)
        {'id': 'a$i', 'label': '选项 $i', 'description': '说明 $i'},
    ],
};
List<PendingAction> questions() => parseActions(
  {
    'pending_user_questions': [question(1), question(2)],
  },
  'one',
  'run-a',
);
List<PendingAction> tool({String command = 'flutter test'}) => parseActions(
  {
    'pending_tool_approvals': [
      {
        'approval_id': 'ap',
        'tool_name': 'run_command',
        'approval_type': 'full_access',
        'preview': {'command': command, 'full_access_reason': '用于签名'},
        'arguments': {
          'command': command,
          'timeout': 120,
          'run_in_background': false,
          'full_access_reason': '用于签名',
          'modified_files': ['a.txt'],
          'intent': '执行测试',
        },
      },
    ],
  },
  'one',
  'run-a',
);

class DelayedScene extends Scene {
  final release = Completer<void>();
  final calls = <(String, int?, String?, bool)>[];
  @override
  Future<void> respond(
    PendingAction action, {
    bool allow = false,
    String? answer,
    int? optionIndex,
    Map<String, String>? answers,
  }) async {
    calls.add((action.id, optionIndex, answer, allow));
    await release.future;
    approvals = approvals.where((a) => a.id != action.id).toList();
    change(items);
  }
}

Future<void> settle(WidgetTester t) async {
  await t.pump();
  await t.pump(const Duration(milliseconds: 16));
  await t.pump(const Duration(milliseconds: 400));
  await t.pump(const Duration(milliseconds: 250));
  await t.pump();
}

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));
  test('option IDs and comments survive HTTP encoding independently', () async {
    final host = LocalHost()
      ..snapshot = () => agent(
        running: true,
        state: {
          'pending_user_questions': [question(1)],
        },
      );
    final c = fixture.controller(host);
    await c.start();
    await c.open(fixture.first);
    await c.respond(
      c.pending.single,
      allow: true,
      optionIndex: 3,
      answer: '  额外要求  ',
    );
    expect(host.posts.single.$2, {
      'selected_option_id': 'a3',
      'text': '额外要求',
      'dismissed': false,
    });
    await c.respond(
      c.pending.single,
      allow: true,
      optionIndex: -1,
      answer: '选项 1',
    );
    expect(host.posts.last.$2, {'text': '选项 1', 'dismissed': false});
    await c.respond(c.pending.single, allow: true, optionIndex: 20);
    expect(host.posts, hasLength(2));
  });
  withSurface(
    'automatic equal width, drag up, scroll with fixed footer and restore collapsed draft',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..approvals = questions();
      await h.mount();
      final rect = t.getRect(key('card'));
      expect(rect.left, 22);
      expect(rect.width, 358);
      expect(rect.height, closeTo(869.18 * .45, .2));
      expect(find.text('说明 0'), findsOneWidget);
      expect(find.text('1 / 2'), findsOneWidget);
      await t.drag(key('header'), const Offset(0, -160));
      await settle(t);
      expect(t.getSize(key('card')).height, closeTo(869.18 * .7, .2));
      final button = t.getRect(key('send'));
      await t.tap(key('option-0'));
      await t.pump();
      expect(h.scene.decision, isNull);
      await t.drag(key('scroll'), const Offset(0, -250));
      await settle(t);
      expect(t.getRect(key('send')), button);
      final scroller = t
          .widget<SingleChildScrollView>(key('scroll'))
          .controller!;
      expect(scroller.offset, greaterThan(0));
      final offset = scroller.offset;
      await t.tap(key('collapse'));
      await settle(t);
      expect(t.getSize(key('card')), const Size(358, 44));
      h.scene.approvals = questions();
      h.scene.change([]);
      await settle(t);
      expect(t.getSize(key('card')).height, 44);
      await t.tap(key('expand'));
      await settle(t);
      expect(scroller.offset, closeTo(offset, .1));
      expect(t.widget<TextButton>(key('send')).onPressed, isNotNull);
      expect(t.takeException(), isNull);
    },
  );
  withSurface(
    'keyboard does not replace main draft, duplicate submission blocked, next item stays up',
    (t) async {
      final scene = DelayedScene()
        ..id = 'a'
        ..approvals = questions()
        ..raw = '原草稿';
      final h = Harness(t, source: scene);
      await h.mount();
      await t.tap(key('option-0'));
      await t.pump();
      await t.enterText(key('input'), '附言');
      h.keyboard(320);
      await settle(t);
      expect(
        t.getSize(find.byKey(const ValueKey('composer-reveal'))).height,
        0,
      );
      expect(t.getRect(key('send')).bottom, lessThan(869.18 - 320));
      await t.tap(key('collapse'));
      h.keyboard(0);
      await settle(t);
      expect(scene.raw, '原草稿');
      await t.tap(key('expand'));
      await settle(t);
      expect(t.widget<TextField>(key('input')).controller!.text, '附言');
      await t.tap(key('send'));
      await t.pump();
      await t.tap(key('send'));
      await t.pump();
      expect(scene.calls, [('q1', 0, '附言', true)]);
      scene.release.complete();
      await settle(t);
      expect(find.text('问题 2'), findsOneWidget);
      expect(t.widget<TextField>(key('input')).controller!.text, isEmpty);
      expect(t.widget<TextButton>(key('send')).onPressed, isNull);
      await t.tap(key('decline'));
      await settle(t);
      expect(scene.calls.last, ('q2', -1, null, false));
      expect(key('card'), findsNothing);
    },
  );
  withSurface(
    'important fields appear once, other arguments start closed and new evidence reopens',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..approvals = tool();
      await h.mount(screen: const Size(320, 670), dark: true, reduce: true);
      expect(find.text('flutter test'), findsOneWidget);
      expect(find.text('用于签名'), findsOneWidget);
      expect(find.textContaining('a.txt'), findsOneWidget);
      expect(find.text('120'), findsNothing);
      await t.ensureVisible(key('details'));
      await t.pump();
      await t.tap(key('details'));
      await settle(t);
      expect(find.text('120'), findsOneWidget);
      await t.tap(key('collapse'));
      await settle(t);
      expect(t.getSize(key('card')).height, 44);
      h.scene.approvals = tool(command: 'flutter analyze');
      h.scene.change([]);
      await settle(t);
      expect(t.getSize(key('card')).height, greaterThan(44));
      expect(find.text('flutter analyze'), findsOneWidget);
      expect(find.text('120'), findsNothing);
      h.scene.approvals = [];
      h.scene.change([]);
      await settle(t);
      expect(key('card'), findsNothing);
    },
  );
  withSurface(
    'batch navigation separates drafts and restored conversations remember folds',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..approvals = questions();
      await h.mount();
      final buttons = find.descendant(
        of: key('header'),
        matching: find.byType(IconButton),
      );
      await t.enterText(key('input'), '第一份');
      await settle(t);
      await t.tap(buttons.at(1));
      await settle(t);
      expect(find.text('问题 2'), findsOneWidget);
      expect(t.widget<TextField>(key('input')).controller!.text, isEmpty);
      await t.enterText(key('input'), '第二份');
      await settle(t);
      await t.tap(buttons.first);
      await settle(t);
      expect(t.widget<TextField>(key('input')).controller!.text, '第一份');
      await t.tap(key('collapse'));
      await settle(t);
      h.scene
        ..id = 'b'
        ..approvals = questions()
        ..change([]);
      await settle(t);
      expect(t.widget<TextField>(key('input')).controller!.text, isEmpty);
      h.scene
        ..id = 'a'
        ..approvals = questions()
        ..change([]);
      await settle(t);
      expect(t.getSize(key('card')).height, 44);
      await t.tap(key('expand'));
      await settle(t);
      expect(t.widget<TextField>(key('input')).controller!.text, '第一份');
    },
  );
  withSurface(
    'diff, complete plan and Asta show only their permitted controls',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..approvals = parseActions(
          {
            'pending_tool_approvals': [
              {
                'approval_id': 'edit',
                'tool_name': 'edit_file',
                'preview': {'file_path': 'work.dart'},
                'arguments': {
                  'file_path': 'work.dart',
                  'replacements': [
                    {
                      'old_string': 'a\nb',
                      'new_string': 'x\ny',
                      'replace_all': true,
                    },
                  ],
                },
              },
            ],
          },
          'one',
          'run-a',
        );
      await h.mount();
      expect(find.text('work.dart'), findsOneWidget);
      expect(find.text('− a\n− b'), findsOneWidget);
      expect(find.text('+ x\n+ y'), findsOneWidget);
      expect(find.text('替换所有匹配项'), findsOneWidget);
      h.scene.approvals = parseActions(
        {
          'pending_plan_approvals': [
            {
              'approval_id': 'pl',
              'plan_file': '.astrion/plan/p.md',
              'plan_content': '# 实施计划\n\n第一步',
            },
          ],
        },
        'one',
        'run-a',
      );
      h.scene.change([]);
      await settle(t);
      expect(find.text('.astrion/plan/p.md'), findsOneWidget);
      expect(find.text('查看完整计划文件'), findsNothing);
      expect(find.byType(RichReply), findsOneWidget);
      await t.enterText(key('input'), '计划意见');
      await settle(t);
      await t.tap(key('send'));
      await settle(t);
      expect(h.scene.decision, '计划意见');
      h.scene
        ..current = Lane.asta
        ..approvals = [
          const PendingAction(
            id: 'asta',
            kind: 'asta',
            title: '选择',
            detail: '',
            options: ['继续', '暂停'],
          ),
        ]
        ..change([]);
      await settle(t);
      expect(key('input'), findsNothing);
      expect(key('decline'), findsNothing);
      expect(t.widget<TextButton>(key('send')).onPressed, isNull);
      await t.tap(key('option-1'));
      await settle(t);
      expect(t.widget<TextButton>(key('send')).onPressed, isNotNull);
    },
  );
  withSurface(
    'pinned reading edge follows every frame, long plans keep the buttons accessible',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..items = [
          for (var i = 0; i < 50; i++)
            ChatItem(id: 'u$i', role: 'user', text: '消息 $i'),
        ];
      await h.mount();
      final reading = t.state<TranscriptState>(find.byType(Transcript)).reading;
      h.scene.approvals = parseActions(
        {
          'pending_plan_approvals': [
            {
              'approval_id': 'pl',
              'plan_file': '.astrion/plan/p.md',
              'plan_content': ('长计划说明' * 200 + '\n\n') * 19,
            },
          ],
        },
        'one',
        'run-a',
      );
      h.scene.change(h.scene.items);
      await t.pump();
      double last = 0;
      for (var i = 0; i < 24; i++) {
        await t.pump(const Duration(milliseconds: 16));
        expect(reading.position.extentAfter, closeTo(0, .1));
        final height = t.getSize(key('card')).height;
        expect(height, greaterThanOrEqualTo(last));
        last = height;
      }
      expect(last, closeTo(869.18 * .45, .2));
      expect(key('send').hitTestable(), findsOneWidget);
    },
  );
  withSurface(
    'reading history stays anchored while a new card enters and folds',
    (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..items = [
          for (var i = 0; i < 60; i++)
            ChatItem(id: 'u$i', role: 'user', text: '消息 $i'),
        ];
      await h.mount();
      final reading = t.state<TranscriptState>(find.byType(Transcript)).reading;
      await t.drag(find.byType(Transcript), const Offset(0, 310));
      await settle(t);
      expect(reading.follow, isFalse);
      final before = reading.offset;
      h.scene.approvals = questions();
      h.scene.change(h.scene.items);
      await settle(t);
      expect(reading.offset, closeTo(before, .1));
      await t.tap(key('collapse'));
      await settle(t);
      expect(reading.offset, closeTo(before, .1));
      await t.drag(key('expand'), const Offset(0, -120));
      await settle(t);
      expect(t.getSize(key('card')).height, greaterThan(44));
    },
  );
}
