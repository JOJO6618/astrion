// Simulator only. Keep the native material views behind the model sheet.
import 'dart:async';
import 'dart:io';

import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';

import '../2026-12-28_MobileSheetEntry/entry_probe.dart' show entryProbe;

Iterable<Element> _elements(Element root) sync* {
  yield root;
  final children = <Element>[];
  root.visitChildren(children.add);
  for (final child in children) {
    yield* _elements(child);
  }
}

Future<void> main() async {
  final report = File('${Directory.systemTemp.path}/model-header.txt');
  report.writeAsStringSync('starting');
  await entryProbe(interactive: true);
  final binding = WidgetsBinding.instance;
  await binding.endOfFrame;
  await Future<void>.delayed(const Duration(milliseconds: 1800));
  final tree = _elements(binding.rootElement!);
  final home = tree.singleWhere((e) => e.widget is PhoneHome);
  final scene = (home.widget as PhoneHome).conversations!;
  unawaited(showModelPicker(home, scene));
  await Future<void>.delayed(const Duration(milliseconds: 1200));
  await binding.endOfFrame;
  final sheet = tree.singleWhere((e) => e.widget is PhoneSheetSurface);
  final controls = _elements(sheet).where((e) => e.widget is UiKitView);
  final header = tree.singleWhere((e) => e.widget is PhoneSheetHeader);
  final box = header.findRenderObject()! as RenderBox;
  final origin = box.localToGlobal(Offset.zero);
  final animation = ModalRoute.of(header)!.animation!;
  report.writeAsStringSync(
    '${animation.status.name} ${controls.length} ${origin.dx} ${origin.dy} '
    '${box.size.width} ${box.size.height}',
  );
}
