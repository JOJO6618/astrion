// Debug simulator entry. The real chat UI runs with synthetic data only.
import 'dart:async';
import 'dart:io';
import 'dart:ui' show FramePhase, FrameTiming;
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileSettingsSheet/composite_probe.dart' show elements;

int percentile(List<int> samples, double fraction) {
  samples.sort();
  return samples[((samples.length - 1) * fraction).round()];
}

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final report = File('${Directory.systemTemp.path}/settings-scroll.txt');
  report.writeAsStringSync('starting\n');
  void log(String text) =>
      report.writeAsStringSync('$text\n', mode: FileMode.append);
  final page = GlobalKey();
  final scene = MenuScene()
    ..current = Lane.agent
    ..id = 'sample';
  final preferences = Appearance();
  runApp(
    MaterialApp(
      theme: phoneTheme(Brightness.dark),
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: PhoneHome(
        key: page,
        remote: scene.remote,
        conversations: scene,
        preferences: preferences,
        disconnect: () {},
      ),
    ),
  );
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  await wait(1500);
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
  await wait(1300);
  final sheet = elements(
    binding.rootElement!,
  ).singleWhere((e) => e.widget is PhoneSheetSurface);
  final scroll =
      elements(sheet).firstWhere((e) => e.widget is Scrollable)
          as StatefulElement;
  final position = (scroll.state as ScrollableState).position;
  final extent = position.maxScrollExtent;
  final nodes = elements(
    sheet,
  ).where((e) => e.widget is RichText).map((e) => e.findRenderObject()).toSet();
  final frames = <FrameTiming>[];
  binding.addTimingsCallback(frames.addAll);
  final original = elements(sheet).where((e) => e.widget is UiKitView).toSet();
  log(
    'home=${page.currentWidget is PhoneHome} extent=$extent labels=${nodes.length}',
  );
  for (final start in [0.0, extent - 320, 0.0, extent - 320]) {
    position.jumpTo(start);
    await wait(200);
    var paints = 0;
    final previous = debugOnProfilePaint;
    debugOnProfilePaint = (object) {
      if (nodes.contains(object)) paints++;
    };
    for (var i = 1; i <= 10; i++) {
      position.jumpTo(start + 3 * i);
      await binding.endOfFrame;
    }
    debugOnProfilePaint = previous;
    await wait(250);
    frames.clear();
    for (final dy in [320.0, 0.0]) {
      await position.animateTo(
        start + dy,
        duration: const Duration(milliseconds: 900),
        curve: Curves.linear,
      );
    }
    await wait(200);
    final stamps = frames
        .map((f) => f.timestampInMicroseconds(FramePhase.vsyncStart))
        .toList();
    final gaps = [
      for (var i = 1; i < stamps.length; i++) stamps[i] - stamps[i - 1],
    ];
    final ui = frames.map((f) => f.buildDuration.inMicroseconds).toList();
    final raster = frames.map((f) => f.rasterDuration.inMicroseconds).toList();
    final controls = elements(sheet).where((e) => e.widget is UiKitView);
    final rect = (scroll.renderObject! as RenderBox);
    final bounds = rect.localToGlobal(Offset.zero) & rect.size;
    final visible = controls.where((e) {
      final box = e.renderObject! as RenderBox;
      return bounds.overlaps(box.localToGlobal(Offset.zero) & box.size);
    }).length;
    log(
      'start=$start switches=$visible/${controls.length} paints/10=$paints frames=${frames.length} uiUs=${percentile(ui, .5)}/${percentile(ui, .95)} rasterUs=${percentile(raster, .5)}/${percentile(raster, .95)} gap95Us=${percentile(gaps, .95)} >25ms=${gaps.where((v) => v > 25000).length}',
    );
  }
  binding.removeTimingsCallback(frames.addAll);
  await position.animateTo(
    0,
    duration: const Duration(milliseconds: 800),
    curve: Curves.linear,
  );
  await wait(250);
  final current = elements(sheet).where((e) => e.widget is UiKitView).toSet();
  if (original.length != 5 ||
      current.length != 5 ||
      !original.containsAll(current)) {
    throw StateError('Native switches changed while scrolling');
  }
  log('done');
}
