// Simulator-only reproduction of adding one image and then three more.
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/controls.dart';
import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/keyboard_viewport.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:camera_platform_interface/camera_platform_interface.dart'
    show CameraPlatform;
import 'package:cross_file/cross_file.dart';
import 'package:flutter/material.dart';
import 'probe_camera.dart';
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileSettingsSheet/composite_probe.dart' show elements;

class _Album extends AttachmentSource {
  final photos = <GalleryPhoto>[];
  Future<void> prepare() async {
    for (var i = 0; i < 16; i++) {
      final fill = switch (i) {
        4 => 0xffc03058,
        5 => 0xff148e65,
        2 => 0xff5150cf,
        1 => 0xffbc6315,
        _ => 0xff244456,
      };
      final picture = ui.PictureRecorder();
      Canvas(picture).drawColor(Color(fill), BlendMode.src);
      final image = await picture.endRecording().toImage(256, 256);
      final bytes = (await image.toByteData(
        format: ui.ImageByteFormat.png,
      ))!.buffer.asUint8List();
      image.dispose();
      photos.add(
        GalleryPhoto(
          id: 'tile-$i',
          thumbnail: () async => bytes,
          open: () async {
            await Future<void>.delayed(
              Duration(milliseconds: i == 4 ? 195 : 103),
            );
            return XFile.fromData(
              Uint8List.fromList(bytes),
              path: 'fixture-$i.png',
            );
          },
        ),
      );
    }
  }

  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async => (denied: false, limited: false, photos: photos);
}

Future<void> main() async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final output = File('${Directory.systemTemp.path}/attachment-handoff.csv');
  output.writeAsStringSync('starting');
  final source = _Album();
  await source.prepare();
  CameraPlatform.instance = ProbeCamera(
    (await source.photos.first.thumbnail())!,
  );
  final data = MenuScene()..current = Lane.agent;
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      home: PhoneHome(
        remote: data.remote,
        preferences: Appearance(),
        conversations: data,
        disconnect: () {},
        attachmentSource: source,
      ),
    ),
  );
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  try {
    await wait(1750);
    final root = binding.rootElement!;
    final bar = elements(root).firstWhere((e) => e.widget is Composer);
    Composer composer() => bar.widget as Composer;
    Element? keyed(String key) =>
        elements(root).where((e) => e.widget.key == ValueKey(key)).firstOrNull;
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

    composer().focus.requestFocus();
    await wait(1300);
    final lines = <String>[
      'batch,ms,progress,shown,target,x,y,goalX,goalY,glass',
    ];
    for (final picks in [
      [4],
      [5, 2, 1],
      <int>[], // Camera
    ]) {
      final count = picks.isEmpty ? 1 : picks.length;
      final previousCount = composer().files.length;
      press(
        elements(bar).firstWhere(
          (e) => e.widget is Tap && (e.widget as Tap).label == 'Attach',
        ),
      );
      await wait(600);
      press(keyed(picks.isEmpty ? 'attachment-camera' : 'attachment-photos')!);
      await wait(850);
      if (picks.isEmpty) {
        final shutter = elements(root)
            .map((e) => e.widget)
            .whereType<Tap>()
            .firstWhere((tap) => tap.label == 'Take photo');
        shutter.onTap!();
        await wait(400);
      }
      for (final i in picks) {
        press(keyed('tile-$i')!);
        await wait(195);
      }
      await wait(370);
      final add = elements(root)
          .map((e) => e.widget)
          .whereType<LensButton>()
          .firstWhere((b) => b.primary);
      final time = Stopwatch()..start();
      Element? tile;
      void record(Duration _) {
        final flight = composer().flight;
        if (flight != null) {
          tile ??= keyed('attachment-flight-0');
          final file = composer().files[previousCount];
          final target =
              flight.target(file)?.currentContext?.findRenderObject()
                  as RenderBox?;
          if (tile?.mounted == true && target != null && target.hasSize) {
            final box = tile!.findRenderObject()! as RenderBox;
            final pos = box.localToGlobal(box.size.center(Offset.zero));
            final goal = target.localToGlobal(target.size.center(Offset.zero));
            lines.add(
              [
                picks.length,
                time.elapsedMilliseconds,
                1 - flight.animation.value,
                MediaQuery.viewInsetsOf(bar).bottom,
                KeyboardViewport.targetOf(bar),
                pos.dx,
                pos.dy,
                goal.dx,
                goal.dy,
                elements(bar)
                    .where((e) => e.widget is Glass)
                    .map((e) => (e.widget as Glass).suspendNative)
                    .first,
              ].join(','),
            );
          }
        }
        if (time.elapsedMilliseconds < 1450)
          binding.addPostFrameCallback(record);
      }

      add.onTap!();
      binding.addPostFrameCallback(record);
      await wait(1800);
      if (composer().files.length != previousCount + count) {
        throw StateError('wrong attachment count');
      }
    }
    output.writeAsStringSync('${lines.join('\n')}\ndone\n');
  } catch (error) {
    output.writeAsStringSync('failed $error');
  }
}
