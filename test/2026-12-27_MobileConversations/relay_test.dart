import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileRemote/fixture.dart';

const reply =
    'Mobile web fixture reply: the task survived the disconnected client.';
final pixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
);

Future<void> until(
  Conversations c,
  bool Function() condition,
  String phase,
) async {
  final deadline = DateTime.now().add(const Duration(seconds: 25));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline) || c.error != null) {
      fail(
        '$phase, error=${c.error}, offline=${c.offline}, running=${c.running}, messages=${c.messages.map((m) => m.role).toList()}',
      );
    }
    await Future<void>.delayed(const Duration(milliseconds: 40));
  }
}

void main() {
  test(
    'Phone → HTTPS Relay → Rust Host → SSE fixture, both chat modes',
    () async {
      HttpOverrides.global = null;
      final remote = await connectFixture();
      addTearDown(closeFixture);
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      expect(c.error, isNull);
      expect(c.workspaces, isNotEmpty);
      expect(c.models, isNotEmpty);
      expect(c.lane, Lane.chat);
      final phases = <String>{};
      c.addListener(() {
        if (c.messages.any(
          (m) =>
              m.role == 'assistant' &&
              m.text.isNotEmpty &&
              reply.startsWith(m.text) &&
              m.text != reply,
        )) {
          phases.add(c.lane.name);
        }
      });
      for (final mode in [Lane.chat, Lane.agent]) {
        await c.switchLane(mode);
        expect(c.error, isNull, reason: 'switch to $mode');
        expect(c.lane, mode);
        expect(c.canSend, isTrue);
        final choice = c.models.firstWhere((m) => m.key.contains('mobile-e2e'));
        if (mode == Lane.chat) expect(choice.images, isTrue);
        await c.setModel(choice.key, thinking: false);
        expect(c.error, isNull);
        final sent = 'Phone ${mode.name} text';
        final send = c.send(
          sent,
          files: [
            PickedFile(name: 'pixel.png', bytes: pixel, mime: 'image/png'),
          ],
        );
        final initial = c.messages.single;
        expect(initial.optimistic, isTrue);
        await send;
        expect(c.error, isNull, reason: 'accept $mode');
        expect(c.running, isTrue);
        expect(c.messages.first.id, initial.id);
        expect(c.messages.first.text, sent);
        expect(
          c.sentPreview(initial.id, c.messages.first.files.single),
          same(pixel),
          reason: 'reuse the local preview on $mode receipt',
        );
        final id = c.conversationId!;
        await until(
          c,
          () => phases.contains(mode.name),
          'incremental text $mode',
        );
        c.setActive(false);
        await Future<void>.delayed(const Duration(milliseconds: 550));
        c.setActive(true);
        await until(c, () => !c.running && !c.refreshing, 'resume $mode');
        expect(c.messages.where((m) => m.role == 'user'), hasLength(1));
        expect(c.messages.last.text, reply);
        expect(c.messages.last.streaming, isFalse);
        final file = c.messages.first.files.single;
        expect(await c.download(file), pixel);
        await c.refreshHistory();
        final thread = c.history.firstWhere((t) => t.id == id);
        await c.newThread();
        expect(c.messages, isEmpty);
        await c.open(thread);
        expect(c.error, isNull);
        expect(c.messages.first.text, sent);
        expect(c.messages.last.text, reply);
        if (mode == Lane.chat) {
          await c.rename(thread, 'Renamed by mobile');
          expect(c.error, isNull);
          expect(c.title, 'Renamed by mobile');
          expect((await c.search('Renamed')).single.id, id);
          expect(c.messages.last.canRegenerate, isTrue);
          await c.regenerate(c.messages.last);
          await until(c, () => !c.running, 'regenerate');
          expect(c.messages.last.versions, hasLength(2));
          await c.browse(c.messages.last.versions.first);
          expect(c.messages.last.version, 0);
        }
        final note = utf8.encode('mobile attachment content');
        await c.send(
          'Second message from phone',
          files: [
            if (mode == Lane.agent)
              PickedFile(name: 'sample.txt', bytes: note, mime: 'text/plain'),
          ],
        );
        expect(c.error, isNull, reason: 'continue $mode');
        expect(c.running, isTrue);
        await c.stop();
        await until(c, () => !c.running, 'stop $mode');
        expect(c.messages.where((m) => m.role == 'user'), hasLength(2));
        if (mode == Lane.agent) {
          final document = c.messages
              .lastWhere((m) => m.role == 'user')
              .files
              .single;
          expect(await c.download(document), note);
        }
        await c.delete(thread);
        expect(c.error, isNull);
        expect(c.conversationId, isNull);
        expect(c.history.where((t) => t.id == id), isEmpty);
      }
      await c.switchLane(Lane.asta);
      expect(c.error, isNull, reason: 'load Asta timeline');
      expect(c.lane, Lane.asta);
      expect(c.conversationId, isNotNull);
      final model = c.models.firstWhere((m) => m.key.contains('mobile-e2e'));
      await c.setModel(model.key);
      expect(c.error, isNull, reason: 'Asta fixture model');
      await c.setAstaEnabled(true);
      expect(c.error, isNull, reason: 'enable isolated Asta');
      expect(c.canSend, isTrue);
      final delivery = c.send(
        'Hello from mobile Asta',
        files: [
          PickedFile(name: 'sample.png', bytes: pixel, mime: 'image/png'),
        ],
      );
      final id = c.messages.last.id;
      await delivery;
      expect(c.error, isNull, reason: 'Asta user receipt');
      final user = c.messages.singleWhere((m) => m.id == id);
      expect(user.optimistic, isFalse);
      expect(user.text, 'Hello from mobile Asta');
      expect(c.sentPreview(id, user.files.single), same(pixel));
      expect(await c.download(user.files.single), pixel);
      await c.setAstaEnabled(false);
      expect(c.astaEnabled, isFalse);
      expect(phases, containsAll(['chat', 'agent']));
    },
    skip: Platform.environment['MOBILE_TEST_RELAY'] == null
        ? 'Run test/2026-12-27_MobileRemote/run_relay.py --flutter with this file instead.'
        : false,
    timeout: const Timeout(Duration(minutes: 5)),
  );
}
