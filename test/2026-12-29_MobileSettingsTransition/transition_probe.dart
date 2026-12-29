// Simulator only. Exercise the Flutter callbacks after native menu dismissal.
import 'dart:async';
import 'dart:io';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/library.dart' show Appearance;
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart' show timeDilation;
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileSettingsSheet/composite_probe.dart' show elements;

class _Host implements Remote {
  @override
  String get deviceId => 'fixture';
  @override
  String get deviceName => 'Mac';
  @override
  String get origin => 'https://example.invalid';
  @override
  String get scope => 'fixture';
  @override
  Future<Map<String, dynamic>> get(String path, {String? workspace}) async {
    if (path != '/api/personalization') throw StateError(path);
    return {
      'success': true,
      'data': {'enabled': true, 'use_custom_names': true},
    };
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw StateError('$invocation');
}

class _Scene extends MenuScene {
  @override
  final Remote remote = _Host();
}

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final scene = _Scene()
    ..current = Lane.agent
    ..id = 'sample';
  final report = File('${Directory.systemTemp.path}/transition-stage.txt');
  report.writeAsStringSync('starting');
  final sidebar = Platform.environment['ENTRY'] == 'sidebar';
  runApp(
    MaterialApp(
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
    ),
  );
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  Iterable<Element> tree() => elements(binding.rootElement!);
  await wait(1400);
  final header = tree()
      .map((e) => e.widget)
      .whereType<IosSurface>()
      .firstWhere((w) => w.kind == SurfaceKind.top);
  header.onAction!(sidebar ? 'sidebar' : 'settings');
  if (sidebar) {
    await wait(750);
    tree()
        .map((e) => e.widget)
        .whereType<Tap>()
        .firstWhere((w) => w.label == '设置')
        .onTap!();
  }
  await wait(1100);
  final item = tree().firstWhere(
    (e) => e.widget is Text && (e.widget as Text).data == '个性化',
  );
  final tap = item.findAncestorWidgetOfExactType<Tap>()!;
  report.writeAsStringSync('index');
  await wait(550);
  timeDilation = 12;
  tap.onTap!();
  await wait(120);
  final body = tree().lastWhere(
    (e) => e.widget.key == const ValueKey('settings-body'),
  );
  final route = ModalRoute.of(body)!;
  for (final direction in ['push', 'pop']) {
    final duration = direction == 'push'
        ? route.transitionDuration
        : route.reverseTransitionDuration;
    if (direction == 'pop') {
      tree()
          .map((e) => e.widget)
          .whereType<Tap>()
          .firstWhere((w) => w.label == '返回')
          .onTap!();
    }
    report.writeAsStringSync('$direction ${duration.inMilliseconds}');
    await wait(duration.inMilliseconds * 12 + 180);
    report.writeAsStringSync('rest-$direction');
    await wait(700);
  }
  timeDilation = 1;
  report.writeAsStringSync('done');
}
