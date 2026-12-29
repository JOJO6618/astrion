// Local-only fixture. No paired computers, files or user data.
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileFrontend/scene.dart';

class MenuScene extends Scene {
  String? _level = 'xhigh';
  bool _fast = false, _swarm = false;

  @override
  String? get effort => _level;
  @override
  bool get modelBusy => false;
  @override
  bool get chatgptFastMode => _fast;
  @override
  bool get swarm => _swarm;
  @override
  List<ModelChoice> get models => const [
    ModelChoice(
      key: '6.3 Astra',
      name: '6.3 Astra',
      provider: 'OpenAI',
      isChatgpt: true,
      supportsFastMode: true,
      thinkingOnly: true,
      efforts: ['minimal', 'low', 'medium', 'high', 'xhigh', 'max'],
    ),
    ModelChoice(key: 'astral', name: 'Astral', provider: 'Local'),
  ];
  @override
  Future<void> setModel(
    String model, {
    String? effort,
    bool thinking = true,
    bool? chatgptFastMode,
  }) async {
    _level = effort;
    _fast = chatgptFastMode ?? _fast;
    notifyListeners();
  }

  @override
  Future<void> setSwarm(bool selected) async {
    _swarm = selected;
    notifyListeners();
  }

  @override
  List<HistorySection> get sections => [
    HistorySection(
      key: 'chats',
      title: '聊天',
      lane: Lane.chat,
      threads: history,
    ),
  ];
}

void main() {
  final scene = MenuScene()
    ..id = 'chat-2'
    ..items = [
      for (int i = 0; i < 4; i++) ...[
        ChatItem(
          id: 'q$i',
          role: 'user',
          text: '再看一下出行的安排',
          startsWork: true,
          elapsed: const Duration(seconds: 48),
        ),
        ChatItem(id: 't$i', role: 'thinking', text: '正在整理行程'),
        ChatItem(
          id: 'r$i',
          role: 'tool',
          text: '',
          label: '读取行程安排',
          tool: const ToolDetail(
            name: 'read_file',
            category: 'read',
            target: '旅行计划.md',
            output: '上午去灯塔，午后去美术馆。',
          ),
        ),
        ChatItem(
          id: 's$i',
          role: 'tool',
          text: '',
          label: '检查开放时间',
          tool: const ToolDetail(
            name: 'run_command',
            category: 'command',
            target: 'cat hours.txt',
            output: '美术馆  09:00 – 17:00',
          ),
        ),
        ChatItem(
          id: 'a$i',
          role: 'assistant',
          messageId: 'answer$i',
          text:
              '早上先沿着海边散步，天气晴朗的话，可以在灯塔附近停一会儿。\n\n午饭后沿着小路走到车站。这里离海边很近，步行十分钟左右就到。\n\n**下午的安排**\n\n- 参观市立美术馆\n- 去公园旁边的咖啡店\n- 傍晚回到海边看日落',
        ),
      ],
    ];
  final preferences = Appearance();
  runApp(
    ListenableBuilder(
      listenable: preferences,
      builder: (context, _) => MaterialApp(
        debugShowCheckedModeBanner: false,
        theme: phoneTheme(Brightness.light),
        darkTheme: phoneTheme(Brightness.dark),
        locale: const Locale('zh'),
        supportedLocales: const [Locale('zh')],
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        home: PhoneHome(
          remote: scene.remote,
          conversations: scene,
          preferences: preferences,
          disconnect: () {},
        ),
      ),
    ),
  );
}
