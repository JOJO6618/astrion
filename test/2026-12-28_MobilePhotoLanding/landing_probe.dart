// Simulator only. Synthetic album and conversation, real keyboard and picker.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/controls.dart';
import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/keyboard_viewport.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:cross_file/cross_file.dart';
import 'package:flutter/material.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileSettingsSheet/composite_probe.dart' show elements;

class _Photos extends AttachmentSource {
  const _Photos(this.data);
  final ui.Image data;

  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async {
    final pixels = (await data.toByteData(
      format: ui.ImageByteFormat.png,
    ))!.buffer.asUint8List();
    return (
      denied: false,
      limited: false,
      photos: [
        for (var i = 0; i < 15; i++)
          GalleryPhoto(
            id: 'photo-$i',
            thumbnail: () async => pixels,
            open: () async => XFile.fromData(pixels, path: 'image-$i.png'),
          ),
      ],
    );
  }
}

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final report = File('${Directory.systemTemp.path}/photo-landing.csv');
  report.writeAsStringSync('starting');
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawColor(const Color(0xff81b2ac), BlendMode.src);
  final data = await recorder.endRecording().toImage(256, 256);
  final scene = MenuScene()..current = Lane.agent;
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      home: PhoneHome(
        remote: scene.remote,
        conversations: scene,
        preferences: Appearance(),
        disconnect: () {},
        attachmentSource: _Photos(data),
      ),
    ),
  );
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  await wait(1700);
  final root = binding.rootElement!;
  final bar = elements(root).firstWhere((e) => e.widget is Composer);
  Composer composer() => bar.widget as Composer;
  Element byKey(String name) =>
      elements(root).firstWhere((e) => e.widget.key == ValueKey(name));
  void press(Element source) {
    final tap = elements(source).where((e) => e.widget is Tap).firstOrNull;
    if (tap != null) {
      (tap.widget as Tap).onTap!();
      return;
    }
    source.visitAncestorElements((e) {
      if (e.widget case Tap(:final onTap)) {
        onTap!();
        return false;
      }
      return true;
    });
  }

  double centerY(Element e) {
    final box = e.findRenderObject()! as RenderBox;
    return box.localToGlobal(box.size.center(Offset.zero)).dy;
  }

  try {
    final lines = <String>[
      'ms,shown,target,barBottom,lower,upper,slot,progress,width',
    ];
    press(
      elements(bar).firstWhere(
        (e) => e.widget is Tap && (e.widget as Tap).label == 'Attach',
      ),
    );
    await wait(650);
    press(byKey('attachment-photos'));
    await wait(850);
    press(byKey('photo-7'));
    press(byKey('photo-0'));
    await wait(400);
    final button = elements(
      root,
    ).map((e) => e.widget).whereType<LensButton>().firstWhere((w) => w.primary);
    final clock = Stopwatch()..start();
    Element? low, high;
    void collect(Duration _) {
      final ms = clock.elapsedMilliseconds;
      final flight = composer().flight;
      if (flight != null) {
        low ??= byKey('attachment-flight-0');
        high ??= byKey('attachment-flight-1');
      }
      final box = bar.findRenderObject()! as RenderBox;
      final bottom = box.localToGlobal(box.size.bottomCenter(Offset.zero)).dy;
      final target = KeyboardViewport.targetOf(bar);
      final shown = MediaQuery.viewInsetsOf(bar).bottom;
      final slot = elements(bar).where((e) => e.widget is Image).firstOrNull;
      lines.add(
        [
          ms,
          shown,
          target,
          bottom,
          if (low?.mounted == true) centerY(low!) else '',
          if (high?.mounted == true) centerY(high!) else '',
          if (slot != null) centerY(slot) else '',
          if (flight != null) 1 - flight.animation.value else '',
          if (low?.mounted == true)
            (low!.findRenderObject()! as RenderBox).size.width
          else
            '',
        ].join(','),
      );
      if (ms < 1800) binding.addPostFrameCallback(collect);
    }

    button.onTap!();
    binding.addPostFrameCallback(collect);
    await wait(2150);
    report.writeAsStringSync('${lines.join('\n')}\ndone\n');
  } catch (error) {
    report.writeAsStringSync('failed $error');
  }
}
