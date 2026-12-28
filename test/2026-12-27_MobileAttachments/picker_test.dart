import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/attachments/picker.dart';
import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

final image = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
);

XFile png(String name) => XFile.fromData(image, path: name);
final mp4Header = Uint8List.fromList([0, 0, 0, 24, ...'ftypisom'.codeUnits]);

class Source extends AttachmentSource {
  bool denied = false;
  bool limited = false;
  bool fail = false;
  int requests = 0;
  int checks = 0;
  int edits = 0;
  int conversions = 0;
  int opened = 0;
  List<XFile> fromAlbum = const [];
  List<XFile> fromFiles = const [];
  int photos = 16;
  Set<int> videos = {};
  Completer<List<XFile>>? delayed;
  List<PickedFile>? output;

  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async {
    if (request) {
      requests++;
    } else {
      checks++;
    }
    if (fail) throw Exception('Native album failed');
    return (
      denied: denied,
      limited: limited,
      photos: List.generate(
        denied ? 0 : photos,
        (i) => GalleryPhoto(
          id: 'photo-$i',
          seconds: videos.contains(i) ? 12 : null,
          thumbnail: () async => image,
          open: () async {
            opened++;
            if (videos.contains(i)) {
              return XFile.fromData(mp4Header, path: '$i.mp4');
            }
            return png('$i.png');
          },
        ),
      ),
    );
  }

  @override
  Future<void> editAccess(bool imagesOnly) async {
    edits++;
    limited = false;
  }

  @override
  Future<List<XFile>> documents(int count) async =>
      delayed?.future ?? fromFiles;

  @override
  Future<List<XFile>> album(int count, bool imagesOnly) async => fromAlbum;

  @override
  Future<Uint8List?> jpeg(XFile file) async {
    conversions++;
    return Uint8List.fromList([255, 216, 255, 223, 0, 1]);
  }
}

class Camera extends CameraPlatform {
  bool denied = false;
  int releases = 0;
  bool microphone = false;
  int maxConcurrent = 0;
  List<String> opened = [];
  List<FlashMode> modes = [];
  Completer<void>? permission;
  late StreamController<CameraErrorEvent> errors;
  int live = 0;

  @override
  Future<List<CameraDescription>> availableCameras() async => const [
    CameraDescription(
      name: 'rear',
      lensDirection: CameraLensDirection.back,
      sensorOrientation: 90,
    ),
    CameraDescription(
      name: 'front',
      lensDirection: CameraLensDirection.front,
      sensorOrientation: 270,
    ),
  ];

  @override
  Future<int> createCamera(
    CameraDescription description,
    ResolutionPreset? preset, {
    bool enableAudio = false,
  }) async {
    microphone = microphone || enableAudio;
    if (denied)
      throw CameraException('CameraAccessDenied', 'Permission denied');
    opened.add(description.name);
    live++;
    if (live > maxConcurrent) maxConcurrent = live;
    return opened.length;
  }

  @override
  Future<void> initializeCamera(
    int cameraId, {
    ImageFormatGroup imageFormatGroup = ImageFormatGroup.unknown,
  }) async {
    await permission?.future;
  }

  @override
  Stream<CameraInitializedEvent> onCameraInitialized(int cameraId) =>
      Stream.value(
        CameraInitializedEvent(
          cameraId,
          1280,
          720,
          ExposureMode.auto,
          true,
          FocusMode.auto,
          true,
        ),
      );

  @override
  Stream<CameraErrorEvent> onCameraError(int cameraId) {
    errors = StreamController<CameraErrorEvent>.broadcast();
    return errors.stream;
  }

  @override
  Stream<DeviceOrientationChangedEvent> onDeviceOrientationChanged() =>
      const Stream.empty();

  @override
  Future<void> setFlashMode(int cameraId, FlashMode mode) async =>
      modes.add(mode);

  @override
  Widget buildPreview(int cameraId) =>
      ColoredBox(key: ValueKey('preview-$cameraId'), color: Colors.grey);

  // The fake clock does not drive native file decoding. Supply one frame on
  // the same file stream as the real preview. Tests may delay it independently.
  Future<ImageInfo> previewFrame() async {
    final picture = ui.PictureRecorder();
    Canvas(picture).drawColor(Colors.grey, BlendMode.src);
    return ImageInfo(image: picture.endRecording().toImageSync(8, 8));
  }

  @override
  Future<XFile> takePicture(int cameraId) async {
    final dir = Directory.systemTemp.createTempSync('astrion-picker-test-');
    final file = File(dir.path + '/capture.png')..writeAsBytesSync(image);
    addTearDown(() {
      file.deleteSync();
      dir.deleteSync();
    });
    final preview = ResizeImage(FileImage(file), width: 1100);
    final key = await preview.obtainKey(ImageConfiguration.empty);
    imageCache.putIfAbsent(
      key,
      () => OneFrameImageStreamCompleter(previewFrame()),
    );
    return png(file.path);
  }

  @override
  Future<void> dispose(int cameraId) async {
    if (cameraId > 0) live--;
    releases++;
  }
}

final surface = find.byKey(const ValueKey('attachment-surface'));
Finder photo(int i) => find.byKey(ValueKey('photo-$i'));

Future<void> show(
  WidgetTester tester,
  Source source, {
  int remaining = 2,
  List<PickedFile> existing = const [],
  bool separateMedia = false,
  bool mediaOnly = false,
  bool reduceMotion = false,
  bool chinese = false,
  bool settle = true,
  Size size = const Size(390, 844),
  double keyboard = 0,
  Rect? Function()? currentAnchor,
  bool dark = false,
  double scale = 1,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
  addTearDown(tester.view.reset);
  final button = Rect.fromLTWH(18, size.height - keyboard - 104, 44, 44);
  await tester.pumpWidget(
    MaterialApp(
      theme: phoneTheme(dark ? Brightness.dark : Brightness.light),
      locale: Locale(chinese ? 'zh' : 'en'),
      supportedLocales: const [Locale('en'), Locale('zh')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context).copyWith(
          disableAnimations: reduceMotion,
          textScaler: TextScaler.linear(scale),
        ),
        child: child!,
      ),
      home: Scaffold(
        resizeToAvoidBottomInset: false,
        body: Builder(
          builder: (context) => Stack(
            children: [
              Positioned.fromRect(
                rect: button,
                child: GestureDetector(
                  onTap: () async => source.output = await pickAttachments(
                    context,
                    anchor: button,
                    currentAnchor: currentAnchor,
                    remaining: remaining,
                    existing: existing,
                    separateMedia: separateMedia,
                    mediaOnly: mediaOnly,
                    source: source,
                  ),
                  child: const Icon(CupertinoIcons.add),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.byIcon(CupertinoIcons.add));
  await tester.pump();
  if (settle) await tester.pumpAndSettle();
}

Future<void> press(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  test(
    'Sniff original bytes, transcode unsupported HEIF, reject inappropriate attachments',
    () async {
      final source = Source();
      final policy = AttachmentPolicy(
        remaining: 3,
        perFileLimit: 100,
        imagesOnly: true,
        mediaOnly: true,
        source: source,
      );
      final actual = await policy.read(png('provider.jpg'));
      expect(actual.mime, 'image/png');
      expect(actual.name, 'provider.png');
      expect(actual.bytes, image);
      expect(source.conversions, 0);
      final heic = XFile.fromData(
        Uint8List.fromList([0, 0, 0, 4, ...'ftypheic'.codeUnits]),
        path: 'IMG_7403.HEIC',
      );
      final converted = await policy.read(heic);
      expect(source.conversions, 1);
      expect(converted.mime, 'image/jpeg');
      expect(converted.name, 'IMG_7403.jpg');
      await expectLater(
        policy.read(XFile.fromData(Uint8List(0))),
        throwsA(PickIssue.unreadable),
      );
      await expectLater(
        policy.read(XFile.fromData(Uint8List(101), path: 'file.txt')),
        throwsA(PickIssue.size),
      );
      await expectLater(
        policy.read(XFile.fromData(Uint8List(16), path: 'file.pdf')),
        throwsA(PickIssue.format),
      );
    },
  );

  testWidgets('Menu originates at + and morphs continuously into a 3:4 pane', (
    tester,
  ) async {
    final source = Source();
    await show(tester, source, settle: false, keyboard: 315);
    expect(tester.getRect(surface), const Rect.fromLTWH(18, 425, 44, 44));
    await tester.pump(const Duration(milliseconds: 45));
    expect(tester.getSize(surface).width, inExclusiveRange(44, 250));
    expect(tester.getRect(surface).bottomLeft, const Offset(18, 469));
    await tester.pumpAndSettle();
    final menu = tester.getRect(surface);
    expect(menu.size, const Size(261, 212));
    expect(menu.bottomLeft, const Offset(18, 469));
    expect(menu.bottom, lessThan(844 - 315));
    expect(source.requests, 0);
    await tester.tap(find.text('Photos'));
    await tester.pump();
    tester.view.resetViewInsets();
    await tester.pump(const Duration(milliseconds: 58));
    expect(tester.getSize(surface).width, inExclusiveRange(261, 368));
    await tester.pumpAndSettle();
    expect(tester.getSize(surface).aspectRatio, closeTo(.75, .005));
    expect(tester.getRect(photo(0)).top, tester.getRect(photo(2)).top);
    expect(
      tester.getRect(photo(3)).top,
      greaterThan(tester.getRect(photo(2)).bottom),
    );
    expect(source.opened, 0);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(tester.getSize(surface), const Size(261, 212));
    await tester.tapAt(const Offset(345, 48));
    await tester.pumpAndSettle();
    expect(source.output, isEmpty);
  });

  testWidgets(
    'Returning from Photos follows the live + after the keyboard and dock swap',
    (tester) async {
      final source = Source();
      var button = const Rect.fromLTWH(18, 425, 44, 44);
      await show(tester, source, keyboard: 315, currentAnchor: () => button);
      await tester.tap(find.text('Photos'));
      await tester.pump();
      button = const Rect.fromLTWH(22, 724, 44, 44);
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      await tester.binding.handlePopRoute();
      await tester.pump(const Duration(milliseconds: 65));
      button = const Rect.fromLTWH(22, 699, 44, 44);
      await tester.pumpAndSettle();
      expect(tester.getRect(surface).bottomLeft, button.bottomLeft);
      expect(tester.getRect(surface).size, const Size(261, 212));
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(source.output, isEmpty);
    },
  );

  testWidgets(
    'Multi-select preserves order and enforces limit before reading originals',
    (tester) async {
      final source = Source();
      await show(
        tester,
        source,
        chinese: true,
        dark: true,
        reduceMotion: true,
        size: const Size(320, 568),
      );
      await press(tester, find.text('照片'));
      await press(tester, photo(4));
      await press(tester, photo(0));
      await press(tester, photo(2));
      expect(find.textContaining('最多还能添加'), findsOneWidget);
      expect(source.opened, 0);
      await press(tester, find.text('添加 (2)'));
      expect(source.output!.map((f) => f.name), ['4.png', '0.png']);
      expect(source.opened, 2);
      expect(surface, findsNothing);
    },
  );

  testWidgets(
    'One video with photos is valid in chat and a second video is refused before download',
    (tester) async {
      final source = Source()..videos = {1, 2};
      await show(tester, source, remaining: 4, mediaOnly: true);
      await press(tester, find.text('Photos'));
      await press(tester, photo(0));
      await press(tester, photo(1));
      await press(tester, photo(2));
      expect(find.text('Choose one video at a time'), findsOneWidget);
      expect(source.opened, 0);
      await press(tester, find.text('Add (2)'));
      expect(source.output!.map((f) => f.name), ['0.png', '1.mp4']);
      expect(source.output!.last.video, isTrue);
      expect(source.opened, 2);
    },
  );

  testWidgets(
    'An Agent draft containing a video rejects a camera shot, other video or image but keeps files',
    (tester) async {
      final source = Source()
        ..videos = {1}
        ..fromFiles = [png('another.png')];
      await show(
        tester,
        source,
        separateMedia: true,
        existing: [
          PickedFile(name: 'movie.mp4', bytes: mp4Header, mime: 'video/mp4'),
        ],
      );
      const mixed = 'Send photos and videos separately';
      await press(tester, find.text('Camera'));
      expect(find.text(mixed), findsOneWidget);
      await press(tester, find.text('Photos'));
      await press(tester, photo(0));
      expect(find.text(mixed), findsOneWidget);
      await press(tester, photo(1));
      expect(find.text('Choose one video at a time'), findsOneWidget);
      expect(source.opened, 0);
      await press(tester, find.byIcon(CupertinoIcons.chevron_left));
      await press(tester, find.text('Files'));
      expect(find.text(mixed), findsOneWidget);
      expect(source.output, isNull);
      source.fromFiles = [
        XFile.fromData(Uint8List.fromList([42]), path: 'notes.txt'),
      ];
      await press(tester, find.text('Files'));
      expect(source.output!.single.name, 'notes.txt');
    },
  );

  testWidgets(
    'After Settings, limited access updates remove revoked thumbnails and selections',
    (tester) async {
      final source = Source()..limited = true;
      await show(tester, source);
      await press(tester, find.text('Photos'));
      await press(tester, photo(2));
      expect(find.text('Add (1)'), findsOneWidget);
      source.photos = 1;
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await tester.pumpAndSettle();
      // Already authorized. Opening + and returning from Settings are both
      // checks, neither should ask for a new permission grant.
      expect(source.requests, 0);
      expect(source.checks, 2);
      expect(photo(2), findsNothing);
      expect(find.text('All photos'), findsOneWidget);
      await press(tester, find.text('Manage access'));
      expect(source.edits, 1);
      expect(find.text('Manage access'), findsNothing);
      await press(tester, find.byIcon(CupertinoIcons.chevron_left));
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      expect(source.output, isEmpty);
    },
  );

  testWidgets(
    'An unavailable library can retry and the last row remains reachable',
    (tester) async {
      final source = Source()
        ..fail = true
        ..photos = 12;
      await show(tester, source);
      await press(tester, find.text('Photos'));
      expect(find.text('Try again'), findsOneWidget);
      source.fail = false;
      await press(tester, find.text('Try again'));
      await tester.drag(photo(4), const Offset(0, -120));
      await tester.pumpAndSettle();
      await press(tester, photo(11));
      await press(tester, find.text('Add (1)'));
      expect(source.output!.single.name, '11.png');
      expect(source.requests, 2);
    },
  );

  testWidgets(
    'Photo denial still allows the system picker, cancellation retains current context',
    (tester) async {
      final source = Source()..denied = true;
      await show(tester, source, size: const Size(568, 320), scale: 1.4);
      await press(tester, find.text('Photos'));
      expect(find.text('Open Settings'), findsOneWidget);
      await press(tester, find.text('All photos'));
      expect(source.output, isNull);
      source.fromAlbum = [png('take.png')];
      await press(tester, find.text('All photos'));
      expect(source.output!.single.name, 'take.png');
    },
  );

  testWidgets(
    'System Files refuses surplus files and returns chosen non-media byte-for-byte',
    (tester) async {
      final text = XFile.fromData(
        Uint8List.fromList('hello'.codeUnits),
        path: 'note.txt',
      );
      final source = Source()..fromFiles = [text, text];
      await show(tester, source, remaining: 1);
      await press(tester, find.text('Files'));
      expect(source.output, isNull);
      expect(find.textContaining('Choose up to'), findsOneWidget);
      source.fromFiles = [text];
      await press(tester, find.text('Files'));
      expect(source.output!.single.bytes, 'hello'.codeUnits);
      expect(source.output!.single.name, 'note.txt');
    },
  );

  testWidgets(
    'Late system results after dismiss are never sent to a new conversation',
    (tester) async {
      final source = Source()..delayed = Completer<List<XFile>>();
      await show(tester, source);
      await tester.tap(find.text('Files'));
      await tester.pump();
      await tester.tapAt(const Offset(300, 90));
      await tester.pumpAndSettle();
      source.delayed!.complete([png('late.png')]);
      await tester.pumpAndSettle();
      expect(source.output, isEmpty);
      expect(surface, findsNothing);
    },
  );

  group('Camera', () {
    late Camera camera;
    setUp(() {
      final previous = CameraPlatform.instance;
      camera = Camera();
      CameraPlatform.instance = camera;
      addTearDown(() => CameraPlatform.instance = previous);
    });

    testWidgets(
      'Flips, toggles flash, re-opens after pause, captures and confirms exactly once',
      (tester) async {
        final source = Source();
        await show(tester, source);
        await press(tester, find.text('Camera'));
        expect(camera.opened, ['rear']);
        expect(camera.live, 1);
        expect(camera.modes, [FlashMode.off]);
        await press(tester, find.byIcon(CupertinoIcons.ellipsis));
        await press(tester, find.byIcon(CupertinoIcons.bolt_slash));
        expect(camera.modes.last, FlashMode.always);
        await press(tester, find.bySemanticsLabel('Camera options'));
        await press(tester, find.byIcon(CupertinoIcons.camera_rotate));
        expect(camera.opened.last, 'front');
        expect(camera.live, 1);
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.inactive,
        );
        await tester.pump();
        expect(camera.live, 0);
        tester.binding.handleAppLifecycleStateChanged(
          AppLifecycleState.resumed,
        );
        await tester.pumpAndSettle();
        expect(camera.opened, ['rear', 'front', 'front']);
        expect(camera.live, 1);
        await press(tester, find.bySemanticsLabel('Take photo'));
        expect(camera.live, 0);
        expect(source.output, isNull);
        await press(tester, find.byIcon(CupertinoIcons.arrow_counterclockwise));
        await press(tester, find.bySemanticsLabel('Take photo'));
        await press(tester, find.byIcon(CupertinoIcons.checkmark));
        expect(camera.live, 0);
        expect(camera.maxConcurrent, 1);
        expect(camera.microphone, isFalse);
        expect(source.output!.single.bytes, image);
      },
    );

    testWidgets(
      'A disconnected camera disables capture until a fresh preview is ready',
      (tester) async {
        final source = Source();
        await show(tester, source);
        await press(tester, find.text('Camera'));
        expect(find.bySemanticsLabel('Take photo'), findsOneWidget);
        camera.errors.add(const CameraErrorEvent(1, 'Device disconnected'));
        await tester.pumpAndSettle();
        expect(find.bySemanticsLabel('Take photo'), findsNothing);
        await press(tester, find.text('Try again'));
        expect(camera.opened, ['rear', 'rear']);
        expect(camera.maxConcurrent, 1);
        expect(find.bySemanticsLabel('Take photo'), findsOneWidget);
        await press(tester, find.byIcon(CupertinoIcons.chevron_left));
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(camera.live, 0);
        expect(source.output, isEmpty);
      },
    );

    testWidgets(
      'Changing to Photos mid-collapse releases the old camera and keeps Photos open',
      (tester) async {
        final source = Source();
        await show(tester, source);
        await press(tester, find.text('Camera'));
        await tester.tap(find.byIcon(CupertinoIcons.chevron_left));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 185));
        expect(tester.getSize(surface).width, inExclusiveRange(261, 368));
        await press(tester, find.text('Photos'));
        expect(camera.live, 0);
        expect(photo(1), findsOneWidget);
        await press(tester, photo(1));
        await press(tester, find.text('Add (1)'));
        expect(source.output!.single.name, '1.png');
      },
    );

    testWidgets(
      'Camera permission denial is actionable and does not auto-submit',
      (tester) async {
        camera.denied = true;
        final source = Source();
        await show(tester, source);
        await press(tester, find.text('Camera'));
        expect(find.text('Open Settings'), findsOneWidget);
        camera.denied = false;
        await press(tester, find.text('Try again'));
        expect(camera.live, 1);
        await press(tester, find.byIcon(CupertinoIcons.chevron_left));
        expect(camera.live, 0);
        await tester.binding.handlePopRoute();
        await tester.pumpAndSettle();
        expect(source.output, isEmpty);
      },
    );

    testWidgets(
      'Closing before preview initializes eventually releases the device',
      (tester) async {
        camera.permission = Completer<void>();
        final source = Source();
        await show(tester, source);
        await tester.tap(find.text('Camera'));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 150));
        expect(camera.live, 1);
        await tester.tapAt(const Offset(50, 60));
        await tester.pumpAndSettle();
        camera.permission!.complete();
        await tester.pumpAndSettle();
        expect(camera.live, 0);
        expect(surface, findsNothing);
        expect(source.output, isEmpty);
      },
    );
  });
}
