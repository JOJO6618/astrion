// Standalone iOS simulator entry. Only synthetic messages, no host or account.
import 'dart:async';
import 'dart:io';
import 'dart:ui' show FramePhase, FrameTiming;
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

class _SheetScene extends MenuScene {
  @override
  String get workspaceId => 'fixture';
}

VoidCallback? _citation(Element root) {
  final widget = root.widget;
  if (widget is Tap && widget.label == 'travel.md') return widget.onTap;
  VoidCallback? result;
  root.visitChildren((child) => result ??= _citation(child));
  return result;
}

class _Observer extends NavigatorObserver {
  ModalBottomSheetRoute<dynamic>? sheet;
  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (route is ModalBottomSheetRoute && previousRoute != null) sheet = route;
  }
}

// Inspect only the modal subtree after settling. The conversation underneath
// legitimately has UIKit views. Traversal must not affect the timed slide.
int _platformViews(BuildContext context) {
  var count = 0;
  void visit(Element element) {
    if (element.widget is UiKitView) count++;
    element.visitChildren(visit);
  }

  context.visitChildElements(visit);
  return count;
}

Future<void> main() async {
  final report = File('${Directory.systemTemp.path}/astrion-sheet.txt');
  report.writeAsStringSync('start\n');
  void log(String row) =>
      report.writeAsStringSync('$row\n', mode: FileMode.append);
  final scene = _SheetScene()
    ..current = Lane.agent
    ..id = 'sample'
    ..items = [
      for (int i = 0; i < 24; i++) ...[
        ChatItem(id: 'u$i', role: 'user', text: '安排旅行 $i', startsWork: true),
        ChatItem(
          id: 'a$i',
          role: 'assistant',
          text:
              '早晨散步。\n\n**下午**\n\n- 看展览\n- 买咖啡\n- 看日落${i == 23 ? '【file:travel.md】' : ''}',
          messageId: 'r$i',
        ),
      ],
    ];
  final page = GlobalKey();
  final observe = _Observer();
  final hide = ValueNotifier(false);
  runApp(
    MaterialApp(
      navigatorObservers: [observe],
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      locale: const Locale('zh'),
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      supportedLocales: const [Locale('zh')],
      home: ValueListenableBuilder<bool>(
        valueListenable: hide,
        builder: (context, active, child) =>
            MaterialCapture(active: active, child: child!),
        child: PhoneHome(
          key: page,
          remote: scene.remote,
          conversations: scene,
          preferences: Appearance(),
          disconnect: () {},
        ),
      ),
    ),
  );
  final binding = WidgetsBinding.instance;
  final frames = <FrameTiming>[];
  binding.addTimingsCallback(frames.addAll);
  await Future<void>.delayed(const Duration(milliseconds: 1800));
  const pause = Duration(milliseconds: 220);
  for (final masked in [false, true, false, true]) {
    hide.value = masked;
    await Future<void>.delayed(pause);
    for (final kind in ['source', 'simple', 'context', 'model', 'plain']) {
      final open = _citation(binding.rootElement!);
      if (open == null) {
        log('missing citation');
        return;
      }
      frames.clear();
      final timer = Stopwatch()..start();
      final context = page.currentContext!;
      switch (kind) {
        case 'source':
          open();
        case 'simple':
          unawaited(
            panel<void>(
              context,
              '测试选项',
              (c) => const SizedBox(
                height: 260,
                child: Center(child: Text('旅行计划')),
              ),
            ),
          );
        case 'context':
          unawaited(contextDetails(context, scene));
        case 'model':
          unawaited(showModelPicker(context, scene).then((_) {}));
        case 'plain':
          unawaited(
            showModalBottomSheet<void>(
              context: context,
              builder: (c) => const SizedBox(
                height: 320,
                child: Center(child: Text('旅行计划')),
              ),
            ),
          );
      }
      final route = observe.sheet!;
      final animation = route.animation!;
      final ticks = <int>[];
      final done = Completer<void>();
      int? firstMotion;
      void tick() {
        ticks.add(timer.elapsedMicroseconds);
        if (animation.value > 0) firstMotion ??= timer.elapsedMilliseconds;
      }

      void status(AnimationStatus s) {
        if (s == AnimationStatus.completed && !done.isCompleted)
          done.complete();
      }

      animation.addListener(tick);
      animation.addStatusListener(status);
      await done.future.timeout(const Duration(seconds: 6));
      final elapsed = timer.elapsedMilliseconds;
      animation.removeListener(tick);
      animation.removeStatusListener(status);
      await Future<void>.delayed(pause);
      String stat(List<int> x) {
        if (x.isEmpty) return '-';
        x.sort();
        return [.5, .95, 1]
            .map(
              (q) =>
                  (x[((x.length - 1) * q).round()] / 1000).toStringAsFixed(1),
            )
            .join('/');
      }

      int vs(int i) => frames[i].timestampInMicroseconds(FramePhase.vsyncStart);
      final views = _platformViews(route.subtreeContext!);
      log(
        'mask=$masked $kind duration=$elapsed n=${ticks.length} frames=${frames.length} first=${(ticks.first / 1000).round()} motion=$firstMotion uiKit=$views '
        'gap=${stat([for (var i = 1; i < ticks.length; i++) ticks[i] - ticks[i - 1]])} '
        'vsync=${stat([for (var i = 1; i < frames.length; i++) vs(i) - vs(i - 1)])} '
        'build=${stat([for (final f in frames) f.buildDuration.inMicroseconds])} '
        'raster=${stat([for (final f in frames) f.rasterDuration.inMicroseconds])}',
      );
      observe.navigator!.pop();
      await route.completed;
      await Future<void>.delayed(pause);
    }
  }
  binding.removeTimingsCallback(frames.addAll);
  log('done');
}
