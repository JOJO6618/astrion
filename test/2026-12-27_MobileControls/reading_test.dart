import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart' show parseActions;
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;

Finder key(String label) => find.byKey(ValueKey(label));
List<ChatItem> summary(int count, {bool live = true}) => [
  for (var i = 0; i < 25; i++)
    ChatItem(id: 'u$i', role: 'user', text: '历史记录 $i'),
  ChatItem(
    id: 'compression:c1',
    role: 'thinking',
    category: 'compression',
    label: live ? '正在压缩' : '上下文摘要',
    streaming: live,
    text: List.generate(count, (i) => '摘要第 $i 行').join('\n'),
  ),
];

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));
  withSurface(
    'full width rule and two independent bottom locks survive streaming and gestures',
    (t) async {
      final h = Harness(t);
      h.scene
        ..current = Lane.agent
        ..id = 'conv_a'
        ..active = true
        ..items = summary(2);
      await h.mount();
      final outer = t.state<TranscriptState>(find.byType(Transcript)).reading;
      final rule = key('summary-rule:compression:c1');
      final dividers = find.descendant(
        of: rule,
        matching: find.byType(Divider),
      );
      expect(dividers, findsNWidgets(2));
      final bounds = t.getRect(rule);
      expect(t.getRect(dividers.first).left, closeTo(bounds.left, .1));
      expect(t.getRect(dividers.last).right, closeTo(bounds.right, .1));
      expect(
        t.getRect(dividers.last).width,
        closeTo(t.getRect(dividers.first).width, .1),
      );
      expect(bounds.left, closeTo(22, .1));
      expect(bounds.right, closeTo(380, .1));
      expect(outer.position.extentAfter, lessThan(1));
      await t.tap(key('disclose:compression:c1'));
      await t.pump();
      for (var i = 0; i < 14; i++) {
        await t.pump(const Duration(milliseconds: 30));
        expect(outer.follow, isTrue);
        expect(outer.position.extentAfter, lessThan(1));
      }
      final body = key('detail-body:compression:c1');
      final inside = find
          .descendant(of: body, matching: find.byType(Scrollable))
          .first;
      final inner = t.state<ScrollableState>(inside).position;
      for (final n in [6, 12, 28, 40]) {
        h.scene.change(summary(n));
        await t.pump();
        expect(outer.position.extentAfter, lessThan(1));
        expect(inner.extentAfter, lessThan(1));
      }
      expect(inner.maxScrollExtent, greaterThan(150));
      await t.timedDrag(
        inside,
        const Offset(0, 170),
        const Duration(milliseconds: 600),
      );
      await h.settle();
      expect(inner.extentAfter, greaterThan(40));
      final stored = inner.pixels;
      h.scene.change(summary(52));
      await h.settle();
      expect(inner.pixels, closeTo(stored, 1));
      expect(outer.follow, isTrue);
      inner.jumpTo(inner.maxScrollExtent);
      await h.settle();
      h.scene.change(summary(70));
      await h.settle();
      expect(inner.extentAfter, lessThan(1));
      await t.tap(key('disclose:compression:c1'));
      await h.settle();
      expect(outer.position.extentAfter, lessThan(1));
    },
  );
  withSurface('readers who scrolled up can disclose steps without jumping', (
    t,
  ) async {
    final h = Harness(t);
    List<ChatItem> history(int n) => [
      ...summary(n, live: false),
      for (var i = 0; i < 3; i++)
        ChatItem(id: 'later$i', role: 'user', text: 'Later $i'),
    ];
    h.scene
      ..current = Lane.agent
      ..id = 'conv_a'
      ..active = true
      ..items = history(4);
    await h.mount();
    final outer = t.state<TranscriptState>(find.byType(Transcript)).reading;
    outer.jumpTo(outer.position.maxScrollExtent - 72);
    await h.settle();
    expect(outer.follow, isFalse);
    final old = outer.offset;
    final target = key('disclose:compression:c1');
    expect(target.hitTestable(), findsOneWidget);
    await t.tap(target);
    await h.settle();
    expect(key('detail-body:compression:c1'), findsOneWidget);
    expect(outer.offset, closeTo(old, .1));
    h.scene.change(history(15));
    await h.settle();
    expect(outer.offset, closeTo(old, .1));
  });
  withSurface(
    'the send circle is concentric when folded, expanded and multiline',
    (t) async {
      final h = Harness(t);
      await h.mount();
      await t.enterText(h.field, 'Hello');
      await h.settle();
      void aligned() {
        final disc = t.getRect(key('composer-action-disc'));
        final box = find
            .ancestor(of: h.send, matching: find.byType(Glass))
            .first;
        final frame = t.getRect(box);
        expect(
          frame.right - disc.right,
          closeTo(frame.bottom - disc.bottom, .1),
        );
        expect(
          frame.right - disc.center.dx,
          closeTo(t.widget<Glass>(box).radius, .1),
        );
        expect(t.getSize(h.send).width, greaterThanOrEqualTo(44));
      }

      aligned();
      await t.enterText(h.field, 'Hello\nworld\nAstrion');
      await h.settle();
      aligned();
      h.keyboard(0);
      FocusManager.instance.primaryFocus?.unfocus();
      await h.settle();
      aligned();
    },
  );
  for (final agent in [true, false]) {
    withSurface('top-right menu scopes context and permissions, agent=$agent', (
      t,
    ) async {
      final h = Harness(t);
      h.scene.current = agent ? Lane.agent : Lane.chat;
      await h.mount();
      await t.tap(find.byIcon(CupertinoIcons.ellipsis).first);
      await h.settle();
      expect(find.text('权限与执行环境'), agent ? findsOneWidget : findsNothing);
      expect(find.text('上下文'), findsOneWidget);
      await t.tap(find.text(agent ? '权限与执行环境' : '上下文'));
      await h.settle();
      if (agent) {
        for (final name in ['运行模式', '权限', '执行环境', '网络权限']) {
          expect(find.text(name), findsOneWidget);
        }
      } else {
        expect(find.text('深度压缩阈值'), findsOneWidget);
        expect(find.text('手动压缩'), findsNothing);
      }
    });
  }
  withSurface(
    'single full access shows ongoing automated review and the exact permission',
    (t) async {
      final h = Harness(t);
      List<PendingAction> actions(int round) => parseActions(
        {
          'pending_tool_approvals': [
            {
              'approval_type': 'full_access',
              'approval_id': 'a',
              'tool_name': 'run_command',
              'human_approval_required': true,
              'auto_review_required': true,
              'auto_review_progress': [
                {'stage': 'model_call', 'round': round},
              ],
            },
            {'approval_id': 'automatic', 'human_approval_required': false},
          ],
        },
        'one',
        'run-1',
      );
      h.scene
        ..current = Lane.agent
        ..id = 'conv_a'
        ..active = true
        ..approvals = actions(1);
      await h.mount();
      expect(h.scene.pending, hasLength(1));
      expect(find.text('单次完全访问'), findsOneWidget);
      expect(find.textContaining('沙箱外'), findsOneWidget);
      expect(find.text('自动审核中 · 第 1 轮'), findsOneWidget);
      h.scene.approvals = actions(2);
      h.scene.change([]);
      await h.settle();
      expect(find.text('自动审核中 · 第 2 轮'), findsOneWidget);
      await t.tap(find.text('允许本次完全访问'));
      await h.settle();
      expect(h.scene.decision, '');
    },
  );
}
