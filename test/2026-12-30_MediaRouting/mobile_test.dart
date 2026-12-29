import 'dart:io';
import 'dart:typed_data';

import 'package:astrion_mobile/attachments/media.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:cross_file/cross_file.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'ten photos and two videos reach Agent, Chat retains its limits',
    () async {
      final host = fixture.Host();
      final c = fixture.controller(host);
      await c.start();
      await c.switchLane(Lane.agent);
      await c.setModel('m', thinking: true, effort: 'high');
      final originals = <int>[];
      final files = [
        for (int n = 0; n < 12; n++)
          PickedFile(
            name: n < 2 ? '$n.mp4' : '$n.png',
            mime: n < 2 ? 'video/mp4' : 'image/png',
            bytes: Uint8List(1),
            loadOriginal: () async {
              originals.add(n);
              return Uint8List.fromList([1, 2, n]);
            },
          ),
      ];
      expect(exceedsAttachmentLimit(Lane.asta, files), isFalse);
      expect(exceedsAttachmentLimit(Lane.chat, files), isTrue);
      expect(exceedsAttachmentLimit(Lane.chat, files.take(2)), isTrue);
      await c.send('mixed', files: files);
      expect(host.uploads, 12);
      expect(originals, List.generate(12, (n) => n));
      final body = host.posts.singleWhere((r) => r.$1 == '/api/tasks').$2;
      expect(body['images'], [
        for (int i = 2; i < 12; i++) '.astrion/user_upload/$i.png',
      ]);
      expect(body['videos'], [
        '.astrion/user_upload/0.mp4',
        '.astrion/user_upload/1.mp4',
      ]);
    },
  );

  test('video draft holds a preview key, original is read on demand', () async {
    final dir = await Directory.systemTemp.createTemp('attachment-test-');
    addTearDown(() => dir.delete(recursive: true));
    final file = File('${dir.path}/movie.mp4');
    final bytes = Uint8List(400000)..setRange(4, 12, 'ftypmp42'.codeUnits);
    await file.writeAsBytes(bytes);
    const policy = AttachmentPolicy(
      remaining: null,
      perFileLimit: 500000,
      imagesOnly: false,
      mediaOnly: false,
      source: AttachmentSource(),
    );
    final picked = await policy.read(XFile(file.path));
    expect(picked.bytes, isEmpty);
    expect(await picked.pending.loadOriginal!(), bytes);
    await file.writeAsBytes([1]);
    await expectLater(picked.original(), throwsA(PickIssue.unreadable));
  });
}
