// Simulator-only entry point. No production configuration, network or chats.
import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

final menuEvents = <String>[];

class _Scene extends MenuScene {
  @override
  String get workspaceId => 'fixture';
}

Element? _find(Element root, bool Function(Widget) matches) {
  if (matches(root.widget)) return root;
  Element? found;
  root.visitChildren((child) => found ??= _find(child, matches));
  return found;
}

typedef _Frame = ({
  double wall,
  double vsync,
  double y,
  double height,
  double keyboard,
  double value,
});

class _Entry extends NavigatorObserver {
  final clock = Stopwatch()..start();
  final report = File('${Directory.systemTemp.path}/entry-frame.txt');
  ModalBottomSheetRoute<dynamic>? sheet;
  Element? surface;
  final samples = <_Frame>[];
  int serial = 0;
  String label = 'toolbar';
  double opened = 0;
  double closed = 0;
  double get now => clock.elapsedMicroseconds / 1000;
  void log(String line) =>
      report.writeAsStringSync('$line\n', mode: FileMode.append);

  @override
  void didPush(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (route is! ModalBottomSheetRoute) return;
    sheet = route;
    surface = null;
    samples.clear();
    serial++;
    opened = now;
    closed = 0;
    route.completed.then((_) {
      if (sheet != route) return;
      sheet = null;
      surface = null;
      _write();
    });
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (route == sheet) closed = now;
  }

  // Runs after drawFrame. Sample the displayed layout itself, independently
  // of the route's raw animation value, and do all file IO after dismissal.
  void frame(Duration timestamp) {
    final route = sheet;
    if (route == null ||
        !route.isActive && route.animation?.isDismissed == true)
      return;
    if (surface?.mounted != true) {
      final root = route.subtreeContext;
      if (root is! Element) return;
      surface = _find(root, (widget) => widget is PhoneSheetSurface);
    }
    final box = surface?.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return;
    final view = WidgetsBinding.instance.platformDispatcher.views.first;
    samples.add((
      wall: now,
      vsync: timestamp.inMicroseconds / 1000,
      y: box.localToGlobal(Offset.zero).dy,
      height: box.size.height,
      keyboard: view.viewInsets.bottom / view.devicePixelRatio,
      value: route.animation!.value,
    ));
  }

  void _write() {
    if (menuEvents.isNotEmpty) {
      log('menu ${menuEvents.join(' ')}');
      menuEvents.clear();
    }
    if (samples.length < 2) {
      log('$label missing');
      return;
    }
    final base = WidgetsBinding.instance.platformDispatcher.views.first;
    final screen = base.physicalSize.height / base.devicePixelRatio;
    final top = samples.map((f) => f.y).reduce(math.min);
    final distance = screen - top;
    String fmt(num x) => x.toStringAsFixed(1);
    final incoming = samples.where((f) => f.wall <= closed).toList();
    final visible = incoming.where((f) => f.y < screen - .5).firstOrNull;
    final end = incoming.indexWhere((f) => f.value >= .99999);
    final slide = incoming.take(end < 0 ? incoming.length : end + 1).toList();
    final out = samples.where((f) => f.wall >= closed).toList();
    String jumps(List<_Frame> frames, double prev, double target) {
      final moves = <double>[];
      for (final f in frames) {
        moves.add((f.y - prev).abs());
        prev = f.y;
      }
      moves.add((target - prev).abs());
      return fmt(moves.reduce(math.max) / distance * 100);
    }

    log(
      '$label id=$serial epoch=${DateTime.now().microsecondsSinceEpoch - ((now - opened) * 1000).round()} '
      'px=${fmt(distance)} firstMs=${fmt((visible?.wall ?? 0) - opened)} '
      'firstPct=${fmt((screen - (visible?.y ?? screen)) / distance * 100)} '
      'maxIn=${jumps(slide, screen, top)} maxOut=${jumps(out, top, screen)} '
      'entered=${end < 0 ? -1 : fmt(slide.last.wall - opened)} count=${slide.length}',
    );
    String row(_Frame f) => [
      f.wall - opened,
      f.vsync - samples.first.vsync,
      f.value * 100,
      screen - f.y,
      f.height,
      f.keyboard,
    ].map(fmt).join(',');
    log('in ${slide.map(row).join(' ')}');
    log('out ${out.map(row).join(' ')}');
  }
}

Future<void> main() => entryProbe();

Future<void> entryProbe({bool interactive = false}) async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final probe = _Entry();
  probe.report.writeAsStringSync(
    'start wallMs,vsyncMs,routePct,visiblePx,heightPx,keyboardPx\n',
  );
  final scene = _Scene()
    ..current = Lane.agent
    ..id = 'sample'
    ..items = [
      for (var i = 0; i < 24; i++) ...[
        ChatItem(id: 'u$i', role: 'user', text: '安排旅行 $i', startsWork: true),
        ChatItem(
          id: 'a$i',
          role: 'assistant',
          messageId: 'r$i',
          text:
              '早晨散步。\n\n**下午**\n\n- 看展览\n- 买咖啡\n- 看日落${i == 23 ? '【file:travel.md】' : ''}',
        ),
      ],
    ];
  final page = GlobalKey();
  final hide = ValueNotifier(false);
  runApp(
    MaterialApp(
      navigatorObservers: [probe],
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
  binding.addPersistentFrameCallback(probe.frame);
  if (interactive) return;
  await Future<void>.delayed(const Duration(milliseconds: 1800));
  for (var round = 0; round < 4; round++) {
    hide.value = round == 2;
    await Future<void>.delayed(const Duration(milliseconds: 260));
    for (final kind in ['source', 'simple', 'context', 'model', 'keyboard']) {
      final context = page.currentContext!;
      final root = binding.rootElement!;
      final citation =
          _find(root, (w) => w is Tap && w.label == 'travel.md')?.widget
              as Tap?;
      final composer = _find(root, (w) => w is Composer)?.widget as Composer?;
      probe.label = '$kind round=$round';
      if (kind == 'keyboard') {
        composer!.focus.requestFocus();
        await Future<void>.delayed(const Duration(milliseconds: 1000));
        probe.label +=
            ' ime=${binding.platformDispatcher.views.first.viewInsets.bottom.round()}';
      }
      switch (kind) {
        case 'source':
          citation!.onTap!();
        case 'simple':
          unawaited(
            panel<void>(
              context,
              '测试选项',
              (_) => const SizedBox(
                height: 260,
                child: Center(child: Text('旅行计划')),
              ),
            ),
          );
        case 'context':
          unawaited(contextDetails(context, scene));
        case 'model':
          unawaited(showModelPicker(context, scene).then((_) {}));
        case 'keyboard':
          composer!.onModel!();
      }
      await Future<void>.delayed(const Duration(milliseconds: 650));
      final route = probe.sheet!;
      probe.navigator!.pop();
      await route.completed;
      await Future<void>.delayed(const Duration(milliseconds: 255));
    }
  }
  probe.log('done');
}
