// Simulator-only diagnostic. The uniform album makes one-pixel seams measurable.
import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/attachments/picker.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/rendering.dart' show RenderOffstage;
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart' show timeDilation;
import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileSettingsSheet/composite_probe.dart' show elements;

class _Album extends AttachmentSource {
  _Album(this.bytes);
  final Uint8List bytes;
  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async => (
    denied: false,
    limited: false,
    photos: List.generate(
      21,
      (i) => GalleryPhoto(
        id: 'tile-$i',
        thumbnail: () async => bytes,
        open: () => throw UnsupportedError('No originals'),
      ),
    ),
  );
}

Future<void> main() => probeGallery(MenuScene.new);

Future<void> probeGallery(
  MenuScene Function() createScene, {
  Element Function(Element root)? target,
}) async {
  final binding = WidgetsFlutterBinding.ensureInitialized();
  final scene = createScene();
  final prefs = Appearance();
  final dark = binding.platformDispatcher.platformBrightness == Brightness.dark;
  final report = File('${Directory.systemTemp.path}/gallery-edge-state.txt');
  report.writeAsStringSync('starting');
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawColor(
    dark ? const Color(0xff423841) : const Color(0xffaebcca),
    BlendMode.src,
  );
  final image = await recorder.endRecording().toImage(128, 128);
  final bytes = (await image.toByteData(
    format: ui.ImageByteFormat.png,
  ))!.buffer.asUint8List();
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(dark ? Brightness.dark : Brightness.light),
      home: PhoneHome(
        remote: scene.remote,
        conversations: scene,
        preferences: prefs,
        disconnect: () {},
      ),
    ),
  );
  Future<void> wait(int ms) => Future<void>.delayed(Duration(milliseconds: ms));
  await wait(1600);
  final composer = elements(
    binding.rootElement!,
  ).firstWhere((e) => e.widget is Composer);
  final input = elements(composer).firstWhere((e) => e.widget is Glass);
  final material = target?.call(binding.rootElement!) ?? input;
  final box = material.findRenderObject()! as RenderBox;
  final frame = box.localToGlobal(Offset.zero) & box.size;
  final anchor = (input.findRenderObject()! as RenderBox).localToGlobal(
    Offset.zero,
  );
  final ratio = View.of(composer).devicePixelRatio;
  void mark(String state) => report.writeAsStringSync(
    '$state ${frame.left * ratio} ${frame.top * ratio} ${frame.right * ratio} ${frame.bottom * ratio}',
  );
  mark('before');
  await wait(1250);
  unawaited(
    pickAttachments(
      composer,
      anchor: anchor & const Size.square(44),
      cover: (composer.widget as Composer).attachmentCover,
      remaining: 9,
      source: _Album(bytes),
      onFlight: (_) {},
    ),
  );
  await wait(750);
  final icon = elements(
    binding.rootElement!,
  ).firstWhere((e) => e.widget.key == const ValueKey('attachment-photos'));
  timeDilation = 8;
  icon.visitAncestorElements((e) {
    if (e.widget case Tap(:final onTap)) {
      onTap!();
      return false;
    }
    return true;
  });
  mark('opening');
  await wait(3400);
  timeDilation = 1;
  final layer =
      elements(material)
              .singleWhere(
                (e) =>
                    e.widget is Offstage &&
                    (e.widget as Offstage).child is UiKitView,
              )
              .findRenderObject()!
          as RenderOffstage;
  // Sample production without touching its state, then deliberately reproduce
  // the old artifact as a positive control with only this view re-enabled.
  if (!layer.offstage) throw StateError('Glass still painting under album');
  mark('covered');
  await wait(1500);
  layer.offstage = false;
  await wait(600);
  mark('control');
  await wait(1500);
  layer.offstage = true;
  await wait(600);
  mark('hidden');
  await wait(1500);
  if (!composer.mounted) throw StateError('Composer unmounted');
  final nav = Navigator.of(composer, rootNavigator: true);
  await nav.maybePop();
  await binding.endOfFrame;
  if (layer.offstage) throw StateError('Glass not restored on back');
  await wait(650);
  await nav.maybePop();
  await wait(1000);
  if (!layer.attached || layer.offstage) throw StateError('Glass lost on exit');
  mark('after');
  await wait(1350);
  mark('done');
}
