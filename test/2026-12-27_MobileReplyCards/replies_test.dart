import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/display.dart';
import 'package:astrion_mobile/data/reply_markup.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversationDisplay/projection_test.dart'
    show raw, user, tool, reply;
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Scene, Harness, withSurface;

const timer = {'status': 'completed', 'duration_ms': 4000};
Finder tapLabel(String label) =>
    find.byWidgetPredicate((w) => w is Tap && w.label == label);
List<ChatItem> rounds(String source) => raw([
  user('u', 'user', info: {'work_timer': timer}),
  ...tool('read', 'read_file'),
  reply('a', '第一轮结论'),
  user('inline', 'background_command', info: {'starts_work': false}),
  user(
    'b',
    source,
    info: {
      'visibility': source == 'multi_agent_notice' ? 'chat' : 'compact',
      'starts_work': true,
      'work_timer': timer,
    },
  ),
  ...tool('file', 'write_file'),
  reply('last', '第二轮结论'),
]);
void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));
  for (final kind in [
    'background_command',
    'multi_agent_notice',
    'goal_review',
  ]) {
    for (final mode in compactModes) {
      test(
        '$kind preserves prior reply in $mode while running, folded and unfolded',
        () {
          final input = rounds(kind);
          final projection = MessageProjection();
          final live = projection.build(
            input.sublist(0, input.length - 1),
            lane: Lane.agent,
            active: true,
            compact: mode,
          );
          expect(live.any((item) => item.text == '第一轮结论'), isTrue);
          expect(projection.replies.values, ['第一轮结论']);
          for (final fold in [true, false]) {
            final items = projection.build(
              input,
              lane: Lane.agent,
              compact: mode,
              foldWork: fold,
            );
            expect(
              items
                  .where((item) => item.role == 'assistant')
                  .map((item) => item.text),
              ['第一轮结论', '第二轮结论'],
            );
            expect(projection.replies.values, ['第一轮结论', '第二轮结论']);
            expect(
              items.where((item) => item.role == 'work'),
              hasLength(fold ? 2 : 0),
            );
          }
        },
      );
    }
  }
  test(
    'hidden anchors keep their timers and multipart replies share one footer',
    () {
      final p = MessageProjection();
      final items = p.build(
        raw([
          user('1', 'user'),
          reply('2', 'first'),
          user(
            '3',
            'background_command',
            info: {
              'hidden': true,
              'ui': {'starts_work': true},
              'work_timer': timer,
            },
          ),
          {
            'role': 'assistant',
            'message_id': '4',
            'display_blocks': [
              {'type': 'text', 'id': 'a', 'content': 'one'},
              {'type': 'text', 'id': 'b', 'content': 'two'},
            ],
          },
        ]),
        lane: Lane.agent,
      );
      expect(
        items.where((m) => m.role == 'work').single.elapsed,
        const Duration(seconds: 4),
      );
      expect(p.replies, {'block:2': 'first', 'block:b': 'one\n\ntwo'});
    },
  );
  test('only visible output or end of round settles a batch', () {
    final p = MessageProjection();
    final steps = [
      const ChatItem(id: 'a', role: 'tool', text: '', label: 'first'),
      const ChatItem(
        id: 'b',
        role: 'tool',
        text: '',
        label: 'last',
        failed: true,
      ),
      const ChatItem(id: 'notify', role: 'notice', text: 'notice'),
      const ChatItem(
        id: 'empty',
        role: 'assistant',
        text: ' \n',
        streaming: true,
      ),
    ];
    p.build(steps, lane: Lane.agent, active: true, compact: 'full');
    expect(p.liveSummary, 'a');
    p.build(
      [
        ...steps,
        const ChatItem(
          id: 'body',
          role: 'assistant',
          text: 'out',
          streaming: true,
        ),
      ],
      lane: Lane.agent,
      active: true,
    );
    expect(p.liveSummary, isNull);
    p.build(steps, lane: Lane.agent);
    expect(p.liveSummary, isNull);
  });
  test('partial tags and quoted code never spawn a scripted card', () {
    expect(replyParts('text<show_u', streaming: true).single.body, 'text');
    final parts = replyParts(
      '`<show_file path="demo"/>`\n```html\n<show_ui>example</show_ui>\n```\n<show_html ratio="16:9" js="on">body',
      streaming: true,
    );
    expect(parts.map((p) => p.kind), ['markdown', 'html']);
    expect(parts.last.closed, isFalse);
    expect(parts.last.scripted, isTrue);
    expect(parts.last.ratio, 16 / 9);
    final mixed = replyParts(
      '文<show_image src="a.png" alt="a"/><show_file path="b.pdf"></show_file><show_ui js="off"><b>ok</b></show_ui>尾',
      streaming: false,
    );
    expect(mixed.map((p) => p.kind), [
      'markdown',
      'image',
      'file',
      'ui',
      'markdown',
    ]);
    expect(mixed[2].attrs['path'], 'b.pdf');
  });
  withSurface('all completed replies have aligned actions', (t) async {
    final s = Scene()
      ..id = 'c'
      ..current = Lane.agent
      ..items = rounds('multi_agent_notice');
    final h = Harness(t, source: s);
    await h.mount();
    await h.settle();
    expect(tapLabel('复制'), findsNWidgets(2));
    expect(
      t.getTopLeft(tapLabel('复制').first).dx + 10,
      t.getTopLeft(find.text('第一轮结论')).dx,
    );
    expect(tapLabel('分享'), findsNWidgets(2));
  });
  withSurface('more than 30 steps never need pagination', (t) async {
    final s = Scene()
      ..id = 'steps'
      ..current = Lane.agent
      ..items = [
        const ChatItem(id: 'anchor', role: 'user', text: 'x', startsWork: true),
        for (var i = 0; i < 42; i++)
          ChatItem(id: 'p$i', role: 'assistant', text: 'step $i'),
        const ChatItem(id: 'end', role: 'assistant', text: 'done'),
      ];
    final h = Harness(t, source: s);
    await h.mount();
    await h.settle();
    await t.tap(find.byKey(const ValueKey('disclose:work:anchor')));
    await h.settle();
    expect(find.text('step 41'), findsOneWidget);
    expect(find.text('查看更多过程'), findsNothing);
  });
  withSurface('citation pill opens sheet with verified titles and snippets', (
    t,
  ) async {
    final s = Scene()
      ..id = 'sources'
      ..items = raw([
        user('u', 'user'),
        {
          'role': 'assistant',
          'message_id': 'r',
          'content': '- 结论。 【cite:src_a,src_b】',
          'metadata': {
            'citations': [
              {
                'id': 'src_a',
                'url': 'https://apps.apple.com/item',
                'title': 'Apple Developer App',
                'snippet': 'store excerpt',
              },
              {
                'id': 'src_b',
                'url': 'https://developer.apple.com/program',
                'title': 'Apple Developer Program',
                'snippet': 'program excerpt',
              },
            ],
          },
        },
      ]);
    final h = Harness(t, source: s);
    await h.mount();
    await h.settle();
    expect(tapLabel('App Store +1'), findsOneWidget);
    await t.tap(tapLabel('App Store +1'));
    await h.settle();
    expect(find.text('2 个源'), findsOneWidget);
    expect(find.text('Apple Developer App'), findsOneWidget);
    expect(find.text('program excerpt'), findsOneWidget);
    await t.tap(tapLabel('关闭').last);
    await h.settle();
    expect(find.text('2 个源'), findsNothing);
  });
  withSurface('dock and material owner survive all three page changes', (
    t,
  ) async {
    final h = Harness(t);
    await h.mount();
    await h.settle();
    final dock = t.state(find.byType(Dock)),
        composer = t.state(find.byType(Composer));
    for (final tab in [TabPage.asta, TabPage.more, TabPage.home]) {
      t.widget<Dock>(find.byType(Dock)).choose(tab);
      await t.pump();
      expect(t.state(find.byType(Dock)), same(dock));
      expect(t.state(find.byType(Composer)), same(composer));
      await h.settle();
    }
  });
}
