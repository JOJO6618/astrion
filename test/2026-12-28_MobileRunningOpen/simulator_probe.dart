// Standalone simulator entry point. No network, real sessions or user documents.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show FramePhase, FrameTiming;

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'simulator_host.dart';

final report = File('${Directory.systemTemp.path}/running-27.jsonl');
void record(Json data) =>
    report.writeAsStringSync('${jsonEncode(data)}\n', mode: FileMode.append);
Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));

void main() {
  report.writeAsStringSync('');
  runZonedGuarded(() async {
    final binding = WidgetsFlutterBinding.ensureInitialized();
    FlutterError.onError = (e) =>
        record({'error': e.exceptionAsString(), 'stack': '${e.stack}'});
    await run(binding);
  }, (e, s) => record({'error': '$e', 'stack': '$s'}));
}

Future<void> run(WidgetsBinding binding) async {
  final host = ProbeHost();
  final c = Conversations(host);
  setConversationLocale('zh');
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: PhoneHome(
        remote: host,
        conversations: c,
        preferences: Appearance(),
        disconnect: () {},
      ),
    ),
  );
  await wait(1500);
  if (c.workspaces.isEmpty) throw StateError('No fixture workspace');
  var measuring = false;
  final frames = <FrameTiming>[];
  final process = <int>[];
  final lists = <int>[], inputs = <int>[];
  binding.addTimingsCallback(frames.addAll);
  binding.addPersistentFrameCallback((_) {
    if (measuring) binding.scheduleFrame();
  });
  debugOnRebuildDirtyWidget = (element, old) {
    if (!measuring) return;
    if (element.widget is Transcript) lists.add(host.now);
    if (element.widget is Composer) inputs.add(host.now);
  };
  c.addListener(() {
    if (measuring && host.responseTime != 0) {
      process.add(host.now - host.responseTime);
      host.responseTime = 0;
    }
  });
  const samples = [
    Scenario('idle', 2, 0),
    Scenario('intent', 2, 6),
    Scenario('idle', 2, 0),
    Scenario('empty', 2, 0),
    Scenario('idle', 65, 0),
    Scenario('empty', 65, 0),
    Scenario('intent', 2, 96),
    Scenario('intent', 65, 96),
    Scenario('snapshot', 2, 96),
    Scenario('snapshot', 65, 96),
    Scenario('intent', 2, 32, v2: false),
    Scenario('snapshot', 2, 32, v2: false),
  ];
  for (final (i, s) in samples.indexed) {
    final id = 'conv_${DateTime.now().microsecondsSinceEpoch}_$i';
    host.prepare(s, id);
    frames.clear();
    lists.clear();
    inputs.clear();
    process.clear();
    final zero = host.now;
    measuring = true;
    binding.scheduleFrame();
    await c.open(
      ThreadInfo(id: id, title: '合成会话', lane: Lane.agent, workspaceId: 'ws'),
    );
    final opened = host.now;
    if (c.error != null || c.running != s.active)
      throw StateError('Open failed ${s.key} ${c.error}');
    await wait(3000);
    final end = host.now;
    measuring = false;
    final filtered = process.skip(1).toList()..sort();
    final label = c.messages.lastOrNull?.label;
    if (s.changes && (filtered.isEmpty || label == '核对项目 0' || label == null)) {
      throw StateError('No live updates in ${s.key}');
    }
    final values = <String, dynamic>{
      'id': i,
      'sample': s.key,
      'load': opened - zero,
      'duration': end - zero,
      'poll': host.polls,
      'snap': host.snapshots,
      'bytes': host.received,
      'last': label,
      'count': filtered.length,
      'processUs': filtered.isEmpty ? null : filtered[filtered.length ~/ 2],
      'list': lists.where((t) => t > opened + 85000).length,
      'input': inputs.where((t) => t > opened + 85000).length,
    };
    c.setActive(false);
    await wait(160);
    final stamps = frames
        .map((frame) => frame.timestampInMicroseconds(FramePhase.vsyncStart))
        .toList();
    final active = stamps
        .where(
          (v) =>
              v - stamps.first > opened - zero + 85000 &&
              v - stamps.first < end - zero,
        )
        .toList();
    if (active.length < 20) throw StateError('Missing frames');
    final gaps = [
      for (var j = 1; j < active.length; j++) active[j] - active[j - 1],
    ];
    record({
      ...values,
      'frames': active.length,
      'above40': gaps.where((v) => v > 40000).length,
      'maxGap': gaps.reduce((a, b) => a > b ? a : b),
      'gaps': gaps,
    });
    await c.newThread();
    c.setActive(true);
    await wait(200);
  }
  c.setActive(false);
  record({'done': true});
}
