// Isolated simulator recording entry. Only the sync flag and chat data are staged.
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

class _RecordingScene extends MenuScene {
  @override
  bool cached = false;

  void sync(bool value) {
    cached = value;
    notifyListeners();
  }
}

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  setConversationLocale('zh');
  final scene = _RecordingScene()
    ..id = 'local-preview'
    ..items = const [
      ChatItem(id: 'q1', role: 'user', text: '周六想去海边走走，怎么安排？', startsWork: true),
      ChatItem(id: 'a1', role: 'assistant', text: '傍晚去吧。从老码头出发，沿海边栈道走到灯塔，正好能看日落。\n\n回程可以绕到小巷里吃碗海鲜面。'),
      ChatItem(id: 'q2', role: 'user', text: '要带相机吗？', startsWork: true),
      ChatItem(id: 'a2', role: 'assistant', text: '带上吧。太阳落下去以后再等十分钟，灯塔亮起来的时候，天边还有一层淡蓝色。'),
    ];
  runApp(MaterialApp(
    debugShowCheckedModeBanner: false,
    theme: phoneTheme(Brightness.light),
    locale: const Locale('zh'),
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    supportedLocales: const [Locale('zh')],
    home: PhoneHome(
      remote: scene.remote,
      conversations: scene,
      preferences: Appearance(),
      disconnect: () {},
    ),
  ));
  await binding.endOfFrame;
  await Future<void>.delayed(const Duration(milliseconds: 1800));
  for (var i = 0; i < 8; i++) {
    scene.sync(true);
    await Future<void>.delayed(const Duration(milliseconds: 1750));
    scene.sync(false);
    await Future<void>.delayed(const Duration(milliseconds: 1850));
  }
}
