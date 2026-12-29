import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/display.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversations/relay_test.dart' show reply, until;
import '../2026-12-27_MobileRemote/fixture.dart';

void main() {
  test(
    'guide during final streaming text, resume the same task, reopen both folds',
    () async {
      HttpOverrides.global = null;
      final remote = await connectFixture();
      addTearDown(closeFixture);
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      await c.switchLane(Lane.agent);
      final model = c.models.firstWhere((m) => m.key.contains('mobile-e2e'));
      await c.setModel(model.key, thinking: false);
      await c.send('first');
      final id = c.conversationId!;
      await until(
        c,
        () => c.messages.any(
          (m) =>
              m.role == 'assistant' &&
              m.text.isNotEmpty &&
              m.text != reply &&
              reply.startsWith(m.text),
        ),
        'partial answer',
      );
      final task = c.taskId;
      for (final text in ['same', 'same', 'next']) {
        expect(c.canSend, isTrue);
        await c.send(text);
        expect(c.error, isNull);
        expect(c.taskId, task);
      }
      await until(
        c,
        () => c.messages.any((m) => m.source == 'guidance' && m.startsWork),
        'next round',
      );
      expect(c.running, isTrue);
      expect(c.taskId, task);
      final projection = MessageProjection();
      final live = projection.build(c.messages, lane: c.lane, active: true);
      expect(live.take(6).map((m) => m.role), [
        'user',
        'work',
        'assistant',
        'user',
        'user',
        'user',
      ]);
      expect(live[2].text, reply);
      expect(live[5].startsWork, isTrue);
      expect(projection.replies.values, [reply]);
      await until(c, () => !c.running && !c.refreshing, 'completion');
      void verify() {
        final done = projection.build(c.messages, lane: c.lane);
        expect(done.map((m) => m.role), [
          'user',
          'work',
          'assistant',
          'user',
          'user',
          'user',
          'work',
          'assistant',
        ]);
        expect(done.where((m) => m.role == 'user').map((m) => m.text), [
          'first',
          'same',
          'same',
          'next',
        ]);
        expect(done.where((m) => m.startsWork).map((m) => m.text), [
          'first',
          'next',
        ]);
        expect(
          done.where((m) => m.role == 'work').every((m) => m.elapsed != null),
          isTrue,
        );
        expect(projection.replies.values, [reply, reply]);
      }

      verify();
      await c.refreshHistory();
      final thread = c.history.firstWhere((t) => t.id == id);
      await c.newThread();
      await c.open(thread);
      expect(c.error, isNull);
      verify();
    },
    skip: Platform.environment['MOBILE_TEST_RELAY'] == null
        ? 'Run via test/2026-12-27_MobileRemote/run_relay.py --flutter.'
        : false,
    timeout: const Timeout(Duration(minutes: 2)),
  );
}
