// Standalone simulator entry. Uses the same conversation and distance on
// each pass. FrameTiming reports engine times, not compositor presentation.
import 'dart:io';
import 'dart:ui' show FrameTiming, FramePhase;
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileFrontend/scene.dart';

TranscriptState? _reading(Element element) {
  if (element is StatefulElement && element.state is TranscriptState) {
    return element.state as TranscriptState;
  }
  TranscriptState? found;
  element.visitChildren((child) => found ??= _reading(child));
  return found;
}

Future<void> main() async {
  final report = File('${Directory.systemTemp.path}/astrion-scroll.txt');
  report.writeAsStringSync('SCROLL started\n');
  void log(String line) =>
      report.writeAsStringSync('$line\n', mode: FileMode.append);
  final scene = Scene()
    ..id = 'local'
    ..items = [
      for (var i = 0; i < 36; i++) ...[
        ChatItem(
          id: 'prompt$i',
          role: 'user',
          startsWork: true,
          text: '周末的安排，第 ${i + 1} 天',
          elapsed: const Duration(seconds: 48),
        ),
        ChatItem(id: 'reason$i', role: 'thinking', text: '正在整理行程'),
        ChatItem(
          id: 'reply$i',
          role: 'assistant',
          messageId: 'answer$i',
          text:
              '早上先沿着海边散步，天气晴朗的话，可以在灯塔附近停一会儿。\n\n**下午的安排**\n\n- 参观市立美术馆\n- 去公园旁边的咖啡店\n- 傍晚回到海边看日落',
        ),
      ],
    ];
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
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
  final binding = WidgetsBinding.instance;
  await Future<void>.delayed(const Duration(seconds: 2));
  final reading = _reading(binding.rootElement!)!.reading;
  reading.follow = false;
  final bottom = reading.position.maxScrollExtent - 80;
  final frames = <FrameTiming>[];
  binding.addTimingsCallback(frames.addAll);
  for (var pass = 0; pass < 6; pass++) {
    frames.clear();
    await reading.animateTo(
      pass.isEven ? bottom - 1620 : bottom,
      duration: const Duration(milliseconds: 1800),
      curve: Curves.linear,
    );
    await Future<void>.delayed(const Duration(milliseconds: 160));
    if (frames.length < 2) continue;
    final intervals = <int>[];
    for (var i = 1; i < frames.length; i++) {
      intervals.add(
        frames[i].timestampInMicroseconds(FramePhase.vsyncStart) -
            frames[i - 1].timestampInMicroseconds(FramePhase.vsyncStart),
      );
    }
    String stat(List<int> x) {
      x.sort();
      return [0.5, 0.95]
          .map(
            (q) => (x[((x.length - 1) * q).round()] / 1000).toStringAsFixed(2),
          )
          .join('/');
    }

    log(
      'SCROLL pass=$pass n=${frames.length} vsync=${stat(intervals)} '
      'over25=${intervals.where((x) => x > 25000).length} '
      'raster=${stat(frames.map((f) => f.rasterDuration.inMicroseconds).toList())} '
      'build=${stat(frames.map((f) => f.buildDuration.inMicroseconds).toList())}',
    );
  }
  log('SCROLL complete');
}
