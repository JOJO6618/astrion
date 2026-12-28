// Render with --dart-define=ATTACHMENT_PROOF_DIR=/private/tmp/astrion-attachments-...
// and --dart-define=ATTACHMENT_FONT=<local CJK font path> to inspect every
// frame. Only synthetic chat text, thumbnails and a camera test pattern appear.
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/attachments/picker.dart';
import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

import 'picker_test.dart' show Camera, Source, surface, image;

const _folder = String.fromEnvironment('ATTACHMENT_PROOF_DIR');
const _font = String.fromEnvironment('ATTACHMENT_FONT');
const _ratio = 592 / 402;

// Upper edge y (pixels, 592x1280), sampled at 30 Hz from the reference.
// Blur and video compression leave some uncertainty on moving edges. Only
// coordinates are retained. Private photos, camera frames and text stay local.
const _topSamples = {
  // Menu from +, t=51.933s
  'menu': [1110, 996, 943, 906, 884, 879, 871, 867, 868, 869, 870, 871, 871],
  // Menu to recent photos, t=55.367s
  'photos': [871, 769, 691, 606, 586, 555, 540, 531, 526, 523, 521, 520, 520],
  // Camera back to menu, t=65.867s
  'return': [519, 553, 634, 704, 761, 793, 835, 852, 859, 865, 867, 869, 870],
  // Tap outside the menu (t=52.833s) or photos (t=57s). After 200 ms
  // the tray is no longer distinct enough to measure its edge reliably.
  'dismiss': [871, 912, 975, 1028, 1071, 1099, 1108],
  'collapse': [519, 585, 735, 878, 989, 1061, 1099],
};

class _CameraScene extends Camera {
  @override
  Widget buildPreview(int cameraId) => const DecoratedBox(
    decoration: BoxDecoration(
      gradient: LinearGradient(
        begin: Alignment.topLeft,
        end: Alignment.bottomRight,
        colors: [
          Color(0xff522314),
          Color(0xff7d4732),
          Color(0xffbda896),
          Color(0xffead8ba),
          Color(0xff5f3a3c),
        ],
        stops: [0, .42, .63, .74, 1],
      ),
    ),
  );
}

class _Album extends Source {
  final pictures = <Uint8List>[];

  Future<void> draw() async {
    for (var i = 0; i < 12; i++) {
      final recorder = ui.PictureRecorder();
      final canvas = Canvas(recorder);
      final hue = ((i * 63 + 27) % 360).toDouble();
      Color tone(double brightness) =>
          HSVColor.fromAHSV(1, hue, .46, brightness).toColor();
      canvas.drawPaint(
        Paint()
          ..shader = ui.Gradient.linear(Offset.zero, const Offset(140, 175), [
            tone(.25),
            tone(.67),
          ]),
      );
      canvas.drawCircle(
        Offset(54.0 + (i % 3) * 31, 55),
        24,
        Paint()..color = tone(.98),
      );
      canvas.drawCircle(
        Offset(56.0 + (i % 4) * 17, 240),
        134,
        Paint()..color = tone(.39),
      );
      final scene = recorder.endRecording();
      final tile = await scene.toImage(180, 180);
      final data = await tile.toByteData(format: ui.ImageByteFormat.png);
      pictures.add(data!.buffer.asUint8List());
      tile.dispose();
      scene.dispose();
    }
  }

  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async => (
    denied: false,
    limited: false,
    photos: List.generate(
      24,
      (i) => GalleryPhoto(
        id: 'photo-$i',
        thumbnail: () async =>
            pictures.isEmpty ? image : pictures[i % pictures.length],
        open: () async => XFile.fromData(image, path: '$i.png'),
      ),
    ),
  );
}

class _Backdrop extends StatelessWidget {
  const _Backdrop(this.source, this.editor, this.focus);

  final _Album source;
  final TextEditingController editor;
  final FocusNode focus;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: Stack(
      children: [
        for (final top in [-100.0, 205.0, 580.0])
          Positioned(
            top: top,
            left: 22,
            right: 76,
            child: Container(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(23),
                color: context.wash,
              ),
              padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 14),
              child: Text(
                '今天准备了三种拍摄方案。傍晚时分从海边出发，沿木栈道向西，过桥后步行到山坡。'
                '最后一组等灯亮了再拍，记得带上三脚架和暖色小灯。\n\n'
                '回程在街口见面，先选几张自己喜欢的照片，我会按照时间顺序把它们排成一组。\n\n'
                '如果明天下雨，室内方案也可以照常进行。',
                maxLines: top == -100 ? 11 : 15,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 16,
                  height: 1.23,
                  color: context.ink,
                ),
              ),
            ),
          ),
        const Positioned(
          top: 55,
          left: 20,
          child: Glass(
            child: SizedBox.square(
              dimension: 42,
              child: Icon(CupertinoIcons.line_horizontal_3_decrease),
            ),
          ),
        ),
        const Positioned(
          top: 55,
          right: 20,
          child: Glass(
            child: SizedBox.square(
              dimension: 42,
              child: Icon(CupertinoIcons.phone),
            ),
          ),
        ),
        Positioned(
          bottom: 72,
          left: 0,
          right: 0,
          child: Composer(
            controller: editor,
            focus: focus,
            lane: Lane.asta,
            files: const [],
            model: '',
            effort: '',
            running: false,
            busy: false,
            enabled: true,
            listening: false,
            onSubmit: (_) {},
            onRemove: (_) {},
            onModel: null,
            onStop: null,
            onMic: () {},
            onPick: (anchor, currentAnchor) => pickAttachments(
              context,
              anchor: anchor,
              currentAnchor: currentAnchor,
              remaining: 5,
              source: source,
            ),
          ),
        ),
        const Positioned(
          bottom: 20,
          left: 90,
          right: 90,
          child: SizedBox(
            height: 43,
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Icon(CupertinoIcons.house),
                Icon(CupertinoIcons.sparkles),
                Icon(CupertinoIcons.square_grid_2x2),
              ],
            ),
          ),
        ),
      ],
    ),
  );
}

void main() {
  testWidgets(
    '30 fps geometry at 402 × 869 points, native composer and attachment controls',
    (tester) async {
      final album = _Album();
      final savedShadows = debugDisableShadows;
      debugDisableShadows = false;
      addTearDown(() => debugDisableShadows = savedShadows);
      final original = CameraPlatform.instance;
      final camera = _CameraScene();
      CameraPlatform.instance = camera;
      addTearDown(() => CameraPlatform.instance = original);
      final editor = TextEditingController();
      final focus = FocusNode();
      addTearDown(editor.dispose);
      addTearDown(focus.dispose);
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(402, 869);
      tester.view.viewPadding = const FakeViewPadding(top: 54, bottom: 34);
      tester.view.padding = const FakeViewPadding(top: 54, bottom: 34);
      addTearDown(tester.view.reset);

      if (_folder.isNotEmpty) {
        expect(_folder, startsWith('/private/tmp/astrion-attachments-'));
        expect(Directory(_folder).existsSync(), isTrue);
        await tester.runAsync(() async {
          final icons = FontLoader('packages/cupertino_icons/CupertinoIcons')
            ..addFont(
              rootBundle.load(
                'packages/cupertino_icons/assets/CupertinoIcons.ttf',
              ),
            );
          await icons.load();
          if (_font.isNotEmpty) {
            final font = FontLoader('Test Chinese')
              ..addFont(
                Future.value(
                  ByteData.sublistView(File(_font).readAsBytesSync()),
                ),
              );
            await font.load();
          }
          await album.draw();
        });
      }
      final frame = GlobalKey();
      final theme = phoneTheme(Brightness.light);
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          supportedLocales: const [Locale('zh')],
          theme: _font.isEmpty
              ? theme
              : theme.copyWith(
                  textTheme: theme.textTheme.apply(fontFamily: 'Test Chinese'),
                ),
          builder: (context, child) =>
              RepaintBoundary(key: frame, child: child),
          home: _Backdrop(album, editor, focus),
        ),
      );
      await tester.pump(const Duration(milliseconds: 500));
      if (_folder.isNotEmpty) {
        await tester.runAsync(() async {
          final root = frame.currentContext!;
          final images = album.pictures.map(
            (data) => precacheImage(MemoryImage(data), root),
          );
          await Future.wait(images);
        });
      }
      final rows = <Map<String, Object>>[];
      Future<void> record(String phase, int index) async {
        final name = '${phase}_${index.toString().padLeft(2, '0')}';
        final bounds = surface.evaluate().isEmpty
            ? Rect.zero
            : tester.getRect(surface);
        final row = <String, Object>{
          'phase': phase,
          'frame': index,
          'milliseconds': (index * 1000 / 30).round(),
          'left': (bounds.left * _ratio).round(),
          'top': (bounds.top * _ratio).round(),
          'right': (bounds.right * _ratio).round(),
          'bottom': (bounds.bottom * _ratio).round(),
        };
        for (final entry in {
          for (final item in ['camera', 'photos', 'files'])
            item: find.byKey(ValueKey('attachment-$item')),
          'back': find.byIcon(CupertinoIcons.chevron_left),
          'all': find.text('所有照片'),
          'options': find.byIcon(CupertinoIcons.ellipsis),
          'shutter': find.bySemanticsLabel('拍照'),
        }.entries) {
          if (entry.value.evaluate().length != 1) continue;
          final c = tester.getCenter(entry.value) * _ratio;
          row[entry.key] = [c.dx.round(), c.dy.round()];
        }
        rows.add(row);
        if (_folder.isEmpty) return;
        final boundary =
            frame.currentContext!.findRenderObject()! as RenderRepaintBoundary;
        await tester.runAsync(() async {
          final result = await boundary.toImage(pixelRatio: _ratio);
          final bytes = await result.toByteData(format: ui.ImageByteFormat.png);
          File(
            '$_folder/$name.png',
          ).writeAsBytesSync(bytes!.buffer.asUint8List());
          result.dispose();
        });
      }

      Future<void> move(String phase, Finder trigger, {int end = 12}) async {
        await tester.tap(trigger);
        await tester.pump();
        await record(phase, 0);
        for (var i = 1; i <= end; i++) {
          // Pump the 60 Hz UI between the 30 Hz recording samples. This also
          // allows decoded images to paint on the next display refresh.
          for (final frame in [2 * i - 1, 2 * i]) {
            await tester.pump(
              Duration(
                microseconds:
                    (frame * 1e6 / 60).round() -
                    ((frame - 1) * 1e6 / 60).round(),
              ),
            );
          }
          await record(phase, i);
        }
        await tester.pump(const Duration(milliseconds: 160));
      }

      await move('menu', find.byIcon(CupertinoIcons.plus));
      expect(tester.getRect(surface), const Rect.fromLTWH(22, 585, 261, 212));
      await move('photos', find.text('照片'));
      expect(tester.getRect(surface), const Rect.fromLTWH(11, 353, 380, 504));
      await move('back', find.byIcon(CupertinoIcons.chevron_left));
      await move('camera', find.text('相机'));
      expect(tester.getRect(surface), const Rect.fromLTWH(11, 353, 380, 504));
      await move('return', find.byIcon(CupertinoIcons.chevron_left));
      expect(camera.live, 0);
      expect(camera.opened, ['rear']);
      Future<void> close(String phase) async {
        await tester.tapAt(const Offset(280, 160));
        await tester.pump();
        for (var i = 0; i <= 8; i++) {
          await record(phase, i);
          await tester.pump(const Duration(microseconds: 16667));
          await tester.pump(const Duration(microseconds: 16666));
        }
        await tester.pump(const Duration(milliseconds: 160));
        expect(surface, findsNothing);
      }

      await close('dismiss');
      await tester.tap(find.byIcon(CupertinoIcons.plus));
      await tester.pumpAndSettle();
      await tester.tap(find.text('照片'));
      await tester.pumpAndSettle();
      await close('collapse');
      debugDisableShadows = savedShadows;
      final comparison = <String, Object>{};
      void checkCenter(String phase, String control, int x, int y) {
        final row = rows.lastWhere((r) => r['phase'] == phase);
        final point = row[control] as List<int>;
        expect(point[0], closeTo(x, 2), reason: '$phase $control x');
        expect(point[1], closeTo(y, 2), reason: '$phase $control y');
      }

      // The aligned menu moves six logical points right and up from the video.
      final shift = (6 * _ratio).round();
      checkCenter('menu', 'camera', 85 + shift, 934 - shift);
      checkCenter('menu', 'photos', 85 + shift, 1027 - shift);
      checkCenter('menu', 'files', 85 + shift, 1120 - shift);
      checkCenter('photos', 'back', 80, 1199);
      if (_font.isNotEmpty) checkCenter('photos', 'all', 469, 1199);
      checkCenter('camera', 'back', 80, 1199);
      checkCenter('camera', 'options', 513, 1199);
      checkCenter('camera', 'shutter', 296, 1197);
      for (final phase in _topSamples.entries) {
        final samples = rows
            .where((r) => r['phase'] == phase.key)
            .take(phase.value.length)
            .toList();
        expect(samples, hasLength(phase.value.length));
        // Keep the measured source trajectory. Only its menu endpoint moves.
        final aligned = phase.value.map((y) {
          final fraction = switch (phase.key) {
            'menu' || 'dismiss' => (1110 - y) / (1110 - 871),
            'return' || 'photos' => (y - 520) / (871 - 520),
            _ => 0.0,
          };
          return (y - 6 * _ratio * fraction).round();
        }).toList();
        final offsets = <int>[];
        for (var i = 0; i < samples.length; i++) {
          offsets.add((samples[i]['top'] as int) - aligned[i]);
        }
        final mean =
            offsets.map((dy) => dy.abs()).reduce((a, b) => a + b) /
            offsets.length;
        comparison[phase.key] = {
          'referenceTop': phase.value,
          'alignedTargetTop': aligned,
          'signedErrorPx': offsets,
          'meanAbsoluteErrorPx': mean,
        };
        expect(
          offsets.map((dy) => dy.abs()),
          everyElement(lessThanOrEqualTo(14)),
          reason: phase.key,
        );
        expect(mean, lessThan(4.5), reason: phase.key);
        expect(offsets.last.abs(), lessThanOrEqualTo(2), reason: phase.key);
      }
      if (_folder.isNotEmpty) {
        const encode = JsonEncoder.withIndent('  ');
        File('$_folder/geometry.json').writeAsStringSync(encode.convert(rows));
        File(
          '$_folder/comparison.json',
        ).writeAsStringSync(encode.convert(comparison));
      }
    },
  );
}
