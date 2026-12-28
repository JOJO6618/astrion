import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/camera.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' as fixture;
import '../2026-12-28_MobileAttachmentMotion/flight_test.dart' as motion;

class _SlowCamera extends fixture.Camera {
  final shutter = Completer<void>();
  final decode = Completer<ImageInfo>();
  final read = Completer<void>();
  late final ResizeImage provider;

  @override
  Future<ImageInfo> previewFrame() => decode.future;

  @override
  Future<XFile> takePicture(int cameraId) async {
    await shutter.future;
    final shot = await super.takePicture(cameraId);
    provider = ResizeImage(FileImage(File(shot.path)), width: 1100);
    return _SlowFile(shot.path, read.future);
  }

  void ready() {
    final picture = ui.PictureRecorder();
    Canvas(picture).drawColor(const Color(0xff265070), BlendMode.src);
    decode.complete(ImageInfo(image: picture.endRecording().toImageSync(8, 8)));
  }
}

class _SlowFile extends XFile {
  _SlowFile(String path, this.gate) : super.fromData(fixture.image, path: path);
  final Future<void> gate;
  @override
  Future<int> length() async {
    await gate;
    return super.length();
  }
}

void main() {
  _SlowCamera installCamera() {
    final previous = CameraPlatform.instance;
    final camera = _SlowCamera();
    CameraPlatform.instance = camera;
    addTearDown(() => CameraPlatform.instance = previous);
    return camera;
  }

  testWidgets('shutter and slow file read never wash out the camera', (
    t,
  ) async {
    final camera = installCamera();
    final scene = await motion.mount(t, motion.Album());
    await fixture.press(t, find.text('Camera'));
    await t.tap(find.bySemanticsLabel('Take photo'));
    await t.pump();
    int masks() => find
        .descendant(of: fixture.surface, matching: find.byType(ColoredBox))
        .evaluate()
        .where(
          (e) => e.size!.height > 200 && (e.widget as ColoredBox).color.r > .9,
        )
        .length;
    expect(masks(), 0, reason: 'shutter overlay');
    camera.shutter.complete();
    await t.pump();
    await t.pump(const Duration(milliseconds: 90));
    expect(camera.live, 1);
    expect(find.byKey(const ValueKey('preview-1')), findsOneWidget);
    expect(find.byIcon(CupertinoIcons.checkmark), findsNothing);
    camera.ready();
    await t.pumpAndSettle();
    expect(camera.live, 0);
    expect(find.byIcon(CupertinoIcons.checkmark), findsOneWidget);
    await t.tap(find.byIcon(CupertinoIcons.checkmark));
    await t.pump();
    await t.pump(const Duration(milliseconds: 550));
    expect(masks(), 0, reason: 'slow read overlay');
    expect(find.byType(WaitPulse), findsOneWidget);
    camera.read.complete();
    await t.pump();
    await t.pump();
    final image = find.descendant(
      of: motion.moving(0),
      matching: find.byType(Image),
    );
    final actual = await t
        .widget<Image>(image)
        .image
        .obtainKey(ImageConfiguration.empty);
    expect(actual, await camera.provider.obtainKey(ImageConfiguration.empty));
    final glass = find.byKey(scene.cover.glassKey);
    expect(t.widget<Glass>(glass).suspendNative, isTrue);
    await t.pumpAndSettle();
    expect(scene.files, hasLength(1));
    expect(t.widget<Glass>(glass).suspendNative, isFalse);
  });

  testWidgets('decode failure keeps a usable live preview', (t) async {
    final camera = installCamera();
    final scene = await motion.mount(t, motion.Album());
    await fixture.press(t, find.text('Camera'));
    await t.tap(find.bySemanticsLabel('Take photo'));
    camera.shutter.complete();
    await t.pump();
    await t.pump();
    camera.decode.completeError(StateError('unreadable photo'));
    await t.pump();
    await t.pump(const Duration(milliseconds: 16));
    expect(find.byKey(const ValueKey('preview-1')), findsOneWidget);
    expect(find.byIcon(CupertinoIcons.checkmark), findsNothing);
    expect(camera.live, 1);
    expect(scene.files, isEmpty);
    await t.tapAt(const Offset(25, 80));
    await t.pumpAndSettle();
    expect(camera.live, 0);
  });

  testWidgets(
    'closing before decode releases hardware and discards the result',
    (t) async {
      final camera = installCamera();
      final scene = await motion.mount(t, motion.Album());
      await fixture.press(t, find.text('Camera'));
      await t.tap(find.bySemanticsLabel('Take photo'));
      camera.shutter.complete();
      await t.pump();
      await t.pump();
      await t.tapAt(const Offset(25, 80));
      await t.pumpAndSettle();
      expect(camera.live, 0);
      camera.ready();
      await t.pumpAndSettle();
      expect(find.byType(CameraPane), findsNothing);
      expect(scene.files, isEmpty);
      expect(t.takeException(), isNull);
    },
  );
}
