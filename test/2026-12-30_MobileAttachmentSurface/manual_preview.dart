// Interactive simulator entry. No Host, Photos access, timers or scripted taps.
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:cross_file/cross_file.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

class _PreviewAlbum extends AttachmentSource {
  final images = List.generate(24, _landscape);

  static Future<Uint8List> _landscape(int i) async {
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder);
    final hue = (184 + i * 43) % 360;
    Color tint(double lightness) =>
        HSLColor.fromAHSL(1, hue.toDouble(), .48, lightness).toColor();
    canvas.drawPaint(
      Paint()
        ..shader = ui.Gradient.linear(Offset.zero, const Offset(75, 316), [
          tint(.37),
          tint(.85),
        ]),
    );
    canvas.drawCircle(
      Offset(65.0 + i * 73 % 256, 68.0 + i * 41 % 120),
      29.0 + i % 6 * 4,
      Paint()..color = const Color(0xffffe2a6),
    );
    for (var n = 0; n < 4; n++) {
      final hill = Path()..moveTo(0, 384);
      for (var j = 0; j <= 6; j++) {
        hill.lineTo(j * 64.0, 149.0 + 38 * n + (i * 97 + j * 29 + n * 19) % 88);
      }
      canvas.drawPath(
        hill
          ..lineTo(384, 384)
          ..close(),
        Paint()..color = tint(.48 - n * .091),
      );
    }
    final image = await recorder.endRecording().toImage(384, 384);
    final result = (await image.toByteData(
      format: ui.ImageByteFormat.png,
    ))!.buffer.asUint8List();
    image.dispose();
    return result;
  }

  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async => (
    denied: false,
    limited: false,
    photos: List.generate(
      72,
      (i) => GalleryPhoto(
        id: 'sample-$i',
        thumbnail: () async =>
            Uint8List.fromList(await images[i % images.length]),
        open: () async => XFile.fromData(
          await images[i % images.length],
          name: 'sample-$i.png',
          mimeType: 'image/png',
        ),
      ),
    ),
  );

  @override
  Future<List<XFile>> album(int count, bool imagesOnly) async => [];
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final scene = MenuScene()
    ..current = Lane.agent
    ..id = 'walk'
    ..items = [
      for (int i = 0; i < 8; i++) ...[
        ChatItem(
          id: 'q$i',
          role: 'user',
          text: '周末去海边，帮我安排一下第 ${i + 1} 天的行程。',
          startsWork: true,
        ),
        ChatItem(
          id: 'a$i',
          messageId: 'm$i',
          role: 'assistant',
          text:
              '上午沿着海边的步道往前走，经过码头，沿着石阶到达灯塔。灯塔下的长椅正好能看见进港的船。\n\n午饭后沿小路走到车站，再去美术馆看展。傍晚从公园东门出去，在海边的咖啡店坐一会儿，等太阳落到海面。',
        ),
      ],
    ];
  runApp(
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: phoneTheme(Brightness.light),
      darkTheme: phoneTheme(Brightness.dark),
      locale: const Locale('zh'),
      supportedLocales: const [Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: PhoneHome(
        remote: scene.remote,
        conversations: scene,
        preferences: Appearance(),
        disconnect: () {},
        attachmentSource: _PreviewAlbum(),
      ),
    ),
  );
}
