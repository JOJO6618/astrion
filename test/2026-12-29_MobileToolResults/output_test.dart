import 'dart:convert';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/tool_parts.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileInteraction/interaction_test.dart'
    show Sample, turn;
import 'report_test.dart' show step;

Finder key(String id) => find.byKey(ValueKey(id));

Future<void> press(Harness h, Finder finder) async {
  await h.tester.ensureVisible(finder);
  await h.settle();
  await h.tester.tap(finder);
  await h.settle();
}

Future<Harness> open(
  WidgetTester t,
  ChatItem item, {
  bool dark = false,
  bool en = false,
  double width = 402,
  bool reduce = false,
}) async {
  final sample = Sample()..current = Lane.agent;
  final h = Harness(t, source: sample);
  await h.mount(screen: Size(width, 900), dark: dark, en: en, reduce: reduce);
  final initial = turn();
  sample.id = 'tools';
  sample.change([initial.first, item, initial.last]);
  await h.settle();
  final work = sample.displayMessages.singleWhere((it) => it.role == 'work');
  expect(key('tool-output:${item.id}'), findsNothing);
  await press(h, key('disclose:${work.id}').first);
  final inside = work.children.singleWhere(
    (it) => it.role == 'toolGroup' || it.role == 'tool',
  );
  if (inside.role == 'toolGroup')
    await press(h, key('disclose:${inside.id}').first);
  expect(key('tool-output:${item.id}'), findsNothing);
  await press(h, key('disclose:${item.id}').last);
  expect(key('tool-output:${item.id}'), findsOneWidget);
  return h;
}

List<String> copies(WidgetTester t) {
  final result = <String>[];
  final messenger = t.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'Clipboard.setData')
      result.add(call.arguments['text'] as String);
    return null;
  });
  addTearDown(
    () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
  );
  return result;
}

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));
  withSurface(
    'closed details stay lazy, do not rebuild for every animation frame and release on close',
    (t) async {
      var formats = 0;
      final item = ChatItem(
        id: 'tool:lazy',
        role: 'tool',
        text: '',
        label: 'Inspect',
        tool: ToolDetail(
          name: 'read_file',
          category: 'read',
          format: (zh) {
            formats++;
            return ToolReport()..results.add(const ToolText('rendered'));
          },
        ),
      );
      final h = await open(t, item);
      expect(formats, 1);
      await h.frames('lazy', 5);
      expect(formats, 1);
      await press(h, key('disclose:${item.id}').last);
      expect(key('tool-output:${item.id}'), findsNothing);
      await press(h, key('disclose:${item.id}').last);
      expect(formats, 2);
    },
  );
  withSurface(
    'command and stdout copy separately, with no visible or copied credential',
    (t) async {
      final saved = copies(t);
      final item = step(
        'run_command',
        {'command': 'echo 42', 'intent': '验证命令'},
        {
          'return_code': 0,
          'elapsed_ms': 312,
          'output': '  first\n\n  API_KEY=PRIVATE\n',
        },
      );
      final h = await open(t, item, dark: true);
      expect(find.text('退出码 0'), findsOneWidget);
      expect(find.textContaining('PRIVATE'), findsNothing);
      await press(h, key('copy-tool:命令'));
      await press(h, key('copy-tool:输出'));
      expect(saved, ['echo 42', '  first\n\n  API_KEY=•••\n']);
      expect(t.takeException(), isNull);
    },
  );
  withSurface(
    'long diff scrolls in one bounded list and copy includes unmounted lines',
    (t) async {
      final saved = copies(t);
      final changed = List.generate(1600, (i) => '  code $i').join('\n');
      final item = step(
        'edit_file',
        {'file_path': 'lib/button.dart', 'intent': '调整高度'},
        {
          'success': true,
          'replacements': 1,
          'details': [
            {
              'status': 'success',
              'old_string': '  original',
              'new_string': changed,
              'matched_lines': [200],
            },
          ],
        },
      );
      final h = await open(t, item, width: 320);
      final view = key('tool-results:${item.id}');
      expect(t.getSize(view).height, lessThanOrEqualTo(360));
      expect(find.text('  original'), findsOneWidget);
      expect(find.text('  code 1599'), findsNothing);
      await press(h, key('copy-tool:Diff'));
      expect(saved.single, startsWith('-  original\n+  code 0'));
      expect(saved.single, endsWith('+  code 1599'));
      await t.drag(view, const Offset(0, -200));
      await h.settle();
      expect(t.takeException(), isNull);
    },
  );
  for (final reduce in [false, true]) {
    withSurface(
      'JSON copy is sanitized and parent resets it with reduced motion $reduce',
      (t) async {
        final saved = copies(t);
        final item = step(
          'mcp__test__call',
          {'intent': '请求天气', 'region': 'south'},
          {
            'content': [
              {'type': 'text', 'text': 'sunny'},
            ],
            'data': {
              'weather': {'degrees': 25, 'secret': 'PRIVATE'},
            },
            'metadata': {'trace': 'PRIVATE'},
          },
        );
        final h = await open(t, item, dark: true, en: true, reduce: reduce);
        expect(find.textContaining('degrees'), findsNothing);
        await press(h, key('tool-json-toggle'));
        expect(find.textContaining('degrees'), findsOneWidget);
        await press(h, key('copy-tool:JSON'));
        expect(saved.single, isNot(contains('PRIVATE')));
        expect(saved.single, contains('\n  "data"'));
        expect(jsonDecode(saved.single)['data']['weather']['degrees'], 25);
        await press(h, key('tool-json-toggle'));
        expect(find.textContaining('degrees'), findsNothing);
        await press(h, key('tool-json-toggle'));
        await press(h, key('disclose:${item.id}').last);
        await press(h, key('disclose:${item.id}').last);
        expect(find.textContaining('degrees'), findsNothing);
        expect(t.takeException(), isNull);
      },
    );
  }
  withSurface(
    'web results show a compact source and two lines, long press copies its full URL',
    (t) async {
      final saved = copies(t);
      const url = 'https://docs.example.org/guide?query=flutter';
      final snippet = List.filled(12, 'Search result excerpt').join(' ');
      final item = step(
        'web_search',
        {'query': 'Dart', 'intent': '查找网页'},
        {
          'summary': 'duplicate',
          'results': [
            {
              'url': url,
              'title': 'Flutter Docs',
              'published_date': '2026-12-28',
              'content': snippet,
            },
          ],
        },
      );
      final h = await open(t, item, width: 320, dark: true);
      expect(find.text('docs.example.org'), findsOneWidget);
      expect(t.widget<Text>(find.text(snippet)).maxLines, 2);
      expect(find.text('duplicate'), findsNothing);
      final title = find.text('Flutter Docs');
      await t.ensureVisible(title);
      await h.settle();
      await t.longPress(title);
      await h.settle();
      expect(saved.single, url);
      expect(t.takeException(), isNull);
    },
  );
  withSurface('checklist in large type stays read-only on a narrow screen', (
    t,
  ) async {
    t.platformDispatcher.textScaleFactorTestValue = 1.35;
    addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
    final item = step(
      'todo_create',
      {'overview': '调整底栏交互'},
      {
        'success': true,
        'todo_list': {
          'tasks': [
            {'title': '修改', 'status': 'done'},
            {'title': '检查所有页面的长标题与开关', 'status': 'pending'},
          ],
        },
      },
    );
    await open(t, item, width: 320);
    expect(
      t.widget<Text>(find.text('修改')).style!.decoration,
      TextDecoration.lineThrough,
    );
    expect(
      find.descendant(
        of: key('tool-results:${item.id}'),
        matching: find.byType(Tap),
      ),
      findsNothing,
    );
    expect(t.takeException(), isNull);
  });
}
