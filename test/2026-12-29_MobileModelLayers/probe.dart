// Simulator fixture. Manual launches take the locked-panel measurement.
// XCUITest launches reuse the instrumented menu and the normal conversation.
import 'dart:async';
import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart' show CupertinoSwitch;
import 'package:flutter/material.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileSheetEntry/menu_probe.dart' as menu;

class _Locked extends MenuScene {
  _Locked() {
    current = Lane.agent;
    active = true;
    id = 'locked';
  }

  @override
  List<ModelChoice> get models => [
    super.models.first,
    for (var i = 1; i < 12; i++)
      ModelChoice(key: 'item$i', name: 'Model $i', provider: 'OpenAI'),
  ];
}

Iterable<Element> _walk(Element root) sync* {
  yield root;
  final children = <Element>[];
  root.visitChildren(children.add);
  for (final child in children) {
    yield* _walk(child);
  }
}

Future<void> main() async {
  await menu.main();
  final flag = File('${Directory.systemTemp.path}/model-panel-once');
  if (!flag.existsSync()) return;
  final locked = flag.readAsStringSync().trim() == 'locked';
  flag.deleteSync();
  final binding = WidgetsBinding.instance;
  final report = File('${Directory.systemTemp.path}/model-layers.txt');
  report.writeAsStringSync('starting\n');
  await Future<void>.delayed(const Duration(milliseconds: 1800));
  final tree = _walk(binding.rootElement!);
  final home = tree.singleWhere((e) => e.widget is PhoneHome);
  final scene = _Locked()..active = locked;
  unawaited(showModelPicker(home, scene));
  final rows = <String>[];
  final groups = <String>{};
  final statuses = <String>{};
  var correct = true;
  void sample(Duration _) {
    final sheet = tree.where((e) => e.widget is PhoneSheetSurface).firstOrNull;
    if (sheet == null) return;
    final elements = _walk(sheet).toList();
    final views = elements.where((e) => e.widget is UiKitView);
    final ids = views.map(identityHashCode).toList()..sort();
    final previews = elements.where((e) => e.widget is CupertinoSwitch).length;
    final status = ModalRoute.of(sheet)!.animation!.status.name;
    correct = correct && ids.length == 4 && previews == 0;
    groups.add(ids.join(' '));
    statuses.add(status);
    rows.add('$status ${ids.join(' ')} previews=$previews');
    if (status == 'forward' || status == 'reverse') {
      binding.addPostFrameCallback(sample);
    }
  }

  binding.addPostFrameCallback(sample);
  await Future<void>.delayed(const Duration(milliseconds: 1100));
  await binding.endOfFrame;
  for (final e in tree.where((e) => e.widget is Text)) {
    final label = (e.widget as Text).data;
    if (!{'默认推理', '高速模式'}.contains(label)) continue;
    final box = e.findRenderObject()! as RenderBox;
    rows.add('$label ${box.localToGlobal(Offset.zero) & box.size}');
  }
  sample(Duration.zero);
  report.writeAsStringSync('${rows.join('\n')}\nsettled\n');
  // Leave time for simctl to capture the final UIKit composite.
  await Future<void>.delayed(const Duration(seconds: 5));
  Navigator.of(home).pop();
  binding.addPostFrameCallback(sample);
  await Future<void>.delayed(const Duration(milliseconds: 850));
  final stable =
      correct &&
      groups.length == 1 &&
      statuses.containsAll(['forward', 'completed', 'reverse']);
  report.writeAsStringSync('${rows.join('\n')}\nstable=$stable\n');
  scene.dispose();
}
