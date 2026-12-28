// Simulator-only fixture. Record geometry, never input values or screenshots.
import 'dart:io';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileFrontend/scene.dart';

class _Sample extends Scene {
  @override
  List<TaskInfo> get tasks => const [
    TaskInfo(
      id: 't',
      conversationId: 'sample',
      title: 'Sample',
      lane: Lane.agent,
      status: 'running',
    ),
  ];
}

void main() {
  final scene = _Sample()..current = Lane.agent;
  runApp(
    MaterialApp(
      theme: phoneTheme(Brightness.dark),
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
  final file = File(
    '${Directory.systemTemp.path}/input-geometry.csv',
  ).openWrite();
  final clock = Stopwatch()..start();
  Element? bar, workspace;
  void locate(Element element) {
    if (element.widget is Composer) bar = element;
    if (element.widget.key == const ValueKey('welcome-workspace'))
      workspace = element;
    if (bar == null || workspace == null) element.visitChildren(locate);
  }

  String? last;
  binding.addPersistentFrameCallback((_) {
    if (bar?.mounted != true || workspace?.mounted != true) {
      bar = workspace = null;
      binding.rootElement?.visitChildren(locate);
    }
    final target = bar;
    if (target == null || workspace == null) return;
    final box = target.findRenderObject() as RenderBox;
    final content = workspace!.findRenderObject() as RenderBox;
    final view = View.of(target);
    final media = target.getInheritedWidgetOfExactType<MediaQuery>()!.data;
    final bottom =
        media.size.height - box.localToGlobal(Offset(0, box.size.height)).dy;
    final values = [
      view.viewInsets.bottom / view.devicePixelRatio,
      media.viewInsets.bottom,
      bottom,
      box.size.height,
      content.localToGlobal(Offset.zero).dy,
    ].map((n) => n.toStringAsFixed(1)).join(',');
    if (values == last) return;
    last = values;
    file.writeln('${clock.elapsedMilliseconds},$values');
  });
}
