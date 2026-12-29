import 'dart:async';
import 'dart:typed_data';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show ImageFilterLayer;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileAttachments/picker_test.dart' show image;
import '../2026-12-27_MobileConversations/controller_test.dart' as api;
import '../2026-12-28_MobileReadingPosition/reading_test.dart'
    show DrawerFixture;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets(
    'Agent receipt keeps the same decoded preview through media URL replacement',
    (t) async {
      final gate = Completer<void>();
      final host = api.Host()..uploadGate = gate.future;
      final c = Conversations(host)..setActive(false);
      await c.start();
      await c.switchLane(Lane.agent);
      await c.setModel('m', thinking: true, effort: 'high');
      final landing = GlobalKey();
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ListenableBuilder(
              listenable: c,
              builder: (_, _) => Transcript(
                data: c,
                top: 0,
                bottom: 0,
                landing: landing,
                flyingId: null,
                empty: const SizedBox(),
                onTap: () {},
                onRestore: () {},
              ),
            ),
          ),
        ),
      );
      final other = Uint8List.fromList(image);
      final sending = c.send(
        'hello',
        files: [
          PickedFile(name: 'a.png', mime: 'image/png', bytes: image),
          PickedFile(name: 'b.png', mime: 'image/png', bytes: other),
        ],
      );
      final localId = c.messages.single.id;
      await t.pump();
      final tiles = find.byType(FileTile);
      final images = find.descendant(of: tiles, matching: find.byType(Image));
      expect(images, findsNWidgets(2));
      Future<Object> cacheKey(Finder finder) =>
          t.widget<Image>(finder).image.obtainKey(ImageConfiguration.empty);
      final first = await cacheKey(images.first);
      final next = await cacheKey(images.last);
      expect(first, isNot(next));
      host.snapshot = () {
        final snapshot = api.agent();
        final data = snapshot['data'] as Map;
        final messages = List<dynamic>.of(data['messages'] as List);
        data['messages'] = messages;
        messages[1] = <String, dynamic>{
          ...messages[1] as Map,
          'media_refs': [
            for (final name in ['b', 'a'])
              {
                'media_id': 'sha256:$name',
                'mime_type': 'image/png',
                'source_path': '.astrion/user_upload/$name.png',
                'kind': 'image',
              },
          ],
        };
        return snapshot;
      };
      expect(
        host.snapshot!()['data']['messages'][1]['media_refs'],
        hasLength(2),
      );
      gate.complete();
      await sending;
      await t.pump();
      final confirmed = c.messages.first;
      expect(confirmed.optimistic, isFalse, reason: c.error);
      expect(confirmed.id, localId);
      expect(
        confirmed.files.first.url,
        startsWith('/api/conversations/media/'),
      );
      expect(c.sentPreview(localId, confirmed.files.first), same(other));
      expect(c.sentPreview('user:unrelated', confirmed.files.first), isNull);
      expect(await cacheKey(images.first), next);
      expect(await cacheKey(images.last), first);
      expect(
        find.descendant(of: tiles, matching: find.byType(WaitPulse)),
        findsNothing,
      );
      await c.newThread();
      expect(c.sentPreview(localId, confirmed.files.first), isNull);
      await t.pumpWidget(const SizedBox());
      c.dispose();
    },
  );

  test('Chat and Asta keep the media id independently of display names', () {
    for (final lane in [Lane.chat, Lane.asta]) {
      final files = attachments(
        {
          'media_refs': [
            for (final id in ['one', 'two'])
              {'name': 'same.jpg', 'media_id': id},
          ],
        },
        lane,
        null,
      );
      expect(files.map((f) => f.uploadKey), ['one', 'two']);
    }
  });

  testWidgets(
    'status blur follows safe inset without shifting or blocking history',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(390, 844);
      t.view.viewPadding = const FakeViewPadding(top: 59);
      addTearDown(t.view.reset);
      final drawer = DrawerFixture(t);
      // Lay out the last group on the first frame so maxScrollExtent is exact.
      drawer.data.count = 4;
      await drawer.mount();
      final glass = find.byType(HistoryGlass);
      final blur = find.descendant(
        of: glass,
        matching: find.byType(BackdropFilter),
      );
      final beforeRange = drawer.position.maxScrollExtent;
      final heading = drawer.top('heading:s0');
      expect(t.layers.whereType<ImageFilterLayer>(), isEmpty);
      await drawer.move(66);
      expect(t.layers.whereType<ImageFilterLayer>(), hasLength(1));
      expect(drawer.top('heading:s0'), closeTo(heading - 66, .01));
      expect(drawer.position.maxScrollExtent, beforeRange);
      await drawer.move(320);
      expect(drawer.position.maxScrollExtent, beforeRange);
      await t.dragFrom(const Offset(90, 68), const Offset(0, 170));
      await t.pumpAndSettle();
      expect(drawer.position.pixels, lessThan(320));
      final before = drawer.position;
      t.view.viewPadding = FakeViewPadding.zero;
      await t.pump();
      expect(drawer.position, same(before));
      expect(t.layers.whereType<ImageFilterLayer>(), isEmpty);
      expect(
        blur.evaluate().where(
          (e) => t.getRect(find.byWidget(e.widget)).top == 0,
        ),
        isEmpty,
      );
      await t.pumpWidget(const SizedBox());
    },
  );
}
