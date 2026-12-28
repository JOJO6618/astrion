import 'dart:io';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileRemote/fixture.dart';
import '../2026-12-27_MobileConversations/relay_test.dart' show until;

void main() {
  test(
    'Relay and Host preserve per-thread modes, thresholds and manual compression',
    () async {
      HttpOverrides.global = null;
      final remote = await connectFixture();
      addTearDown(closeFixture);
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      for (final lane in [Lane.chat, Lane.agent]) {
        await c.switchLane(lane);
        final model = c.models.firstWhere((m) => m.key.contains('mobile-e2e'));
        await c.setModel(model.key, thinking: false);
        if (lane == Lane.agent) {
          await c.setMode(ConversationMode.work, 'ask');
          await c.setMode(ConversationMode.permission, 'approval');
          expect(c.modeValue(ConversationMode.work), 'ask');
          expect(c.conversationId, isNull);
        }
        await c.send('Synthetic ${lane.name} compression test.');
        await until(c, () => !c.running && !c.refreshing, 'initial reply');
        expect(c.canSetThreshold, isTrue);
        await c.setContextThreshold(123456);
        expect(c.error, isNull);
        expect(c.contextThreshold, 123456);
        await c.setContextThreshold(null);
        expect(c.error, isNull);
        expect(c.contextThreshold, isNot(123456));
        if (lane == Lane.chat) {
          expect(c.canCompress, isFalse);
          continue;
        }
        expect(c.modeValue(ConversationMode.work), 'ask');
        await c.setMode(ConversationMode.work, 'plan');
        expect(c.error, isNull);
        expect(c.planLocked, isTrue);
        expect(c.modeValue(ConversationMode.permission), 'readonly');
        expect(c.modeValue(ConversationMode.execution), 'sandbox');
        expect(
          c.canSetMode(ConversationMode.permission, 'unrestricted'),
          isFalse,
        );
        if (c.networkAvailable) {
          await c.setMode(ConversationMode.network, 'none');
          expect(c.modeValue(ConversationMode.network), 'none');
          await c.setMode(ConversationMode.network, 'restricted');
          expect(c.modeValue(ConversationMode.network), 'restricted');
        }
        await c.setMode(ConversationMode.work, 'execute');
        expect(c.modeValue(ConversationMode.permission), 'approval');
        await c.setMode(ConversationMode.permission, 'readonly');
        expect(c.sandboxLocked, isTrue);
        await c.setMode(ConversationMode.permission, 'approval');
        if (c.directAvailable) {
          await c.setMode(ConversationMode.execution, 'direct');
          expect(c.modeValue(ConversationMode.execution), 'direct');
          await c.setMode(ConversationMode.execution, 'sandbox');
          expect(c.modeValue(ConversationMode.execution), 'sandbox');
        }
        for (final endpoint in ['user-questions', 'plan-approvals']) {
          final response = await remote.get(
            '/api/$endpoint/pending',
            workspace: c.workspaceId,
          );
          expect(response['items'], isEmpty);
        }
        expect(c.canCompress, isTrue);
        await c.compressConversation();
        expect(c.error, isNull);
        expect(
          c.compressing || c.messages.any((m) => m.category == 'compression'),
          isTrue,
        );
        await until(
          c,
          () => !c.running && !c.compressing,
          'manual compression',
        );
        expect(
          c.messages.where((m) => m.category == 'compression' && !m.streaming),
          isNotEmpty,
        );
      }
    },
    skip: Platform.environment['MOBILE_TEST_RELAY'] == null
        ? 'Use the disposable Relay fixture.'
        : false,
    timeout: const Timeout(Duration(minutes: 3)),
  );
}
