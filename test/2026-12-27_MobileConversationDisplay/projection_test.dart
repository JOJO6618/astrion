import 'dart:convert';

import 'package:astrion_mobile/data/cache.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/display.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/data/session.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

Row user(String id, String source, {String? text, Row info = const {}}) => {
  'message_id': id,
  'role': 'user',
  'content': text ?? id,
  'metadata': {'message_source': source, ...info},
};
Row reply(String id, String text, {bool interrupted = false}) => {
  'message_id': id,
  'role': 'assistant',
  'content': text,
  if (interrupted) 'metadata': {'interrupted': true},
};
List<Row> tool(
  String id,
  String name, {
  String args = '{}',
  Object? result = const {'success': true},
}) => [
  {
    'message_id': 'response-$id',
    'role': 'assistant',
    'tool_calls': [
      {
        'id': id,
        'function': {'name': name, 'arguments': args},
      },
    ],
  },
  {
    'message_id': 'done-$id',
    'role': 'tool',
    'tool_call_id': id,
    'content': jsonEncode(result),
  },
];
List<ChatItem> raw(List<Row> input) =>
    historyItems(history: input, lane: Lane.agent, aliases: {});
List<ChatItem> projected(
  List<Row> input, {
  String mode = 'hide_all',
  bool active = false,
  bool fold = true,
}) => MessageProjection().build(
  raw(input),
  lane: Lane.agent,
  compact: mode,
  active: active,
  foldWork: fold,
);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'a timed Agent turn survives compaction, background activity and replay',
    () {
      final history = [
        user(
          'anchor',
          'user',
          info: {
            'work_timer': {'duration_ms': 48000, 'status': 'completed'},
            'deep_compacted': true,
          },
        ),
        ...tool(
          'cmd',
          'run_command',
          result: {'status': 'running', 'output': 'background job started'},
        ),
        user(
          'h1',
          'compression_handoff',
          info: {'summary_text': 'first archive', 'starts_work': false},
        ),
        user('guide', 'guidance', text: 'continue'),
        ...tool('read', 'read_file'),
        reply('final', 'answer'),
        user(
          'h2',
          'compression_handoff',
          info: {
            'summary_text': 'second archive',
            'hidden': true,
            'starts_work': true,
          },
        ),
      ];
      final active = liveItems(
        {
          'task': {'task_id': 'compact', 'status': 'running'},
          'state': {
            'compression': {
              'in_progress': true,
              'stream': {'text': 'in progress', 'summary_id': 'h2'},
            },
          },
        },
        Lane.agent,
        null,
      );
      final before = raw(history.sublist(0, history.length - 1));
      final streaming = MessageProjection().build(
        [...before, ...active],
        lane: Lane.agent,
        active: true,
      );
      expect(streaming.map((m) => m.role), [
        'user',
        'work',
        'assistant',
        'thinking',
      ]);
      expect(streaming.last.id, 'compression:h2');
      final after = MessageProjection().build(
        joinItems(raw(history), active),
        lane: Lane.agent,
      );
      expect(after.map((m) => m.role), ['user', 'work', 'assistant']);
      expect(after[1].id, streaming[1].id);
      expect(after[1].elapsed, const Duration(seconds: 48));
      expect(
        after[1].children
            .where((m) => m.category == 'compression')
            .map((m) => m.text),
        ['first archive', 'second archive'],
      );
      expect(after.last.text, 'answer');
      final next = projected([...history, user('next', 'user')], active: true);
      expect(next[1].id, after[1].id);
      expect(
        liveItems(
          {
            'task': {'status': 'completed'},
            'state': {
              'compression': {'text': 'stale'},
            },
          },
          Lane.agent,
          null,
        ),
        isEmpty,
      );
    },
  );

  test(
    'Chat folds valid summaries on this exact branch and ignores other branches',
    () {
      final history = [
        user(
          'u',
          'user',
          info: {
            'work_timer': {'duration_ms': 7000},
          },
        ),
        reply('a', 'result'),
      ];
      final tree = ChatTree({
        'messages': history,
        'metadata': {
          'chat': {
            'summaries': [
              for (final id in ['u', 'other', 'invalid'])
                {
                  'valid': id != 'invalid',
                  'id': id,
                  'content': 'archive-$id',
                  'message_ids': [id == 'invalid' ? 'u' : id],
                  'after_message_id': 'u',
                },
            ],
          },
        },
      });
      final source = historyItems(
        history: history,
        lane: Lane.chat,
        tree: tree,
        aliases: {},
      );
      final rows = MessageProjection().build(source, lane: Lane.chat);
      expect(rows.map((m) => m.role), ['user', 'work', 'assistant']);
      expect(rows[1].elapsed, const Duration(seconds: 7));
      expect(rows[1].children.single.text, 'archive-u');
      expect(tree.nodes.keys, ['u', 'a']);
    },
  );

  test(
    'many workspace refreshes cannot evict the active offline conversation',
    () async {
      const scope = 'agent:one:conv_a';
      final local = LocalViews('busy')..select('agent:one', scope);
      local.rememberWorkspaces(const [Workspace(id: 'one', name: 'One')]);
      local.rememberHistory('agent:one', const [
        ThreadInfo(
          id: 'conv_a',
          title: 'saved',
          lane: Lane.agent,
          workspaceId: 'one',
        ),
      ]);
      local.rememberThread(
        scope,
        'saved',
        const [ChatItem(id: 'block:one', role: 'assistant', text: 'reply')],
        null,
        [],
      );
      local.rememberHistory('chat:', const [
        ThreadInfo(id: 'conv_chat', title: 'Chat', lane: Lane.chat),
      ]);
      local.rememberPinned(const [
        ThreadInfo(id: 'conv_chat', title: 'Chat', lane: Lane.chat),
      ]);
      for (var i = 0; i < 72; i++) {
        if (i < 25) {
          local.rememberThread(
            'agent:one:other$i',
            'reply',
            const [ChatItem(id: 'block:two', role: 'assistant', text: 'body')],
            null,
            [],
          );
        }
        local.rememberHistory('agent:other$i', [
          ThreadInfo(
            id: 'conv_a',
            title: 't$i',
            lane: Lane.agent,
            workspaceId: 'other$i',
          ),
        ]);
      }
      await local.flush();
      final restored = LocalViews('busy');
      expect((await restored.workspaces()).single.name, 'One');
      expect((await restored.thread(scope))?.items.single.text, 'reply');
      expect(
        (await restored.history('agent:one', Lane.agent, 'one')).single.title,
        'saved',
      );
      expect(
        (await restored.history(
          'agent:other71',
          Lane.agent,
          'other71',
        )).single.title,
        't71',
      );
      expect(
        (await restored.history('chat:', Lane.chat, null)).single.id,
        'conv_chat',
      );
      expect((await restored.pinned()).single['title'], 'Chat');
      expect(
        await restored.history('agent:other0', Lane.agent, 'other0'),
        isEmpty,
      );
      expect(await restored.thread('agent:one:other0'), isNull);
      expect(
        (await restored.thread('agent:one:other24'))?.items.single.text,
        'body',
      );
      final stored = await deviceStorage.readAll();
      final index = row(jsonDecode(stored['astrion.preview.v1.busy.index']!));
      expect(row(index['opened']).length, 20);
      expect(strings(index['keys']).length, 67 + 20);
      expect(stored.length, 1 + 67 + 20);
    },
  );

  test(
    'duplicate serialized tool calls never become assistant paragraphs or previews',
    () {
      final rows = tool(
        'r',
        'read_file',
        args: '{"path":"lib/a.dart","token":"PRIVATE"}',
      );
      final echoed = jsonEncode({'tool_calls': rows.first['tool_calls']});
      rows.first['content'] = echoed;
      final msgs = raw([user('u', 'user'), ...rows, reply('done', echoed)]);
      expect(msgs.map((m) => m.role), ['user', 'tool', 'assistant']);
      expect(msgs[1].text, 'lib/a.dart');
      expect(msgs.last.text, echoed);
      expect(previewItems(msgs, active: false).length, 2);
      rows.first['content'] =
          '{"name":"read_file","arguments":{"path":"different"}}';
      expect(raw(rows).first.role, 'assistant');
    },
  );

  test(
    'mixed steps share the first thinking id, count only tools and ignore empty streams',
    () {
      addTearDown(() => setConversationLocale(null));
      setConversationLocale('zh');
      const thinking = ChatItem(
        id: 'thought',
        role: 'thinking',
        text: 'reasoning',
      );
      const empty = ChatItem(
        id: 'placeholder',
        role: 'assistant',
        text: ' \n',
        streaming: true,
      );
      final members = [
        thinking,
        ...raw(tool('first', 'run_command')),
        empty,
        ...raw(tool('read1', 'read_file')),
        ...raw(tool('read2', 'read_file')),
      ];
      final group = groupTools(members).single;
      expect(group.role, 'toolGroup');
      expect(group.id, thinking.id);
      expect(group.children.map((m) => m.id), [
        'thought',
        'tool:first',
        'tool:read1',
        'tool:read2',
      ]);
      expect(group.label, '读取 2 个文件，执行 1 条命令');
      expect(group.streaming, isFalse);
      expect(group.tool?.name, 'run_command');
      final live = MessageProjection().build(
        [
          ...members,
          const ChatItem(
            id: 'latest',
            role: 'thinking',
            text: '',
            streaming: true,
          ),
        ],
        lane: Lane.agent,
        active: true,
      );
      expect(live.single.id, group.id);
      expect(live.single.streaming, isTrue);
      final settled = MessageProjection().build(
        members,
        lane: Lane.agent,
        active: true,
      );
      expect(settled.single.id, group.id);
      expect(settled.single.streaming, isFalse);
      final withText = MessageProjection().build(
        [
          ...members,
          const ChatItem(
            id: 'reply',
            role: 'assistant',
            text: 'hello',
            streaming: true,
          ),
        ],
        lane: Lane.agent,
        active: true,
      );
      expect(withText.first.streaming, isFalse);
      expect(withText.last.text, 'hello');
      setConversationLocale('en');
      expect(groupTools(members).single.label, 'Read 2 files, Ran 1 command');
      final hidden = MessageProjection().build([
        const ChatItem(id: 'input', role: 'user', text: 'question'),
        ...members,
        const ChatItem(id: 'reply', role: 'assistant', text: 'answer'),
      ], lane: Lane.agent);
      expect(hidden.map((m) => m.role), ['user', 'work', 'assistant']);
      expect(hidden[1].children.single.id, thinking.id);
    },
  );

  test(
    'visible text, compression, guidance and system content delimit adjacent steps',
    () {
      const thought = ChatItem(id: 'a', role: 'thinking', text: 'first');
      const next = ChatItem(id: 'b', role: 'thinking', text: 'last\nmore');
      expect(groupTools([thought, next]).single.label, 'last');
      for (final boundary in [
        const ChatItem(id: 'text', role: 'assistant', text: 'message'),
        const ChatItem(
          id: 'compression',
          role: 'thinking',
          category: 'compression',
          text: 'summary',
        ),
        const ChatItem(
          id: 'human',
          role: 'user',
          text: 'more',
          source: 'guidance',
        ),
        const ChatItem(id: 'system', role: 'system', text: 'note'),
        const ChatItem(id: 'notice', role: 'notice', text: 'agent update'),
      ]) {
        final result = MessageProjection().build(
          [thought, boundary, next],
          lane: Lane.agent,
          foldWork: false,
          compact: 'full',
        );
        expect(result.map((m) => m.id), ['a', boundary.id, 'b']);
      }
    },
  );

  test(
    'Web subcategories sort consistently while each step keeps its original tool identity',
    () {
      addTearDown(() => setConversationLocale(null));
      setConversationLocale('zh');
      final members = raw([
        ...tool('plug', 'mcp__weather__forecast'),
        ...tool('web', 'web_search'),
        ...tool('browser', 'browser_open'),
        ...tool('video', 'view_video'),
        ...tool('img', 'ocr_image'),
        ...tool('skill', 'read_skill'),
        ...tool('read', 'read_file'),
      ]);
      final group = groupTools(members).single;
      expect(
        group.label,
        '读取 1 个文件，读取 1 个技能，查看 2 份媒体，搜索 1 次，操作浏览器 1 次，调用 MCP 工具 1 次',
      );
      expect(group.children.first.tool?.name, 'mcp__weather__forecast');
      expect(group.children.last.tool?.name, 'read_file');
    },
  );

  test(
    'human-readable custom results redact credentials and omit unknown private fields',
    () {
      final tools = raw([
        ...tool(
          'a',
          'remote_tool',
          result: {
            'structuredContent': {
              'answer': 'Read this',
              'authorization': 'PRIVATE',
            },
            'args': {'message': 'PRIVATE'},
            'request': {'text': 'PRIVATE'},
          },
        ),
        ...tool(
          'b',
          'unknown_tool',
          result: {
            'unknown': {'api_key': 'PRIVATE', 'text': 'PRIVATE'},
            'arguments': {'question': 'PRIVATE'},
            'credentials': {'password': 'PRIVATE'},
          },
        ),
        ...tool(
          'c',
          'unknown_list',
          result: {
            'data': [
              {'key': 'PRIVATE'},
              {'token': 'PRIVATE'},
            ],
          },
        ),
        ...tool(
          'd',
          'run_command',
          args: jsonEncode({
            'command':
                "curl -H 'Authorization: Bearer PRIVATE' 'https://alice:PRIVATE@host.example/?access_token=PRIVATE'",
            'intent': '{"secret":"PRIVATE"}',
          }),
          result: {'stdout': 'Success\nAPI_KEY=PRIVATE\npassword="PRIVATE"'},
        ),
        ...tool(
          'e',
          'unknown_tool',
          result: {'content': '{"secret":"PRIVATE","unknown":'},
        ),
      ]);
      expect(tools.first.tool?.output, 'Read this');
      expect(tools[1].text, isNotEmpty);
      expect(tools[2].text, contains('2'));
      expect(tools[3].tool?.target, contains('host.example'));
      expect(tools[3].tool?.output, contains('Success'));
      expect(tools[4].streaming, isFalse);
      for (final item in tools) {
        final text = [
          item.label,
          item.text,
          item.tool?.target,
          item.tool?.intent,
          item.tool?.output,
        ].join();
        expect(
          text,
          isNot(
            contains(RegExp(r'PRIVATE|credentials|arguments|unknown":|[{}]')),
          ),
        );
      }
    },
  );

  test(
    'file ranges, agent outcomes, OCR, tasks and tool definitions are interpreted',
    () {
      final calls = raw([
        ...tool(
          'read',
          'read_file',
          result: {
            'segments': [
              {'line_start': 7, 'line_end': 10, 'content': 'lines'},
            ],
          },
        ),
        ...tool(
          'agent',
          'get_sub_agent_status',
          result: {
            'results': [
              {'name': 'Bob', 'summary': 'plan', 'final_result': 'finished'},
            ],
          },
        ),
        ...tool('ocr', 'ocr_image', result: {'ocr_text': 'floor 3'}),
        ...tool(
          'todo',
          'todo_create',
          result: {
            'todo_list': {
              'title': 'Go',
              'tasks': [
                {'text': 'Start'},
              ],
            },
          },
        ),
        ...tool(
          'load',
          'load_tools',
          result: {
            'tools': [
              {
                'function': {
                  'name': 'mail',
                  'description': 'Send a note\nsecret schema',
                  'parameters': {'description': 'private schema'},
                },
              },
            ],
          },
        ),
      ]);
      expect(calls[0].text, contains('L7–10\nlines'));
      expect(calls[1].text, contains('Bob\nplan\nfinished'));
      expect(calls[2].text, 'floor 3');
      expect(calls[3].text, 'Go\nStart');
      expect(calls[4].text, 'mail\nSend a note');
    },
  );

  test(
    'a live tool update replaces its provisional history identity before folding',
    () {
      List<ChatItem> stage(String status) => liveItems(
        {
          'messages': [
            {
              'actions': [
                {
                  'type': 'tool',
                  'tool': {
                    'preparingId': 'same',
                    'name': 'read_file',
                    'status': status,
                    if (status == 'completed') 'result': {'content': 'done'},
                  },
                },
              ],
            },
          ],
        },
        Lane.agent,
        'one',
      );
      final pending = stage('running'), completed = stage('completed');
      final joined = joinItems(pending, completed);
      expect(joined.single.id, pending.single.id);
      expect(joined.single.streaming, isFalse);
      expect(joined.single.text, 'done');
      expect(joinItems(completed, pending).single.streaming, isFalse);
    },
  );

  test(
    'offline previews keep answer blocks and exclude partial work followed by notices',
    () async {
      final source = raw([
        user('u', 'user'),
        {
          'message_id': 'answer',
          'role': 'assistant',
          'display_blocks': [
            {'type': 'text', 'id': 'a1', 'content': 'first'},
            {'type': 'text', 'id': 'a2', 'content': 'second'},
          ],
        },
        user('next', 'user'),
        reply('step', 'internal progress'),
        ...tool('read', 'read_file'),
        user('guide', 'guidance', text: 'uncommitted follow-up'),
        user('n', 'notify'),
        {
          'role': 'user',
          'message_id': 'm',
          'metadata': {'visibility': 'internal'},
          'content': 'internal',
        },
        {
          'role': 'user',
          'message_id': 'auto',
          'metadata': {'starts_work': false},
          'content': 'alert',
        },
      ]);
      final safe = previewItems(source, active: true);
      expect(safe.map((m) => m.text), ['u', 'first', 'second', 'next']);
      final local = LocalViews('multiblock');
      local.rememberThread('agent:one:id', 'title', safe, null, []);
      await Future<void>.delayed(const Duration(milliseconds: 40));
      final preview = await local.thread('agent:one:id');
      final shown = MessageProjection().build(preview!.items, lane: Lane.agent);
      expect(shown.map((m) => m.text), ['u', 'first', 'second', 'next']);
      expect(
        shown.every((m) => m.messageId == null && m.children.isEmpty),
        isTrue,
      );
    },
  );

  test(
    'locale override reprojects summary and tool titles without a new snapshot',
    () {
      addTearDown(() => setConversationLocale(null));
      final source = raw([
        user(
          'q',
          'user',
          info: {
            'work_timer': {'status': 'completed', 'duration_ms': 2328000},
          },
        ),
        ...tool('read', 'read_file', args: '{"path":"lib/main.dart"}'),
        reply('answer', 'done', interrupted: true),
      ]);
      final p = MessageProjection();
      setConversationLocale('zh-CN');
      final zh = p.build(source, lane: Lane.agent);
      expect(zh[1].label, '已中断，用时 38 分钟 48 秒');
      expect(zh[1].children.single.label, '读取 main.dart');
      setConversationLocale('en');
      final en = p.build(source, lane: Lane.agent);
      expect(en[1].label, 'Interrupted after 38m 48s');
      expect(en[1].children.single.label, 'Read main.dart');
    },
  );

  test(
    'a lost tool result ends as interrupted without leaking the request envelope',
    () {
      final display = projected([
        user('u', 'user'),
        {
          'role': 'assistant',
          'message_id': 'r',
          'tool_calls': [
            {
              'id': 't',
              'function': {
                'name': 'read_file',
                'arguments': '{"file_path":"foo.txt","metadata":"secret"}',
              },
            },
          ],
        },
      ]);
      expect(display.last.role, 'work');
      expect(display.last.interrupted, isTrue);
      final detail = display.last.children.single;
      expect(detail.text, 'foo.txt');
      expect(detail.streaming, isFalse);
    },
  );

  test(
    'an ordinary final JSON answer is preserved verbatim, only tool envelopes are decoded',
    () {
      const rawAnswer = '{"result":[{"valid":true}]}';
      final display = projected([
        user('u', 'user', text: rawAnswer),
        ...tool('1', 'web_search'),
        reply('answer', rawAnswer),
      ]);
      expect(display.first.text, rawAnswer);
      expect(display.last.text, rawAnswer);
    },
  );

  test(
    'one starts_work creates one summary across guidance, compact and tool notifications',
    () {
      final rows = <Row>[
        user(
          'input',
          'user',
          info: {
            'work_timer': {'status': 'completed', 'duration_ms': 2328000},
          },
        ),
        reply('intro', 'planning'),
        ...tool(
          '1',
          'read_file',
          args: '{"file_path":"source.txt"}',
          result: {'content': 'first result'},
        ),
        user('notice', 'background_command'),
        ...tool(
          '2',
          'read_file',
          args: '{"file_path":"main.dart"}',
          result: {'content': 'second result'},
        ),
        user(
          'human',
          'guidance',
          info: {
            'visibility': 'compact',
            'runtime_guidance_original': 'please continue',
          },
        ),
        ...tool('3', 'run_command'),
        reply('answer', 'final'),
      ];
      final display = projected(rows);
      expect(display.map((i) => i.role), ['user', 'work', 'assistant']);
      expect(display.last.text, 'final');
      final work = display[1];
      expect(work.elapsed, const Duration(minutes: 38, seconds: 48));
      expect(work.children.map((i) => i.role), [
        'assistant',
        'toolGroup',
        'user',
        'tool',
      ]);
      final group = work.children[1];
      expect(group.children.map((i) => i.tool?.name), [
        'read_file',
        'read_file',
      ]);
      expect(group.children.first.id, group.id);
      expect(group.children.first.tool?.output, 'first result');
      expect(group.children.first.text, isNot(contains('"file_path"')));
      expect(work.children[2].text, 'please continue');
      expect(projected(rows, active: true).map((item) => item.role), [
        'user',
        'assistant',
        'toolGroup',
        'user',
        'tool',
        'assistant',
      ]);
      expect(
        projected(rows, fold: false).where((i) => i.role == 'work'),
        isEmpty,
      );
      final full = projected(rows, mode: 'full');
      expect(
        full[1].children.where((m) => m.role == 'notice').single.text,
        'notice',
      );
      expect(full[1].children.where((m) => m.role == 'toolGroup'), isEmpty);
    },
  );

  test(
    'completed work stays folded when a newer task starts, final provider blocks are preserved',
    () {
      final display = projected([
        user('u1', 'user'),
        reply('progress', 'checking'),
        {
          'role': 'assistant',
          'message_id': 'r1',
          'display_blocks': [
            {'id': 'reason', 'type': 'thinking', 'content': 'analysis'},
            {'id': 'first', 'type': 'text', 'content': 'part 1'},
            {'id': 'second', 'type': 'text', 'content': 'part 2'},
          ],
        },
        user('u2', 'presend'),
        reply('r2', 'in progress'),
        ...tool('a', 'web_search'),
      ], active: true);
      expect(display.map((m) => m.role), [
        'user',
        'work',
        'assistant',
        'assistant',
        'user',
        'assistant',
        'tool',
      ]);
      expect(display[2].text, 'part 1');
      expect(display[3].text, 'part 2');
      expect(display[1].children.map((m) => m.role), ['assistant', 'thinking']);
    },
  );

  test('latest interrupted partial answer is kept, no result is invented', () {
    final interrupted = projected([
      user('u', 'user'),
      ...tool('call', 'run_command'),
      reply('partial', 'visible', interrupted: true),
    ]);
    expect(interrupted.map((m) => m.role), ['user', 'work', 'assistant']);
    expect(interrupted[1].interrupted, isTrue);
    expect(interrupted.last.text, 'visible');
    final unfinished = projected([
      user(
        'u',
        'user',
        info: {
          'work_timer': {'status': 'completed', 'duration_ms': 3520},
        },
      ),
      reply('progress', 'checking'),
      ...tool('call', 'read_file'),
    ]);
    expect(unfinished.map((m) => m.role), ['user', 'work']);
    expect(unfinished.last.interrupted, isTrue);
  });

  test('hidden work notices delimit rounds without exposing the notice', () {
    final display = projected([
      user('u', 'user'),
      ...tool('1', 'read_file'),
      reply('answer', 'first final'),
      user('auto', 'goal_review', info: {'starts_work': true}),
      ...tool('2', 'read_file'),
      reply('answer2', 'second final'),
    ]);
    expect(display.map((m) => m.role), [
      'user',
      'work',
      'assistant',
      'work',
      'assistant',
    ]);
    expect(display.where((m) => m.role == 'assistant').map((m) => m.text), [
      'first final',
      'second final',
    ]);
    expect(display[1].id, isNot(display[3].id));
  });

  test(
    'compact modes use Host metadata and never parse ordinary user content as control markup',
    () {
      final rows = [
        user('init', 'initial_context', text: 'private instructions'),
        user('mode', 'runtime_notice'),
        user(
          'legacy',
          'user',
          info: {
            'ui': {'visibility': 'hidden'},
          },
        ),
        user('media', 'user', info: {'system_injected_image': true}),
        user('u', 'user', text: '<astrion_context>hello</astrion_context>'),
        user(
          'guidance',
          'guidance',
          info: {'starts_work': false, 'visibility': 'compact'},
        ),
        user(
          'sub',
          'multi_agent_notice',
          info: {
            'auto_message_type': 'multi_agent_output',
            'visibility': 'chat',
          },
          text:
              '来自 Bob 的回复\nid: 123\n\n<Bob>\n<reply subtype="done">\nResult\n</reply>\n</Bob>',
        ),
        user('notice', 'background_command', text: 'body'),
        user(
          'compress',
          'compression_handoff',
          info: {'summary_text': 'summary'},
        ),
      ];
      final hidden = projected(rows, fold: false);
      expect(hidden.map((m) => m.text), [
        '<astrion_context>hello</astrion_context>',
        'guidance',
        'summary',
      ]);
      final less = projected(rows, mode: 'hidden', fold: false);
      final msg = less.singleWhere((m) => m.role == 'notice');
      expect(msg.multiAgent, isTrue);
      expect(msg.label, 'Bob');
      expect(msg.text, 'Result');
      final brief = projected(rows, mode: 'brief', fold: false);
      final notice = brief.singleWhere((m) => m.source == 'background_command');
      expect(notice.text, notice.label);
      expect(notice.text, isNot('body'));
      final full = projected(rows, mode: 'full', fold: false);
      expect(
        full.singleWhere((m) => m.source == 'background_command').text,
        'body',
      );
      expect(full.map((m) => m.text), isNot(contains('private instructions')));
    },
  );

  test(
    'pending variants animate with stable keys even when Host supplies a provisional result',
    () {
      for (final status in [
        'hinted',
        'preparing',
        'running',
        'pending',
        'pending_approval',
        'awaiting_approval',
        'awaiting_user_answer',
      ]) {
        final actions = [
          for (final id in ['one', 'two'])
            {
              'type': 'tool',
              'tool': {
                'id': id,
                'name': 'run_command',
                'status': status,
                'arguments': {'command': 'pwd'},
                'result': {'status': status, 'success': false},
              },
            },
        ];
        final items = liveItems(
          {
            'messages': [
              {'actions': actions},
            ],
          },
          Lane.agent,
          'one',
        );
        final group = groupTools(items).single;
        expect(group.id, 'tool:one');
        expect(group.streaming, isTrue, reason: status);
        expect(group.children.first.failed, isFalse);
        expect(group.children.first.tool?.status, status);
      }
    },
  );

  test(
    'tool details decode nested results and never serialize envelope metadata as text',
    () {
      final rows = raw([
        ...tool(
          'r',
          'run_command',
          args: '{"command":"pwd","intent":"Check directory"}',
          result: {
            'exit_code': 0,
            'output': '/safe/work\n',
            'metadata': {'private': 'omit'},
          },
        ),
        ...tool(
          's',
          'web_search',
          args: '{"query":"delta"}',
          result: {
            'results': [
              {
                'title': 'Title',
                'url': 'https://example.invalid',
                'snippet': 'Snippet',
              },
            ],
          },
        ),
        ...tool(
          'm',
          'mcp__example__read',
          result: {
            'content': [
              {'type': 'text', 'text': '{"content":"nested"}'},
              {'type': 'image', 'data': 'secret'},
            ],
          },
        ),
        ...tool(
          'f',
          'edit_file',
          result: {
            'success': false,
            'error': {'message': 'not found'},
          },
        ),
      ]);
      expect(rows[0].label, 'Check directory');
      expect(rows[0].tool?.target, 'pwd');
      expect(rows[0].tool?.output, '/safe/work\n');
      expect(rows[1].text, contains('Snippet'));
      expect(rows[2].tool?.output, 'nested');
      expect(rows[3].failed, isTrue);
      expect(rows[3].text, contains('not found'));
      expect(
        rows.map((item) => item.text).join(),
        isNot(contains(RegExp(r'[{}]|secret|metadata|exit_code'))),
      );
    },
  );

  test(
    'legacy unsourced previews are ignored, safe previews retain only final text',
    () async {
      const scope = 'agent:one:conv_a';
      const prefix = 'astrion.preview.v1.device.';
      final key = sha256.convert(utf8.encode('thread:$scope')).toString();
      await deviceStorage.write(
        key: '${prefix}index',
        value: jsonEncode([key]),
      );
      await deviceStorage.write(
        key: '$prefix$key',
        value: jsonEncode({
          'scope': 'thread:$scope',
          'items': [
            {'role': 'assistant', 'text': 'untrusted old projection'},
          ],
        }),
      );
      final local = LocalViews('device');
      expect(await local.thread(scope), isNull);
      final source = raw([
        user('u', 'user'),
        reply('a', 'progress'),
        user('n', 'notify', text: 'private system notice'),
        ...tool('call', 'web_search'),
        reply('r', 'answer'),
      ]);
      final safe = previewItems(source, active: false);
      local.rememberThread(scope, 'title', safe, null, []);
      await Future<void>.delayed(const Duration(milliseconds: 30));
      final preview = await local.thread(scope);
      expect(preview!.items.map((i) => i.text), ['u', 'answer']);
      expect(
        preview.items.every((i) => i.messageId == null && i.tool == null),
        isTrue,
      );
    },
  );
}
