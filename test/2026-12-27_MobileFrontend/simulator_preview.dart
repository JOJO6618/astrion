// Alternate entry for native simulator validation. Never imported by the app.
import 'dart:io' show Platform;
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' as menus;
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'scene.dart';

Iterable<Widget> widgets(Element root) sync* {
  yield root.widget;
  final children = <Element>[];
  root.visitChildren(children.add);
  for (final child in children) {
    yield* widgets(child);
  }
}

Iterable<T> visible<T extends Widget>() =>
    widgets(WidgetsBinding.instance.rootElement!).whereType<T>();

Future<void> main() async {
  if (Platform.isIOS) {
    menus.main();
    return;
  }
  final scene = Scene()
    ..id = 'local'
    ..items = [
      for (int i = 0; i < 3; i++) ...[
        ChatItem(
          id: 'input$i',
          role: 'user',
          startsWork: true,
          text: '再看一下出行的安排',
          elapsed: const Duration(seconds: 48),
        ),
        ChatItem(id: 'work$i', role: 'thinking', text: '正在整理行程'),
        ChatItem(
          id: 'reply$i',
          role: 'assistant',
          messageId: 'answer$i',
          text:
              '早上先沿着海边散步，天气晴朗的话，可以在灯塔附近停一会儿。\n\n午饭后沿着小路走到车站。这里离海边很近，步行十分钟左右就到。\n\n**下午的安排**\n\n- 参观市立美术馆\n- 去公园旁边的咖啡店\n- 傍晚回到海边看日落',
        ),
      ],
    ];
  final nav = GlobalKey<NavigatorState>();
  runApp(
    MaterialApp(
      navigatorKey: nav,
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      darkTheme: phoneTheme(Brightness.dark),
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: PhoneHome(
        remote: scene.remote,
        conversations: scene,
        preferences: Appearance(),
        disconnect: () {},
      ),
    ),
  );
  Future<void> pause(int ms) =>
      Future<void>.delayed(Duration(milliseconds: ms));
  void activate(String key) =>
      visible<Tap>().firstWhere((tap) => tap.key == ValueKey(key)).onTap!();
  await pause(4000);
  activate('reply-options:reply2');
  await pause(3000);
  nav.currentState!.pop();
  await pause(900);
  final input = visible<TextField>().first;
  input.focusNode!.requestFocus();
  await pause(2800);
  input.controller!.text = '第一行\n第二行\n第三行';
  await pause(2600);
  input.controller!.clear();
  input.focusNode!.unfocus();
  await pause(1100);
  activate('history');
  await pause(3600);
  visible<HistoryGlass>().first.close();
  await pause(1400);
  visible<Tap>().firstWhere((tap) => tap.label == '添加附件').onTap!();
}
