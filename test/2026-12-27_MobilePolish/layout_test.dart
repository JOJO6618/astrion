import 'package:astrion_mobile/data/cache.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/display.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileInteraction/interaction_test.dart'
    show Sample, turn;
import '../2026-12-27_MobileModels/model_picker_test.dart' as picker;
import '../2026-12-27_MobileReplyCards/replies_test.dart' show rounds;

Finder key(String name) => find.byKey(ValueKey(name));
Finder fieldLabel(String text) =>
    find.descendant(of: find.byType(Composer), matching: find.text(text));

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));

  withSurface(
    'cached time rows and footers keep both hidden-trigger replies in place',
    (t) async {
      final source = rounds('background_command');
      final local = LocalViews('preview-layout');
      final saved = await t.runAsync(() async {
        local.rememberThread(
          'agent:w:one',
          'local',
          previewItems(source, active: false),
          null,
          [],
        );
        await Future<void>.delayed(const Duration(milliseconds: 45));
        return local.thread('agent:w:one');
      });
      final cached = saved!.items;
      expect(
        cached.every(
          (m) => m.messageId == null && m.tool == null && m.children.isEmpty,
        ),
        isTrue,
      );
      final s = Sample()
        ..current = Lane.agent
        ..id = 'one'
        ..items = cached;
      final h = Harness(t, source: s);
      await h.mount();
      final results = [find.text('第一轮结论'), find.text('第二轮结论')];
      final previous = results.map(t.getTopLeft).toList();
      expect(s.displayMessages.where((m) => m.role == 'work'), hasLength(2));
      expect(s.transcript(foldWork: true).replies.values, ['第一轮结论', '第二轮结论']);
      expect(
        find.byWidgetPredicate((w) => w is Tap && w.label == '复制'),
        findsNWidgets(2),
      );
      s.change(source);
      await t.pump();
      expect(results.map(t.getTopLeft), previous);
      await h.settle();
      expect(results.map(t.getTopLeft), previous);
      expect(
        MessageProjection()
            .build(cached, lane: Lane.agent, foldWork: false)
            .where((m) => m.role == 'work'),
        isEmpty,
      );
    },
  );

  withSurface('closing a parent clears group and child expansion', (t) async {
    final s = Sample()
      ..current = Lane.agent
      ..id = 'one'
      ..items = turn();
    final h = Harness(t, source: s);
    await h.mount();
    final work = s.displayMessages.singleWhere((e) => e.role == 'work');
    final group = work.children.singleWhere((e) => e.role == 'toolGroup');
    final leaf = group.children.last;
    Future<void> toggle(ChatItem item) async {
      final target = key('disclose:${item.id}').first;
      await t.ensureVisible(target);
      await h.settle();
      await t.tap(target);
      await h.settle();
    }

    await toggle(work);
    await toggle(group);
    await toggle(leaf);
    expect(key('step-icon:${leaf.id}'), findsOneWidget);
    await toggle(work);
    await toggle(work);
    expect(key('step-icon:${leaf.id}'), findsNothing);
    await toggle(group);
    expect(key('step-icon:${leaf.id}'), findsOneWidget);
    expect(find.text(leaf.tool!.output), findsNothing);
  });

  withSurface(
    'the composer shows just model and effort even with both switches on',
    (t) async {
      final s = Sample()
        ..current = Lane.agent
        ..fast = true
        ..ultra = true;
      final h = Harness(t, source: s);
      await h.mount();
      await t.tap(h.field);
      await h.settle();
      expect(fieldLabel('GPT-5.4'), findsOneWidget);
      expect(fieldLabel('极高'), findsOneWidget);
      expect(
        find.descendant(
          of: find.byType(Composer),
          matching: find.textContaining(RegExp('Swarm|Fast')),
        ),
        findsNothing,
      );
    },
  );

  withSurface('an outgoing keyboard never defers effort or switch creation', (
    t,
  ) async {
    final s = Sample()..current = Lane.agent;
    final h = Harness(t, source: s);
    await h.mount();
    await t.tap(h.field);
    h.keyboard(285);
    await h.settle();
    showModelPicker(t.element(h.field), s);
    await t.pump();
    await t.pump(const Duration(milliseconds: 32));
    expect(picker.rail, findsOneWidget);
    expect(picker.automatic, findsOneWidget);
    expect(picker.fast, findsOneWidget);
    final rail = t.element(picker.rail);
    h.keyboard(0);
    await h.settle();
    expect(t.element(picker.rail), same(rail));
    await picker.close(t);
  });

  withSurface('the dedicated trailing strip closes a scrolling drawer', (
    t,
  ) async {
    final h = Harness(t);
    await h.mount();
    await t.tap(key('history').last);
    await h.settle();
    final area = t.getRect(key('sidebar-close-strip'));
    expect(area.contains(const Offset(393, 568)), isTrue);
    await t.fling(key('workspace-history'), const Offset(0, -140), 1700);
    await t.pump(const Duration(milliseconds: 16));
    await t.tapAt(const Offset(393, 568));
    await h.settle();
    expect(key('workspace-history'), findsNothing);
  });

  testWidgets('reduced motion folds a provider in one frame', (t) async {
    await picker.show(t, reduce: true);
    await t.tap(find.text('OpenAI'));
    await t.pump();
    expect(find.text('Atlas Mini'), findsNothing);
    await t.tap(find.text('OpenAI'));
    await t.pump();
    expect(find.text('Atlas Mini'), findsOneWidget);
    await picker.close(t);
  });

  testWidgets('provider rows animate in both directions', (t) async {
    await picker.show(t);
    final button = find.text('OpenAI');
    double nextHeading() => t.getTopLeft(find.text('Ollama')).dy;
    final open = nextHeading();
    await t.tap(button);
    await t.pump();
    await t.pump(const Duration(milliseconds: 55));
    final closing = nextHeading();
    await t.pumpAndSettle();
    final closed = nextHeading();
    expect(closing, greaterThan(closed));
    expect(closing, lessThan(open));
    await t.tap(button);
    await t.pump();
    await t.pump(const Duration(milliseconds: 55));
    expect(nextHeading(), greaterThan(closed));
    expect(nextHeading(), lessThan(open));
    await t.pumpAndSettle();
    expect(nextHeading(), closeTo(open, .01));
    await picker.close(t);
  });
}
