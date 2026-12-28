// Isolated emulator entry point. No network, account or user history.
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileFrontend/scene.dart';

class _History extends Scene {
  @override
  List<HistorySection> get sections => [
    for (var i = 0; i < 8; i++)
      HistorySection(
        key: 'folder$i',
        title: '工作区 $i',
        workspaceId: '$i',
        lane: Lane.agent,
        threads: [
          for (var n = 0; n < 12; n++)
            ThreadInfo(
              id: '$i-$n',
              title: '测试对话 $i · $n',
              lane: Lane.agent,
              workspaceId: '$i',
            ),
        ],
      ),
  ];
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final data = _History();
  runApp(
    MaterialApp(
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      theme: phoneTheme(Brightness.light),
      darkTheme: phoneTheme(Brightness.dark),
      home: PhoneHome(
        remote: data.remote,
        conversations: data,
        preferences: Appearance(),
        disconnect: () {},
      ),
    ),
  );
}
