import 'dart:convert';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/model_slider.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:astrion_mobile/ui/web_glyphs.g.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart'
    show Scene, Harness, withSurface;
import '../2026-12-27_MobileConversationDisplay/projection_test.dart'
    show raw, user, tool, reply;

const prompt = '帮我检查移动端的构建配置。';
const intro = '我先看一下两个平台的配置，再运行一轮检查。';
const answer =
    '**检查完成**，两个平台的配置都正确。\n\n| 平台 | 结果 |\n| --- | --- |\n| Android | 通过 |\n| iOS | 通过 |';
List<ChatItem> turn() => raw([
  user(
    'start',
    'user',
    text: prompt,
    info: {
      'work_timer': {'duration_ms': 2328000, 'status': 'completed'},
    },
  ),
  reply('pre', intro),
  ...tool(
    'a',
    'read_file',
    args: jsonEncode({'file_path': 'lib/main.dart', 'intent': '读取入口文件'}),
    result: {'content': 'runApp(MainApp());'},
  ),
  user('background', 'background_command', text: 'hidden machine packet'),
  ...tool(
    'b',
    'read_file',
    args: jsonEncode({
      'file_path': 'ios/Runner/Info.plist',
      'intent': '读取应用配置',
    }),
    result: {'content': 'Astrion Remote'},
  ),
  ...tool(
    'c',
    'run_command',
    args: jsonEncode({'command': 'dart analyze lib', 'intent': '检查代码'}),
    result: {'stdout': 'No issues found!', 'exit_code': 0},
  ),
  reply('result', answer),
]);

class Sample extends Scene {
  ThreadInfo? opened;
  bool fast = false, ultra = false;
  bool _thinking = true;
  String? _effort = 'xhigh';
  @override
  bool get thinking => _thinking;
  @override
  String? get effort => _effort;
  @override
  Future<void> setModel(
    String model, {
    String? effort,
    bool thinking = true,
    bool? chatgptFastMode,
  }) async {
    _thinking = thinking;
    _effort = effort;
    fast = chatgptFastMode ?? fast;
    notifyListeners();
  }

  @override
  bool get modelBusy => false;
  @override
  String get model => 'codex-1';
  @override
  bool get swarm => ultra;
  @override
  Future<void> setSwarm(bool selected) async {
    ultra = selected;
    notifyListeners();
  }

  @override
  bool get chatgptFastMode => fast;
  @override
  List<ModelChoice> get models => const [
    ModelChoice(
      key: 'codex-1',
      name: 'GPT-5.4',
      provider: 'ChatGPT',
      providerId: 'codex',
      isChatgpt: true,
      supportsFastMode: true,
      thinking: true,
      images: true,
      efforts: ['low', 'medium', 'high', 'xhigh'],
    ),
    ModelChoice(
      key: 'codex-2',
      name: 'GPT-5.4 mini',
      provider: 'ChatGPT',
      providerId: 'codex',
      isChatgpt: true,
      thinking: true,
      efforts: ['low', 'medium', 'high'],
    ),
    ModelChoice(
      key: 'other-1',
      name: 'DeepSeek V3',
      provider: 'DeepSeek',
      providerId: 'deepseek',
    ),
    ModelChoice(
      key: 'other-2',
      name: 'DeepSeek R1',
      provider: 'DeepSeek',
      providerId: 'deepseek',
      thinking: true,
    ),
  ];
  @override
  List<Workspace> get workspaces => const [
    Workspace(id: 'a', name: 'Astrion'),
    Workspace(id: 'b', name: 'Studio'),
  ];
  @override
  String? get workspaceId => 'a';
  @override
  List<HistorySection> get sections => const [
    HistorySection(
      key: 'chat',
      title: 'Chat',
      lane: Lane.chat,
      threads: [ThreadInfo(id: 'short', title: '整理旅行清单', lane: Lane.chat)],
    ),
    HistorySection(
      key: 'a',
      title: 'Astrion',
      lane: Lane.agent,
      workspaceId: 'a',
      threads: [
        ThreadInfo(
          id: 'same',
          title: '改进移动端消息列表及工具摘要的进入动画和反馈效果，补充回归',
          lane: Lane.agent,
          workspaceId: 'a',
        ),
        ThreadInfo(
          id: 'task',
          title: '排查工作区切换',
          lane: Lane.agent,
          workspaceId: 'a',
        ),
      ],
    ),
    HistorySection(
      key: 'b',
      title: 'Studio',
      lane: Lane.agent,
      workspaceId: 'b',
      threads: [
        ThreadInfo(
          id: 'same',
          title: '整理图标库',
          lane: Lane.agent,
          workspaceId: 'b',
        ),
        ThreadInfo(
          id: 'export',
          title: '导出深色主题',
          lane: Lane.agent,
          workspaceId: 'b',
        ),
      ],
    ),
  ];
  @override
  Future<void> open(ThreadInfo thread) async {
    opened = thread;
    await super.open(thread);
  }
}

Finder keyed(String key) => find.byKey(ValueKey(key));
BuildContext root(WidgetTester t) => t.element(find.byType(PhoneHome));
Finder disclosure(ChatItem item) => keyed('disclose:${item.id}');
ChatItem run(String id, String title, {bool active = true}) => ChatItem(
  role: 'tool',
  id: id,
  label: title,
  text: active ? '' : 'Done',
  category: 'command',
  streaming: active,
  tool: ToolDetail(
    name: 'run_command',
    category: 'command',
    intent: title,
    status: active ? 'running' : 'completed',
    target: 'dart analyze lib',
    output: active ? '' : 'No issues found!',
  ),
);

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));

  test(
    'web SVG registry and tool aliases are complete and decodable',
    () async {
      TestWidgetsFlutterBinding.ensureInitialized();
      expect(webGlyphs.length, greaterThan(155));
      for (final entry in webGlyphs.entries) {
        final bytes = await SvgStringLoader(entry.value).loadBytes(null);
        expect(bytes.lengthInBytes, greaterThan(0), reason: entry.key);
      }
      for (final key in [...webToolIcons.values, ...webCategoryIcons.values]) {
        expect(webGlyphs.containsKey(key), isTrue, reason: key);
      }
      expect(toolIcon('run_command', null), 'terminal');
      expect(toolIcon('read_file', null), 'book');
    },
  );

  withSurface(
    'first layout only paints the final formatted answer and one collapsed run',
    (t) async {
      final s = Sample()..current = Lane.agent;
      final h = Harness(t, source: s);
      await h.mount();
      s.id = 't1';
      s.change(turn());
      await t.pump();
      final w = s.displayMessages.singleWhere((e) => e.role == 'work');
      final group = w.children.singleWhere((e) => e.role == 'toolGroup');
      expect(group.children, hasLength(3));
      expect(group.children.last.tool?.name, 'run_command');
      expect(find.byType(MarkdownBody), findsOneWidget);
      expect(find.text(intro), findsNothing);
      expect(find.text('hidden machine packet'), findsNothing);
      expect(disclosure(w), findsOneWidget);
      await h.capture('initial');
      await h.settle();
      await h.capture('complete');
      final origin = t.getTopLeft(disclosure(w));
      await t.tap(disclosure(w));
      await t.pump();
      await h.frames('expand', 12);
      expect(find.text(intro), findsOneWidget);
      expect(find.byType(MarkdownBody), findsOneWidget);
      expect((origin - t.getTopLeft(disclosure(w))).distance, lessThan(1));
      expect(disclosure(group), findsOneWidget);
      expect(disclosure(group.children.first), findsOneWidget);
      final first = keyed('step-icon:${group.children.first.id}');
      final last = keyed('step-icon:${group.children.last.id}');
      expect(first, findsNothing);
      expect(last, findsNothing);
      await t.tap(disclosure(group));
      await t.pump();
      await h.frames('nested', 12);
      expect(disclosure(group.children.first), findsNWidgets(2));
      expect(disclosure(group.children.last), findsOneWidget);
      expect(t.widget<WebIcon>(first).assetName, 'book');
      expect(t.widget<WebIcon>(last).assetName, 'terminal');
      await t.tap(disclosure(group.children.first).last);
      await h.settle();
      expect(find.text('runApp(MainApp());'), findsOneWidget);
      final left = t.getTopLeft(disclosure(group).first).dx;
      expect(t.getTopLeft(first).dx, closeTo(left, .5));
      expect(
        t.getTopLeft(find.text('runApp(MainApp());')).dx,
        closeTo(left, .5),
      );
      expect(find.textContaining('"file_path"'), findsNothing);
      await h.capture('formatted');
      await t.tap(disclosure(w));
      await t.pump();
      await h.frames('collapse', 17);
      expect(find.text(intro), findsNothing);
      expect(find.byType(MarkdownBody), findsOneWidget);
      expect(find.text('hidden machine packet'), findsNothing);
    },
  );

  withSurface(
    'parallel tool reel enters, rolls, settles and folds exactly once',
    (t) async {
      final s = Sample()
        ..current = Lane.agent
        ..id = 'active'
        ..active = true;
      final h = Harness(t, source: s);
      final input = const ChatItem(
        id: 'u1',
        role: 'user',
        text: prompt,
        startsWork: true,
        elapsed: Duration(seconds: 18),
      );
      final a = run('op', '检查开发环境');
      final b = run('next', '核对项目配置');
      s.items = [input];
      await h.mount();
      s.change([input, a]);
      await t.pump();
      await h.frames('appear', 9);
      expect(keyed('summary-sweep'), findsOneWidget);
      expect(find.byType(Activity), findsNothing);
      s.change([input, a, b]);
      await t.pump();
      await h.frames('update', 23);
      expect(find.text('核对项目配置'), findsOneWidget);
      expect(keyed('summary-sweep'), findsOneWidget);
      await h.frames('running', 46);
      final done = [
        input,
        run('op', '检查开发环境', active: false),
        run('next', '核对项目配置', active: false),
      ];
      s.change([
        ...done,
        const ChatItem(
          id: 'final',
          role: 'assistant',
          text: ' ',
          streaming: true,
        ),
      ]);
      await t.pump();
      await h.frames('waiting', 10);
      expect(keyed('summary-sweep'), findsOneWidget);
      expect(find.text('核对项目配置'), findsOneWidget);
      expect(find.text('执行 2 条命令'), findsNothing);
      s.change([
        ...done,
        const ChatItem(
          id: 'final',
          role: 'assistant',
          text: '检查完成。',
          streaming: true,
        ),
      ]);
      await t.pump();
      await h.frames('settled', 22);
      expect(keyed('summary-sweep'), findsNothing);
      s.active = false;
      s.change([
        ...done,
        const ChatItem(id: 'final', role: 'assistant', text: '检查完成。'),
      ]);
      await t.pump();
      await h.frames('finish', 17);
      expect(find.text('检查完成。'), findsOneWidget);
      expect(disclosure(s.displayMessages[1]), findsOneWidget);
      expect(s.displayMessages[1].role, 'work');
      expect(keyed('summary:op'), findsNothing);
    },
  );

  withSurface(
    'one live text summary has no leading icons, step count or spinner',
    (t) async {
      final s = Sample()
        ..current = Lane.agent
        ..id = 'icons'
        ..active = true;
      final h = Harness(t, source: s);
      final previous = run('shell', '完成检查', active: false);
      const thought = ChatItem(
        id: 'think',
        role: 'thinking',
        text: '',
        label: '整理配置',
        streaming: true,
      );
      s.items = [previous, thought];
      await h.mount();
      expect(keyed('summary-icon:brain'), findsNothing);
      final before = t.getTopLeft(disclosure(previous));
      final read = const ChatItem(
        id: 'read',
        role: 'tool',
        label: '读取文件',
        text: '',
        streaming: true,
        tool: ToolDetail(name: 'read_file', category: 'read'),
      );
      s.change([
        previous,
        const ChatItem(id: 'think', role: 'thinking', text: '整理配置'),
        read,
      ]);
      await t.pump();
      await h.frames('next', 23);
      expect(keyed('summary-icon:book'), findsNothing);
      expect(
        find.descendant(
          of: disclosure(previous),
          matching: find.byType(WebIcon),
        ),
        findsNothing,
      );
      expect(
        find.descendant(of: disclosure(previous), matching: find.text('3')),
        findsNothing,
      );
      expect(find.text('读取文件'), findsOneWidget);
      await t.pump(const Duration(milliseconds: 1520));
      expect(find.text('完成检查'), findsNothing);
      expect(find.text('读取文件'), findsOneWidget);
      expect(before, t.getTopLeft(disclosure(previous)));
      await t.tap(disclosure(previous));
      await t.pump();
      await h.frames('active-steps', 24);
      for (final entry in const {
        'shell': 'terminal',
        'think': 'brain',
        'read': 'book',
      }.entries) {
        final icon = keyed('step-icon:${entry.key}');
        expect(icon, findsOneWidget);
        expect(t.widget<WebIcon>(icon).assetName, entry.value);
      }
      expect(
        find.descendant(
          of: disclosure(previous).first,
          matching: find.byType(WebIcon),
        ),
        findsNothing,
      );
      await t.tap(disclosure(previous).first);
      await t.pump();
      await t.pump(const Duration(milliseconds: 600));
      expect(keyed('step-icon:think'), findsNothing);
    },
  );

  withSurface(
    'all workspaces coexist, trailing gutter closes and long title opens its own workspace',
    (t) async {
      final s = Sample();
      final h = Harness(t, source: s);
      await h.mount();
      await t.tap(keyed('history').last);
      await h.settle();
      expect(find.text('Astrion'), findsOneWidget);
      expect(find.text('Studio'), findsOneWidget);
      final row = keyed('thread:a:same');
      await h.capture('side');
      await t.tapAt(Offset(380, t.getCenter(row).dy));
      await h.settle();
      expect(s.opened, isNull);
      expect(find.text('Studio'), findsNothing);
      await t.tap(keyed('history').last);
      await h.settle();
      await t.tapAt(Offset(t.getRect(row).right - 4, t.getCenter(row).dy));
      await h.settle();
      expect(s.opened!.workspaceId, 'a');
      await t.tap(keyed('history').last);
      await h.settle();
      await t.tap(keyed('thread:b:same'));
      await h.settle();
      expect(s.opened!.workspaceId, 'b');
    },
  );

  withSurface(
    'menu owns original rectangle from frame one to reverse completion, toasts stay above keyboard',
    (t) async {
      final h = Harness(t);
      await h.mount();
      final trigger = find.byIcon(CupertinoIcons.ellipsis);
      await t.tap(trigger);
      await t.pump();
      expect(trigger, findsNothing);
      expect(keyed('corner-menu'), findsOneWidget);
      await h.frames('options', 11);
      await t.tapAt(const Offset(18, 560));
      await t.pump();
      expect(trigger, findsNothing);
      await h.settle();
      expect(trigger, findsOneWidget);
      h.keyboard(279);
      hint(root(t), '内容已复制', symbol: 'check');
      await t.pump();
      await h.frames('notice', 11);
      expect(find.byType(SnackBar), findsNothing);
      final box = t.getRect(keyed('top-notice'));
      expect(box.right, closeTo(388, 1));
      expect(box.top, closeTo(54 + 56, 1));
      hint(root(t), '已切换工作区');
      await t.pump();
      expect(find.text('内容已复制'), findsNothing);
      await t.pump(const Duration(seconds: 4));
      await h.frames('gone', 8);
      expect(keyed('top-notice'), findsNothing);
    },
  );

  withSurface('settings and grouped model sheet render in the mobile shell', (
    t,
  ) async {
    final s = Sample()..current = Lane.agent;
    final h = Harness(t, source: s);
    await h.mount();
    showModelPicker(root(t), s);
    await h.settle();
    await t.pump(const Duration(milliseconds: 350));
    await h.capture('model');
    expect(find.text('ChatGPT'), findsOneWidget);
    expect(find.byType(ModelEffortSlider), findsOneWidget);
    final bounds = t.getRect(keyed('model-effort-slider'));
    final start = Offset(bounds.right - 13, bounds.top + 20);
    final touch = await t.startGesture(start);
    for (int i = 0; i < 12; i++) {
      await touch.moveTo(start + Offset(0, 5.5 * (i + 1)));
      await t.pump(const Duration(microseconds: 33333));
      await h.capture('pull_${i.toString().padLeft(2, '0')}');
    }
    await touch.up();
    await t.pump();
    await h.frames('swarm', 34);
    expect(s.swarm, isTrue);
    final slide = await t.startGesture(start);
    for (int i = 0; i < 16; i++) {
      await slide.moveTo(start - Offset((bounds.width - 26) * (i + 1) / 16, 0));
      await t.pump(const Duration(microseconds: 33333));
      await h.capture('slide_${i.toString().padLeft(2, '0')}');
    }
    await slide.up();
    await t.pump();
    await h.frames('snapped', 11);
    expect(s.thinking, isFalse);
    final left = Offset(bounds.left + 16, bounds.top + 22);
    final back = await t.startGesture(left);
    for (int i = 0; i < 12; i++) {
      await back.moveTo(left + Offset(0, 6.0 * (i + 1)));
      await t.pump(const Duration(microseconds: 33333));
      await h.capture('exit_${i.toString().padLeft(2, '0')}');
    }
    await back.up();
    await t.pump();
    await h.frames('reset', 22);
    expect(s.swarm, isFalse);
    await t.tap(keyed('default-reasoning'));
    await t.pump();
    await h.frames('auto', 9);
    expect(s.thinking, isTrue);
    expect(s.effort, isNull);
    await t.drag(keyed('chatgpt-fast'), const Offset(33, 0));
    await t.pump();
    await h.frames('fast', 9);
    expect(s.fast, isTrue);
    Navigator.of(root(t)).pop();
    await h.settle();
    settingsSheet(root(t), s, Appearance(), () {}, true, (v) async => v);
    await h.settle();
    await h.capture('settings');
    expect(find.text('设置'), findsWidgets);
    await t.dragFrom(const Offset(120, 580), const Offset(0, -448));
    await h.settle();
    await h.capture('settings-index');
    Navigator.of(t.element(find.text('设置').first)).pop();
    await h.settle();
  });

  withSurface(
    'reduced motion keeps active tool legible without a timer or a sweep',
    (t) async {
      final s = Sample()
        ..active = true
        ..items = [run('test', '检查代码')];
      final h = Harness(t, source: s);
      await h.mount(reduce: true);
      expect(keyed('summary-sweep'), findsNothing);
      expect(find.text('检查代码'), findsOneWidget);
      s.change([run('first', '检查代码'), run('second', '核对项目配置')]);
      await t.pump();
      expect(find.text('核对项目配置'), findsOneWidget);
      expect(find.text('执行 2 条命令'), findsNothing);
      await t.pumpAndSettle();
    },
  );

  withSurface(
    'opening saved work never exposes hidden source, unstyled markdown or a previous thread',
    (t) async {
      final s = Sample()..current = Lane.agent;
      final h = Harness(t, source: s);
      await h.mount();
      for (int i = 0; i < 3; i++) {
        s.id = 'thread-$i';
        final history = <ChatItem>[
          for (int j = 0; j < 65; j++) ...[
            ChatItem(id: 'q$j', role: 'user', text: '第 $j 轮', startsWork: true),
            ChatItem(
              id: 'a$j',
              role: 'assistant',
              text: '**记录 $j**\n\n- 条目\n- 结果',
            ),
          ],
          ...turn(),
        ];
        s.change(history);
        await t.pump();
        final view = t.state<TranscriptState>(find.byType(Transcript)).reading;
        expect(view.position.extentAfter, lessThan(1));
        final end = t.getRect(
          find.byWidgetPredicate((e) => e is MarkdownBody && e.data == answer),
        );
        expect(end.top, greaterThan(45));
        expect(end.bottom, lessThan(850));
        expect(find.text(intro), findsNothing);
        expect(find.text('hidden machine packet'), findsNothing);
        expect(find.text(answer), findsNothing);
        await h.capture('first_$i');
        await h.settle();
        expect(
          (t
                      .getRect(
                        find.byWidgetPredicate(
                          (e) => e is MarkdownBody && e.data == answer,
                        ),
                      )
                      .top -
                  end.top)
              .abs(),
          lessThan(1),
        );
        await h.capture('after_$i');
      }
    },
  );
}
