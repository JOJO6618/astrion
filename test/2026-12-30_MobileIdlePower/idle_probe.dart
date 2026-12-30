import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/delivery_status.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/summary_motion.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import '../2026-12-27_MobileFrontend/scene.dart';

// Simulator only. Count submitted Flutter frames without requesting a frame
// from the sampling callback. This entry point never connects to the Host.
class _Scene extends Scene {
  @override
  List<TaskInfo> tasks = [];

  void replace(int count) {
    tasks = [
      for (var i = 0; i < count; i++)
        TaskInfo(
          id: 'task$i',
          conversationId: 'thread$i',
          title: '运行中的任务 $i',
          lane: Lane.agent,
          workspaceId: 'demo',
          status: 'running',
        ),
    ];
    notifyListeners();
  }
}

const cases = [
  'control',
  'single',
  'stack',
  'wheel',
  'thinking',
  'tool',
  'replacement',
  'waiting',
  'reduced',
  'capture',
  'resume',
  'complete',
];

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final scene = _Scene()..replace(1);
  final appearance = Appearance();
  final mode = ValueNotifier('control');
  final errors = <String>[];
  final onError = FlutterError.onError;
  FlutterError.onError = (details) {
    errors.add(details.exceptionAsString());
    onError?.call(details);
  };
  var frames = 0;
  binding.addPersistentFrameCallback((_) => frames++);
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: ValueListenableBuilder<String>(
        valueListenable: mode,
        builder: (context, name, _) {
          final waiting = name == 'waiting';
          final reduced = name == 'reduced';
          final capture = name == 'capture';
          final thinking = name == 'thinking';
          return MediaQuery(
            data: MediaQuery.of(context).copyWith(disableAnimations: reduced),
            child: MaterialCapture(
              active: capture,
              child: switch (name) {
                'control' => const Center(child: CircularProgressIndicator()),
                'single' || 'stack' || 'wheel' => PhoneHome(
                  remote: scene.remote,
                  conversations: scene,
                  preferences: appearance,
                  disconnect: () {},
                ),
                _ => Scaffold(
                  body: Center(
                    child: SizedBox(
                      width: 228,
                      child: waiting
                          ? const ResponseWait(sending: false)
                          : SummaryMotion(
                              item: ChatItem(
                                id: 'live',
                                role: thinking ? 'thinking' : 'tool',
                                text: '',
                              ),
                              label: switch (name) {
                                'thinking' => '思考过程',
                                'tool' => '检查文件',
                                _ => '替换后的长标题检查字形、滚动、截断和省略号',
                              },
                              live: name != 'complete',
                              accessory: const SizedBox.shrink(),
                            ),
                    ),
                  ),
                ),
              },
            ),
          );
        },
      ),
    ),
  );
  final results = <String, Object>{};
  for (final name in cases) {
    if (name == 'stack') scene.replace(3);
    if (name == 'wheel') scene.replace(6);
    mode.value = name;
    await Future<void>.delayed(const Duration(milliseconds: 1600));
    final before = frames;
    await Future<void>.delayed(const Duration(milliseconds: 2400));
    final counts = <String, int>{};
    void visit(Element e) {
      final widget = e.widget;
      if (widget is IosSurface) {
        final kind = widget.kind.name;
        counts[kind] = (counts[kind] ?? 0) + 1;
        final effect = widget.options['effect'];
        if (effect is Map && effect['mask'] is Uint8List) {
          counts['maskBytes'] = (effect['mask'] as Uint8List).length;
        }
      }
      if (widget is RunningDot) counts['dots'] = (counts['dots'] ?? 0) + 1;
      e.visitChildren(visit);
    }

    visit(binding.rootElement!);
    results[name] = {'frames': frames - before, ...counts};
    await File('${Directory.systemTemp.path}/idle-motion.json').writeAsString(
      jsonEncode({'results': results, 'errors': errors}),
      flush: true,
    );
  }
}
