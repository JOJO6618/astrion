import 'dart:convert';

import 'package:astrion_mobile/data/display.dart';
import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/data/history_delta.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/data/tool_deltas.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_test/flutter_test.dart';

Row copyWire(Row source) => jsonDecode(jsonEncode(source)) as Row;
Row prompt(String id, String text) => {
  'role': 'user',
  'message_id': id,
  'content': text,
};
Row calls() => {
  'role': 'assistant',
  'message_id': 'a',
  'tool_calls': [
    for (final id in ['one', 'two'])
      {
        'id': id,
        'function': {'name': 'read_file', 'arguments': '{"path":"$id"}'},
      },
  ],
};
Row reply(String id, String text) => {
  'role': 'tool',
  'message_id': 'result-$id',
  'tool_call_id': id,
  'content': jsonEncode({'success': true, 'output': text}),
};
List<ChatItem> parse(
  List<Row> rows,
  MessageReuse reuse, {
  bool running = true,
  Map<String, String> aliases = const {},
}) => historyItems(
  history: rows,
  lane: Lane.agent,
  workspace: 'ws',
  conversation: 'conv_a',
  aliases: aliases,
  active: running,
  reuse: reuse,
);

void main() {
  test(
    'old Host checks the full row and preserves unchanged identities only',
    () {
      final doc = {
        'messages': [prompt('u', 'draft'), calls(), reply('one', 'first')],
      };
      final base = HistoryRows.merge({}, doc, null);
      expect(HistoryRows.merge({}, copyWire(doc), base), same(base));
      final updated = copyWire(doc);
      updated['messages'][0]['content'] = 'edited';
      updated['messages'][2]['content'] = '{"output":"second"}';
      final next = HistoryRows.merge({}, updated, base);
      expect(next, isNot(same(base)));
      expect(next.messages[1], same(base.messages[1]));
      expect(next.messages[0]['content'], 'edited');
      expect(next.messages[2], isNot(same(base.messages[2])));
      expect(sameWire({'a': null}, {'b': null}), isFalse);
      expect(sameWire({'a': 1}, {'a': 1.0}), isFalse);
    },
  );

  test(
    'v2 append, replacement and deletion invalidate the exact tool pair',
    () {
      final cache = MessageReuse();
      final base = HistoryRows(
        [prompt('u', 'first'), calls(), reply('one', 'old')],
        'a' * 43,
        List.filled(3, 'b' * 43),
      );
      final before = parse(base.messages, cache);
      expect(before.last.streaming, isTrue);
      HistoryRows merge(
        HistoryRows prior,
        List<Row> changed,
        List<List<int>> runs,
        int count,
        String version,
      ) => HistoryRows.merge(
        {
          'mobile_history': {
            'version': version * 43,
            'base': prior.version,
            'hashes': List.filled(changed.length, 'c' * 43),
            'runs': runs,
            'count': count,
          },
        },
        {'messages': changed},
        prior,
      );
      final appended = merge(
        base,
        [reply('two', 'late')],
        [
          [0, 3],
          [-1, 1],
        ],
        4,
        'd',
      );
      final after = parse(appended.messages, cache);
      expect(after[0], same(before[0]));
      expect(after[1], same(before[1]));
      expect(after[2], isNot(same(before[2])));
      expect(after[2].text, contains('late'));
      expect(after[2].streaming, isFalse);
      final replaced = merge(
        appended,
        [reply('one', 'new')],
        [
          [0, 2],
          [3, 1],
          [-1, 1],
        ],
        4,
        'e',
      );
      final edited = parse(replaced.messages, cache);
      expect(edited[1].text, contains('new'));
      expect(edited[2], same(after[2]));
      final deleted = merge(
        replaced,
        [],
        [
          [0, 3],
        ],
        3,
        'f',
      );
      final lost = parse(deleted.messages, cache);
      expect(lost[1].streaming, isTrue);
      expect(lost[1].text, isNot(contains('new')));
      final finished = parse(
        deleted.messages,
        cache,
        running: false,
        aliases: {'u': 'user:outgoing'},
      );
      expect(finished.first.id, 'user:outgoing');
      expect(finished[1].streaming, isFalse);
      expect(finished[2], same(edited[2]));
      expect(
        HistoryRows.merge(
          {
            'mobile_history': {
              'base': deleted.version,
              'version': deleted.version,
              'count': 3,
              'hashes': [],
              'runs': [
                [0, 3],
              ],
            },
          },
          {'messages': []},
          deleted,
        ),
        same(deleted),
      );
      expect(
        () => merge(
          deleted,
          [],
          [
            [0, 2],
            [1, 1],
          ],
          3,
          'g',
        ),
        throwsA(isA<InvalidDelta>()),
      );
    },
  );

  test(
    'edits, pause, Chat versions and branch metadata invalidate rendering',
    () {
      final cache = MessageReuse();
      final first = prompt('u', 'question');
      final a = <String, dynamic>{
        'role': 'assistant',
        'message_id': 'a',
        'content': 'answer',
        'metadata': {
          'chat': {'parent_id': 'u', 'turn_id': 'turn1'},
        },
      };
      final b = copyWire(a)..['message_id'] = 'b';
      List<ChatItem> render(List<Row> messages, List<String> versions) {
        final tree = ChatTree({
          'messages': messages,
          'metadata': {
            'chat': {
              'latest_leaf_id': 'a',
              'turns': [
                for (final v in versions) {'parent_id': 'u', 'tip_id': v},
              ],
            },
          },
        });
        return historyItems(
          history: tree.path(null),
          lane: Lane.chat,
          aliases: {},
          tree: tree,
          reuse: cache,
        );
      }

      final original = render([first, a], ['a']);
      final expanded = render([first, a, b], ['a', 'b']);
      expect(expanded.first, same(original.first));
      expect(expanded.last.versions, ['a', 'b']);
      expect(expanded.last, isNot(same(original.last)));
      expect(
        render(
          [first, copyWire(a)..['content'] = 'edited', b],
          ['a', 'b'],
        ).last.text,
        'edited',
      );
    },
  );

  test(
    'live tool event merging is atomic and respects ordering and intent',
    () {
      final data = <String, dynamic>{
        'task_id': 't',
        'conversation_id': 'conv_a',
        'workspace_id': 'ws',
        'window_start': 0,
        'committed_event_offset': 10,
        'content_blocks': [
          {
            'block_id': 'b',
            'block_order': 2,
            'type': 'text',
            'content': 'text',
          },
        ],
      };
      Row event(String type, int i, String id) => {
        'idx': i,
        'type': type,
        'data': {
          'id': id,
          'name': 'read_file',
          'block_order': 1,
          'response_message_id': 'r',
          'intent': 'current',
          'intent_complete': true,
          'arguments': {'path': 'lib/data.dart', 'intent': 'started'},
        },
      };
      List<Row>? advance(
        List<Row> actions,
        List<Row> events, {
        int cursor = 10,
      }) => advanceToolActions(
        previous: actions,
        data: data,
        events: events,
        cursor: cursor,
        next: cursor + events.length,
      );
      final start = advance([], [event('tool_preparing', 10, 'call')])!;
      final next = advance(start, [
        event('tool_intent', 11, 'call'),
        event('tool_start', 12, 'call'),
      ], cursor: 11)!;
      expect(start.single['tool']['status'], 'preparing');
      expect(next.single['tool']['status'], 'running');
      final live = contentItems(data, tools: next);
      expect(live.map((m) => m.id), ['tool:call', 'block:b']);
      expect(live.first.label, 'started');
      expect(
        advance(start, [
          event('tool_intent', 10, 'call'),
          event('update_action', 11, 'call'),
        ]),
        isNull,
      );
      expect(advance(start, [event('tool_intent', 10, 'missing')]), isNull);
      expect(advance(start, [event('tool_intent', 11, 'call')]), isNull);
      final wrong = event('tool_intent', 10, 'call');
      wrong['data']['task_id'] = 'other';
      expect(advance(start, [wrong]), isNull);
      for (final kind in [
        'stream_reset',
        'tool_approval_required',
        'api_request_start',
        'user_message',
        'compression_started',
      ]) {
        expect(
          advance(start, [
            event('tool_intent', 10, 'call'),
            event(kind, 11, 'call'),
          ]),
          isNull,
        );
      }
      data['committed_event_offset'] = 11;
      expect(advance(start, [event('tool_intent', 10, 'call')]), isNull);
    },
  );

  test('only the changed live block and its group are replaced', () {
    final cache = MessageReuse();
    final past = parse([
      prompt('p', 'first'),
      calls(),
      reply('one', '1'),
      reply('two', '2'),
      {'role': 'assistant', 'message_id': 'prior', 'content': 'answer'},
      prompt('q', 'next'),
    ], cache);
    final projection = MessageProjection();
    List<ChatItem> live(String tail) => liveItems(
      {
        'messages': [
          {
            'id': 'r',
            'actions': [
              {
                'type': 'tool',
                'tool': {
                  'id': 'a',
                  'name': 'read_file',
                  'status': 'completed',
                  'result': {'output': 'saved'},
                },
              },
              {'type': 'text', 'id': 'out', 'content': tail, 'streaming': true},
            ],
          },
        ],
      },
      Lane.agent,
      'ws',
      reuse: cache,
    );
    final a = live('x');
    final first = projection.build(
      joinItems(past, a),
      lane: Lane.agent,
      active: true,
    );
    final b = live('xy');
    final second = projection.build(
      joinItems(past, b),
      lane: Lane.agent,
      active: true,
    );
    expect(b.first, same(a.first));
    expect(b.last.text, 'xy');
    expect(
      second.singleWhere((m) => m.role == 'work'),
      same(first.singleWhere((m) => m.role == 'work')),
    );
    expect(projection.replies.values, contains('answer'));
    expect(
      projection
          .build(
            joinItems(past, b),
            lane: Lane.agent,
            active: true,
            foldWork: false,
          )
          .where((m) => m.role == 'work'),
      isEmpty,
    );
  });
}
