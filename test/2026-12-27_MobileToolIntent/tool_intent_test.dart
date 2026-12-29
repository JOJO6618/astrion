import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/data/web_tool_status.g.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_test/flutter_test.dart';

ChatItem liveTool(Row tool) => liveItems(
  {
    'messages': [
      {
        'id': 'response',
        'actions': [
          {'type': 'tool', 'tool': tool},
        ],
      },
    ],
  },
  Lane.agent,
  'workspace',
).single;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => setConversationLocale('zh-CN'));
  tearDown(() => setConversationLocale(null));

  test('preparing, running and complete intent use the same call identity', () {
    final base = <String, dynamic>{
      'preparingId': 'call-1',
      'name': 'write_file',
      'arguments': {'file_path': 'docs/notes.md'},
    };
    final preparing = liveTool({
      ...base,
      'status': 'preparing',
      'intent_complete': false,
      'intent_full': '',
      'intent_rendered': '',
    });
    final partial = liveTool({
      ...base,
      'status': 'preparing',
      'intent_complete': false,
      'intent_full': '写入工',
    });
    final running = liveTool({
      ...base,
      'status': 'running',
      'intent_complete': false,
      'intent_full': '',
    });
    final ready = liveTool({
      ...base,
      'status': 'running',
      'intent_complete': true,
      'intent_full': '同步手机文案',
    });
    expect(preparing.id, 'tool:call-1');
    expect([partial.id, running.id, ready.id], everyElement(preparing.id));
    expect(preparing.label, '准备写入文件');
    expect(partial.label, '准备写入文件');
    expect(running.label, '正在写入文件');
    expect(ready.label, '同步手机文案');
    expect(preparing.text, 'docs/notes.md');
    expect(ready.tool?.intent, '同步手机文案');

    setConversationLocale('en-US');
    expect(preparing.label, 'Preparing to write file');
    expect(running.label, 'Writing file...');
    expect(ready.label, '同步手机文案');
  });

  test('blank and incomplete intents use status until the intent is ready', () {
    Row rowFor(String status) => {
      'id': 'call',
      'name': 'read_file',
      'status': status,
      'arguments': {'intent': '实际意图'},
    };
    expect(liveTool(rowFor('preparing')).label, '准备阅读文件');
    expect(
      liveTool({...rowFor('running'), 'intent_complete': false}).label,
      '正在阅读文件',
    );
    expect(liveTool(rowFor('running')).label, '实际意图');
    expect(
      liveTool({
        ...rowFor('running'),
        'arguments': {'intent': '  '},
        'intent_complete': true,
        'intent_full': '',
        'intent_rendered': '',
      }).label,
      '正在阅读文件',
    );
    expect(
      liveTool({
        ...rowFor('preparing'),
        'intent_complete': true,
        'intent_full': '',
        'intent_rendered': '已到达的意图',
      }).label,
      '已到达的意图',
    );
  });

  test('all mapped waiting tools use the generated desktop translations', () {
    for (final language in ['zh', 'en']) {
      setConversationLocale(language);
      for (final (status, table) in [
        ('preparing', webPreparingStatus),
        ('running', webRunningStatus),
      ]) {
        for (final entry in table.entries) {
          if (entry.key == 'fallback' || entry.key.startsWith('__')) continue;
          String text((String, String) value) =>
              language == 'zh' ? value.$1 : value.$2;
          final expected = text(entry.value).isNotEmpty
              ? text(entry.value)
              : text(table['fallback']!).isNotEmpty
              ? text(table['fallback']!)
              : text(webExecutingTool);
          final item = liveTool({
            'id': 'call',
            'name': entry.key,
            'status': status,
            'intent_complete': false,
          });
          expect(
            item.label,
            expected,
            reason: '$language $status ${entry.key}',
          );
        }
      }
    }
  });

  test('read subtypes, MCP and desktop fallback retain their meaning', () {
    ChatItem stage(String name, String status, [Row fields = const {}]) =>
        liveTool({'id': 'call', 'name': name, 'status': status, ...fields});
    expect(
      stage('read_file', 'running', {
        'arguments': {'type': 'search'},
      }).label,
      '正在执行搜索',
    );
    expect(
      stage('read_skill', 'running', {
        'argumentSnapshot': {'type': 'extract'},
        'arguments': {'type': 'search'},
      }).label,
      '正在提取内容',
    );
    expect(
      stage('read_file', 'preparing', {
        'arguments': {'type': 'search'},
      }).label,
      '准备阅读文件',
    );
    expect(stage('mcp__server__custom', 'preparing').label, '准备调用 MCP 工具');
    expect(stage('mcp__server__custom', 'running').label, '正在调用 MCP 工具');
    expect(stage('not_in_web_mapping', 'running').label, '正在执行工具');
    // Web currently resolves this browser group to its generic fallback.
    expect(stage('browser_navigate', 'preparing').label, '准备执行工具');
    expect(stage('read_file', 'hinted').label, '可能需要 read_file...');

    setConversationLocale('en');
    expect(
      stage('mcp__server__custom', 'running').label,
      'Calling MCP tool...',
    );
    expect(stage('not_in_web_mapping', 'running').label, 'Running tool...');
    expect(stage('read_file', 'hinted').label, 'May need read_file...');
  });

  test('computer actions use the desktop action and title strings', () {
    ChatItem stage(Row args) => liveTool({
      'id': 'call',
      'name': 'computer_use',
      'status': 'running',
      'arguments': args,
    });
    expect(stage({}).label, '电脑操作');
    expect(stage({'action': 'take_screenshot'}).label, '截取窗口画面');
    expect(stage({'action': 'new_action'}).label, 'new_action');
    setConversationLocale('en');
    expect(stage({}).label, 'Computer use');
    expect(stage({'action': 'take_screenshot'}).label, 'Capture a window');
  });

  test(
    'completed calls, approval states, results and history keep prior behavior',
    () {
      final completed = liveTool({
        'id': 'call',
        'name': 'write_file',
        'status': 'completed',
        'arguments': {'file_path': 'docs/notes.md'},
        'result': {'success': true, 'content': 'Saved'},
      });
      expect(completed.label, '写入 notes.md');
      expect(completed.text, 'docs/notes.md\n\nSaved');
      expect(completed.streaming, isFalse);
      final approval = liveTool({
        'id': 'approval',
        'name': 'write_file',
        'status': 'pending_approval',
        'arguments': {'file_path': 'docs/notes.md'},
      });
      expect(approval.label, '写入 notes.md');
      expect(approval.streaming, isTrue);
      final failed = liveTool({
        'id': 'failed',
        'name': 'edit_file',
        'status': 'failed',
        'arguments': {'file_path': 'docs/notes.md'},
        'result': {'success': false, 'error': 'Denied'},
      });
      expect(failed.label, '编辑 notes.md');
      expect(failed.text, 'docs/notes.md\n\nDenied');
      expect(failed.failed, isTrue);
      expect(failed.streaming, isFalse);

      final history = historyItems(
        history: [
          {
            'role': 'assistant',
            'message_id': 'response',
            'tool_calls': [
              {
                'id': 'background',
                'function': {
                  'name': 'run_command',
                  'arguments': '{"command":"echo ready"}',
                },
              },
            ],
          },
          {
            'role': 'tool',
            'tool_call_id': 'background',
            'content': '{"status":"running","output":"started"}',
          },
        ],
        lane: Lane.agent,
        aliases: {},
      );
      expect(history.single.label, '执行 echo ready');
      expect(history.single.text, 'echo ready\n\nstarted');
      expect(history.single.streaming, isFalse);
    },
  );
}
