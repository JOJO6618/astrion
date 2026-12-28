import 'dart:async';
import 'dart:typed_data';

import 'package:astrion_mobile/attachments/cover.dart';
import 'package:astrion_mobile/attachments/flight.dart';
import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/attachments/picker.dart';
import 'package:astrion_mobile/data/entities.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:camera_platform_interface/camera_platform_interface.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' as fixture;

class Album extends fixture.Source {
  final reads = <String, int>{};
  Completer<Uint8List>? pending;
  @override
  Future<Recents> recent({
    required bool imagesOnly,
    required bool request,
  }) async {
    final items = await super.recent(imagesOnly: imagesOnly, request: request);
    return (
      denied: items.denied,
      limited: items.limited,
      photos: [
        for (final photo in items.photos)
          GalleryPhoto(
            id: photo.id,
            open: photo.open,
            thumbnail: () async {
              reads.update(photo.id, (n) => n + 1, ifAbsent: () => 1);
              return pending == null ? fixture.image : await pending!.future;
            },
          ),
      ],
    );
  }
}

class Scene extends StatefulWidget {
  const Scene(this.source);
  final Album source;
  @override
  State<Scene> createState() => SceneState();
}

class SceneState extends State<Scene> {
  final focus = FocusNode();
  final editor = TextEditingController();
  final cover = AttachmentCover();
  final files = <PickedFile>[];
  AttachmentFlight? flight;

  @override
  void dispose() {
    focus.dispose();
    editor.dispose();
    cover.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    bottomNavigationBar: const SizedBox(height: 82),
    body: Align(
      alignment: Alignment.bottomCenter,
      child: Composer(
        controller: editor,
        focus: focus,
        lane: Lane.asta,
        files: files,
        flight: flight,
        attachmentCover: cover,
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
        onPick: (anchor, current) async {
          final result = await pickAttachments(
            context,
            anchor: anchor,
            cover: cover,
            currentAnchor: current,
            remaining: 9 - files.length,
            source: widget.source,
            onFlight: (f) => flight = f,
          );
          if (!mounted) return;
          setState(() => files.addAll(result));
          focus.requestFocus();
          await flight?.finished;
          if (mounted) setState(() => flight = null);
        },
      ),
    ),
  );
}

Finder moving(int i) => find.byKey(ValueKey('attachment-flight-$i'));
Finder add(int n) => find.text('Add ($n)');
Finder get plus => find.bySemanticsLabel('Attach');
Future<SceneState> mount(WidgetTester t, Album album) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = const Size(390, 844);
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(theme: phoneTheme(Brightness.light), home: Scene(album)),
  );
  await t.pumpAndSettle();
  await fixture.press(t, plus);
  return t.state<SceneState>(find.byType(Scene));
}

void main() {
  testWidgets(
    'plus preloads only the first four rows and shares pending work',
    (t) async {
      final album = Album()..pending = Completer<Uint8List>();
      await mount(t, album);
      expect(album.requests, 0);
      expect(album.checks, 1);
      expect(album.reads.length, 12);
      expect(album.opened, 0);
      await fixture.press(t, find.text('Photos'));
      album.pending!.complete(fixture.image);
      await t.pumpAndSettle();
      expect(album.checks, 1);
      expect(album.reads.values.every((n) => n == 1), isTrue);
      expect(album.opened, 0);
      await t.tapAt(const Offset(20, 88));
      await t.pumpAndSettle();
      await fixture.press(t, plus);
      expect(album.checks, 2);
    },
  );

  testWidgets('ready grid on the first Photos frame and a single selection', (
    t,
  ) async {
    final scene = await mount(t, Album());
    await t.tap(find.text('Photos'));
    await t.pump();
    expect(fixture.photo(0), findsOneWidget);
    expect(
      find.descendant(of: fixture.photo(0), matching: find.byType(Image)),
      findsOneWidget,
    );
    await t.pumpAndSettle();
    await fixture.press(t, fixture.photo(1));
    await t.tap(add(1));
    await t.pump();
    await t.pump(const Duration(milliseconds: 120));
    expect(moving(0), findsOneWidget);
    await t.pumpAndSettle();
    expect(scene.files.single.name, '1.png');
    expect(scene.flight, isNull);
  });

  testWidgets(
    'no permission dialog or original at plus, stale menu invalidated',
    (t) async {
      final album = Album();
      await mount(t, album);
      album.denied = true;
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
      await t.pumpAndSettle();
      expect(album.requests, 0);
      await fixture.press(t, find.text('Photos'));
      expect(album.requests, 1);
      expect(fixture.photo(0), findsNothing);
      expect(album.opened, 0);
    },
  );

  testWidgets('selection order, changing keyboard and visible landing slots', (
    t,
  ) async {
    final scene = await mount(t, Album());
    await fixture.press(t, find.text('Photos'));
    for (final i in [4, 0]) {
      await fixture.press(t, fixture.photo(i));
    }
    final first = t.getCenter(fixture.photo(4));
    final second = t.getCenter(fixture.photo(0));
    expect(scene.cover.value, isTrue);
    await t.tap(add(2));
    await t.pump();
    await t.pump();
    expect(scene.files.map((f) => f.name), ['4.png', '0.png']);
    expect(scene.cover.value, isFalse);
    expect((t.getCenter(moving(0)) - first).distance, lessThan(1));
    expect((t.getCenter(moving(1)) - second).distance, lessThan(1));
    t.view.viewInsets = const FakeViewPadding(bottom: 280);
    // Sample the same 160 ms and 392 ms points with real frame intervals.
    // A single 160 ms stall is now handled as a cold keyboard first frame.
    for (var i = 0; i < 10; i++) {
      await t.pump(const Duration(milliseconds: 16));
    }
    expect(t.getSize(moving(0)).width, inExclusiveRange(71, 114));
    for (var i = 0; i < 14; i++) {
      await t.pump(const Duration(milliseconds: 16));
    }
    await t.pump(const Duration(milliseconds: 8));
    for (var i = 0; i < 2; i++) {
      final target = find.byKey(scene.flight!.target(scene.files[i])!);
      expect(
        (t.getCenter(moving(i)) - t.getCenter(target)).distance,
        lessThan(2),
      );
    }
    await t.pumpAndSettle();
    expect(moving(0), findsNothing);
    expect(find.bySemanticsLabel('Remove'), findsNWidgets(2));
  });

  testWidgets('wide selection stays on its latest slot after landing', (
    t,
  ) async {
    final scene = await mount(t, Album());
    await fixture.press(t, find.text('Photos'));
    for (var i = 0; i < 7; i++) {
      await fixture.press(t, fixture.photo(i));
    }
    await t.tap(add(7));
    await t.pump();
    await t.pump();
    await t.pump(const Duration(milliseconds: 390));
    final target = t.getRect(
      find.byKey(scene.flight!.target(scene.files.last)!),
    );
    expect(target.right, lessThan(390));
    expect(target.left, greaterThan(200));
    await t.pumpAndSettle();
    final images = find.descendant(
      of: find.byType(Composer),
      matching: find.byType(Image),
    );
    expect(t.getRect(images.last).left, closeTo(target.left, .1));
  });

  testWidgets('camera confirmation starts with the full frozen viewfinder', (
    t,
  ) async {
    final original = CameraPlatform.instance;
    final camera = fixture.Camera();
    CameraPlatform.instance = camera;
    addTearDown(() => CameraPlatform.instance = original);
    final scene = await mount(t, Album());
    await fixture.press(t, find.text('Camera'));
    expect(scene.cover.value, isTrue);
    await fixture.press(t, find.bySemanticsLabel('Take photo'));
    expect(scene.cover.value, isTrue);
    final start = t.getRect(find.byKey(const ValueKey('attachment-surface')));
    await t.tap(find.byIcon(CupertinoIcons.checkmark));
    await t.pump();
    await t.pump();
    expect(t.getRect(moving(0)), start);
    expect(scene.cover.value, isFalse);
    expect(camera.live, 0);
    await t.pump(const Duration(milliseconds: 180));
    expect(t.getSize(moving(0)).height, inExclusiveRange(71, start.height));
    await t.pumpAndSettle();
    expect(scene.files, hasLength(1));
    expect(moving(0), findsNothing);
  });
}
