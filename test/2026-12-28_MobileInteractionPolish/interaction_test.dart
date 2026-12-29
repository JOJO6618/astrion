import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/flight.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/summary_motion.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Harness, Scene, withSurface;
import '../2026-12-27_MobileInteraction/interaction_test.dart' show Sample;
import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;

Finder keyed(String id) => find.byKey(ValueKey(id));

class SidebarScene extends Sample {
  @override
  List<HistorySection> get sections => [
    const HistorySection(
      key: 'live',
      title: 'Live',
      lane: Lane.agent,
      loading: true,
      threads: [
        ThreadInfo(id: '1', title: 'Sample', lane: Lane.agent, running: true),
      ],
    ),
    ...super.sections,
  ];
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'empty Host placeholder survives restore and yields to live content or approvals',
    () async {
      final host = fixture.Host('waiting-reply');
      final c = fixture.controller(host);
      await c.start();
      final response = fixture.agent(running: true, answer: '');
      final display = response['data']['display'];
      display['messages'] = [
        {
          'id': 'pending',
          'role': 'assistant',
          'actions': [],
          'awaitingFirstContent': true,
        },
      ];
      host.snapshot = () => response;
      await c.open(fixture.first);
      expect(c.waitingForFirstContent, isTrue);
      expect(c.messages.map((item) => item.text), ['hello']);
      display['state'] = fixture.pending();
      await c.refresh();
      expect(c.waitingForFirstContent, isFalse);
      display['state'] = <String, dynamic>{};
      display['messages'] = [
        {
          'id': 'reply',
          'role': 'assistant',
          'actions': [
            {
              'type': 'text',
              'id': 'answer',
              'text': 'Here',
              'content': 'Here',
              'streaming': true,
            },
          ],
        },
      ];
      await c.refresh();
      expect(c.messages.last.text, 'Here');
      expect(c.waitingForFirstContent, isFalse);
    },
  );

  withSurface(
    'quick receipt during flight cannot add the status back at landing',
    (t) async {
      final h = Harness(t);
      await h.mount();
      await t.enterText(h.field, 'fast');
      await h.settle();
      await t.tap(h.send);
      await t.pump();
      expect(find.text('正在发送'), findsOneWidget);
      await t.pump(const Duration(milliseconds: 48));
      h.scene.accept();
      await t.pump();
      await t.pump(const Duration(milliseconds: 260));
      expect(find.byType(MessageFlight), findsOneWidget);
      expect(find.text('正在发送'), findsNothing);
      await h.settle();
      expect(find.text('正在发送'), findsNothing);
      expect(find.text('等待响应'), findsOneWidget);
    },
  );

  withSurface(
    'draft keeps the workspace button available until the bubble is sent',
    (t) async {
      final h = Harness(t, source: Sample()..current = Lane.agent);
      await h.mount();
      final heading = t.widget<Text>(keyed('welcome-heading')).data!;
      final question = t.widget<Text>(keyed('welcome-question')).data!;
      await t.enterText(h.field, 'unfinished');
      h.keyboard(300);
      await h.settle();
      expect(find.text(heading).hitTestable(), findsOneWidget);
      expect(find.text(question).hitTestable(), findsOneWidget);
      final workspace = keyed('welcome-workspace').hitTestable();
      expect(workspace, findsOneWidget);
      await t.tap(workspace);
      await h.settle();
      expect(find.text('Studio'), findsWidgets);
      expect(h.scene.draft, 'unfinished');
    },
  );

  withSurface(
    'workspace body and next header slide together, including reversal',
    (t) async {
      final h = Harness(t, source: SidebarScene());
      await h.mount();
      await t.tap(keyed('history').last);
      await h.settle();
      expect(find.byType(RunningDot), findsOneWidget);
      expect(find.byType(WaitPulse), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('运行中')), findsWidgets);
      final first = keyed('heading:a');
      final following = keyed('heading:b');
      double y() => t.getTopLeft(following).dy;
      final initial = y();
      await t.tap(first);
      await t.pump();
      expect(y(), closeTo(initial, .1));
      await t.pump(const Duration(milliseconds: 140));
      final middle = y();
      expect(middle, lessThan(initial));
      await t.tap(first);
      await t.pump();
      expect(y(), closeTo(middle, .1));
      await h.settle();
      expect(y(), closeTo(initial, .1));
      await t.tap(first);
      await h.settle();
      final folded = y();
      expect(folded, lessThan(middle));
      expect(keyed('thread:a:same'), findsNothing);
      await t.tap(first);
      await t.pump();
      await t.pump(const Duration(milliseconds: 140));
      expect(y(), greaterThan(folded));
      expect(y(), lessThan(initial));
      await h.settle();
      expect(y(), closeTo(initial, .1));
      expect(y(), closeTo(initial, .1));
    },
  );

  withSurface(
    'first frame includes sending, then both the previous row and bubble move down continuously',
    (t) async {
      final h = Harness(t);
      final history = [
        for (int i = 0; i < 32; i++)
          ChatItem(id: 'm$i', role: 'user', text: 'line $i'),
      ];
      h.scene
        ..id = 'server'
        ..items = history;
      await h.mount();
      await t.enterText(h.field, 'hello');
      await h.settle();
      await t.tap(h.send);
      await t.pump();
      expect(find.text('正在发送'), findsOneWidget);
      expect(find.byType(MessageFlight), findsOneWidget);
      final current = keyed('user:local');
      final previous = keyed('m31');
      final height = t.getSize(current).height;
      await t.pump();
      await t.pump(const Duration(milliseconds: 490));
      await t.pump(const Duration(milliseconds: 35));
      await t.pump();
      expect(t.getSize(current).height, closeTo(height, .1));
      expect(find.byType(MessageFlight), findsNothing);
      final initial = t.getTopLeft(current).dy;
      final above = t.getTopLeft(previous).dy;
      final statusHeight = t.getSize(find.text('正在发送')).height + 4;
      const user = ChatItem(
        id: 'user:local',
        role: 'user',
        text: 'hello',
        startsWork: true,
      );
      h.scene
        ..inFlight = false
        ..active = true
        ..change([...history, user]);
      await t.pump();
      expect(find.text('等待响应'), findsOneWidget);
      expect(find.byType(CaptionSweep), findsOneWidget);
      final samples = <double>[];
      for (int i = 0; i < 18; i++) {
        final displacement = t.getTopLeft(current).dy - initial;
        expect(t.getTopLeft(previous).dy - above, closeTo(displacement, .1));
        if (samples.isNotEmpty) {
          expect(displacement - samples.last, inInclusiveRange(-.01, 4.5));
        }
        samples.add(displacement);
        await t.pump(const Duration(milliseconds: 16));
      }
      debugPrint(
        'follow displacement ${samples.map((v) => v.toStringAsFixed(2)).join(', ')}',
      );
      expect(samples.first, closeTo(0, .01));
      expect(samples.last, closeTo(statusHeight, .01));
      expect(find.text('正在发送'), findsNothing);
      h.scene.change([
        ...history,
        user,
        const ChatItem(
          id: 'reply',
          role: 'assistant',
          text: 'Hi',
          streaming: true,
        ),
      ]);
      await t.pump();
      expect(find.text('等待响应'), findsNothing);
      expect(find.byType(CaptionSweep), findsNothing);
      expect(find.byType(Composer), findsOneWidget);
    },
  );

  withSurface(
    'first response wait ends on stop and never restarts on guidance',
    (t) async {
      final scene = Scene()
        ..active = true
        ..id = 'live';
      const user = ChatItem(
        id: 'request',
        role: 'user',
        text: 'Question',
        startsWork: true,
      );
      scene.items = [user];
      final h = Harness(t, source: scene);
      await h.mount(reduce: true);
      expect(find.text('等待响应'), findsOneWidget);
      expect(find.byType(CaptionSweep), findsNothing);
      await scene.stop();
      await t.pump();
      expect(find.text('等待响应'), findsNothing);
      scene
        ..active = true
        ..change([
          user,
          const ChatItem(id: 'response', role: 'assistant', text: 'Received'),
          const ChatItem(
            id: 'more',
            role: 'user',
            text: 'Follow-up',
            source: 'guidance',
          ),
        ]);
      await t.pump();
      expect(find.text('等待响应'), findsNothing);
      scene.change([
        user,
        const ChatItem(
          id: 'think',
          role: 'thinking',
          text: 'First thought',
          streaming: true,
        ),
      ]);
      await t.pump();
      expect(find.text('等待响应'), findsNothing);
      expect(scene.messages.length, 2);
    },
  );
}
