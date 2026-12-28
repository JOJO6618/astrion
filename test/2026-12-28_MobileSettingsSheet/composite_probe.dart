// Simulator-only fixture. No access to real conversations or settings.
import 'dart:async';
import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart' show CupertinoSwitch;
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

Iterable<Element> elements(Element node) sync* {
  yield node;
  final children = <Element>[];
  node.visitChildren(children.add);
  for (final child in children) {
    yield* elements(child);
  }
}

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final report = File('${Directory.systemTemp.path}/settings-probe.txt');
  report.writeAsStringSync('starting');
  final page = GlobalKey();
  final scene = MenuScene()
    ..current = Lane.agent
    ..id = 'sample';
  final preferences = Appearance();
  final light =
      Platform.environment['SETTINGS_LIGHT'] == '1' ||
      File('${Directory.systemTemp.path}/light-mode').existsSync();
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(light ? Brightness.light : Brightness.dark),
      locale: const Locale('zh'),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: const [Locale('zh')],
      home: PhoneHome(
        key: page,
        remote: scene.remote,
        conversations: scene,
        preferences: preferences,
        disconnect: () {},
      ),
    ),
  );
  await Future<void>.delayed(const Duration(milliseconds: 1600));
  final frames = <String>[];
  Element? surface;
  binding.addPersistentFrameCallback((_) {
    if (surface != null && !surface!.mounted) return;
    surface ??= elements(binding.rootElement!).where((e) => e.widget is PhoneSheetSurface).firstOrNull;
    if (surface == null) return;
    final stage = ModalRoute.of(surface!)!.animation!.status;
    if (stage == AnimationStatus.completed && frames.lastOrNull?.startsWith('completed ') == true) return;
    final switches = <int>[];
    var flutter = 0, hidden = 0;
    for (final e in elements(surface!)) {
      if (e.widget is CupertinoSwitch) flutter++;
      if (e.widget is! UiKitView) continue;
      switches.add(identityHashCode((e as StatefulElement).state));
      e.visitAncestorElements((parent) {
        if (parent.widget case Offstage(offstage: true)) hidden++;
        return parent != surface;
      });
    }
    frames.add('${stage.name} flutter=$flutter hidden=$hidden native=${switches.join(',')}');
  });
  unawaited(
    settingsSheet(
      page.currentContext!,
      scene,
      preferences,
      () {},
      false,
      (v) async => v,
    ),
  );
  await Future<void>.delayed(const Duration(milliseconds: 1300));
  final tree = elements(binding.rootElement!);
  final sheet = tree.singleWhere((e) => e.widget is PhoneSheetSurface);
  final scroll = elements(sheet).firstWhere((e) => e.widget is Scrollable);
  final position = (scroll as StatefulElement).state as ScrollableState;
  Future<void> measure(String name) async {
    await binding.endOfFrame;
    final rows = <String>[];
    for (final e in elements(sheet)) {
      final widget = e.widget;
      if (widget is! Text && widget is! UiKitView) continue;
      final box = e.findRenderObject() as RenderBox?;
      if (box == null || !box.hasSize) continue;
      final origin = box.localToGlobal(Offset.zero);
      rows.add(
        '${widget is Text ? widget.data : 'UIKit'}|${origin.dx}|${origin.dy}|${box.size.width}|${box.size.height}',
      );
    }
    report.writeAsStringSync(
      '$name ${MediaQuery.devicePixelRatioOf(sheet)} ${ModalRoute.of(sheet)!.animation!.status.name}\n${rows.join('\n')}',
    );
  }

  await measure('rest');
  if (File('${Directory.systemTemp.path}/interactive').existsSync()) return;
  for (final offset in [140.0, 350.0, 0.0]) {
    await Future<void>.delayed(const Duration(seconds: 2));
    if (offset == 0) {
      // Cull every native switch before checking the return to the top.
      position.position.jumpTo(position.position.maxScrollExtent);
      await Future<void>.delayed(const Duration(milliseconds: 300));
    }
    await position.position.animateTo(
      offset,
      duration: const Duration(milliseconds: 400),
      curve: Curves.easeOut,
    );
    await Future<void>.delayed(const Duration(milliseconds: 460));
    await measure('scroll${offset.toInt()}');
  }
  await Future<void>.delayed(const Duration(seconds: 2));
  if (!sheet.mounted) return;
  Navigator.of(sheet).pop();
  await Future<void>.delayed(const Duration(milliseconds: 750));
  File('${Directory.systemTemp.path}/settings-motion.txt').writeAsStringSync(frames.join('\n'));
}
