import 'dart:convert';
import 'dart:io';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileRemote/fixture.dart';
import '../2026-12-27_MobileConversations/relay_test.dart' show until;

void main() {
  final clip = Platform.environment['ASTRION_TEST_VIDEO'];
  test(
    'paired HTTPS device fetches small covers, pins and reopens hidden Chat',
    () async {
      HttpOverrides.global = null;
      final remote = await connectFixture();
      addTearDown(closeFixture);
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      final ws = c.workspaces.first.id;
      final bytes = await File(clip!).readAsBytes();
      for (final mode in ['chat', 'agent', 'asta']) {
        final agent = mode == 'agent';
        final uploaded = await remote
            .upload(
              agent ? '/api/upload' : '/api/$mode/media',
              'movie.mp4',
              bytes,
              'video/mp4',
              workspace: agent ? ws : null,
              field: agent ? 'file' : 'media',
              fields: agent ? {'filename': 'movie.mp4'} : const {},
            )
            .catchError((Object e) => fail('$mode upload: $e'));
        final url = agent
            ? '/user_upload/${Uri.encodeComponent((uploaded['path'] as String).split('/').last)}'
            : '/api/$mode/media/${Uri.encodeComponent(uploaded['data']['media_id'] as String)}';
        final result = await remote
            .videoCover(url, workspace: agent ? ws : null)
            .catchError((Object e) => fail('$mode preview: $e'));
        final jpeg = base64Decode(result['jpeg'] as String);
        expect(jpeg.take(2), [0xff, 0xd8]);
        expect(jpeg.length, lessThan(256 * 1024));
        expect(result['seconds'], closeTo(8, .1));
        final part = await remote.mediaSlice(
          url,
          0,
          1023,
          workspace: agent ? ws : null,
        );
        expect(part.bytes, bytes.take(1024));
        expect(part.total, bytes.length);
      }
      final model = c.models.firstWhere((m) => m.key.contains('mobile-e2e'));
      await c.setModel(model.key, thinking: false);
      await c.send('Chat to pin');
      await until(c, () => c.conversationId != null && !c.running, 'send chat');
      final id = c.conversationId!;
      await c.refreshHistory();
      final thread = c.history.firstWhere((t) => t.id == id);
      await c.setPinned(thread, true);
      c.setShowChat(false);
      await until(
        c,
        () => c.lane == Lane.agent && !c.loading,
        'switch to agent',
      );
      await c.refreshSidebar();
      expect(c.sections.any((s) => s.key == 'chat:'), isFalse);
      expect(c.sections.first.key, 'pinned');
      final pin = c.sections.first.threads.single;
      expect(pin.id, id);
      final meta = await remote.get('/api/chat/conversations/$id/metadata');
      expect(meta['data'].keys, unorderedEquals(['id', 'title']));
      await c.open(pin);
      expect(c.error, isNull);
      expect(c.messages.any((item) => item.text == 'Chat to pin'), isTrue);
      expect(c.showChat, isFalse);
      await c.setPinned(pin, false);
      expect(c.sections.any((s) => s.key == 'pinned'), isFalse);
    },
    skip: clip == null || Platform.environment['MOBILE_TEST_RELAY'] == null
        ? 'Requires an isolated Relay and the documented video fixture'
        : false,
    timeout: const Timeout(Duration(minutes: 4)),
  );
}
