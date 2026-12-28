import 'dart:async';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fixture.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'Merge Chat keys with OAuth capability rows, including typed and legacy effort lists',
    () {
      final list = parseModels(
        catalog,
        chat: [
          {'key': oauth},
          {'model_key': other},
          {'key': simple},
          {'key': 'private'},
          {'key': oauth},
        ],
      );
      expect(list.map((m) => m.key), [oauth, other, simple]);
      expect(list.first.stops, ['low', 'medium', 'high', 'xhigh', 'max']);
      expect(list.first.fallbackEffort(null), 'high');
      expect(list.first.fastAvailable, isTrue);
      expect(list.first.providerId, 'account-1');
      expect(list[1].stops, ['none', 'low', 'high', 'xhigh']);
      expect(list.last.stops, ['none', 'on']);
      expect(list.last.fastAvailable, isFalse);
      final small = parseModels([
        {
          'model_key': 'chatgpt/fast',
          'supports_thinking': true,
          'supports_reasoning_effort': true,
          'supported_reasoning_levels': [
            {'effort': 'low'},
          ],
        },
        {'model_key': 'chatgpt/test', 'fast_only': true},
      ]);
      expect(small.first.fallbackEffort('high'), 'low');
      expect(small.first.isChatgpt, isFalse);
      expect(small.last.stops, ['none']);
    },
  );

  test(
    'Chat draft saves thinking and Fast independently and transmits both on the first message',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.chat);
      await c.setModel(
        oauth,
        thinking: false,
        effort: 'xhigh',
        chatgptFastMode: true,
      );
      expect(c.thinking, isTrue);
      expect(c.effort, 'xhigh');
      expect(c.chatgptFastMode, isTrue);
      await c.setSwarm(true);
      expect(c.swarm, isFalse);
      expect(h.writes, isEmpty);
      await c.send('test');
      final sent = h.writes.single;
      expect(sent.path, '/api/chat/tasks');
      expect(sent.data['thinking_mode'], isTrue);
      expect(row(sent.data['settings'])['reasoning_effort'], 'xhigh');
      expect(row(sent.data['settings'])['chatgpt_fast_mode'], isTrue);
      expect(sent.data.containsKey('ultra_selected'), isFalse);
    },
  );

  test(
    'Chat existing PATCH, null default readback and Fast inheritance exclude Agent-only Swarm',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.chat, existing: true);
      await c.setModel(oauth, effort: null, chatgptFastMode: true);
      final save = h.writes.single;
      expect(save.method, 'PATCH');
      expect(save.path, '/api/chat/conversations/conv_a/settings');
      expect(save.data, {'reasoning_effort': null, 'chatgpt_fast_mode': true});
      expect(c.effort, isNull);
      expect(c.chatgptFastMode, isTrue);
      await c.newThread();
      expect(c.chatgptFastMode, isTrue);
      expect(c.swarm, isFalse);
    },
  );

  test(
    'First Agent request carries Swarm at the top level and exact creation settings',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.agent);
      await c.setModel(oauth, effort: 'max', chatgptFastMode: true);
      await c.setSwarm(true);
      await c.refresh();
      expect(c.effort, 'max');
      expect(c.swarm, isTrue);
      expect(c.chatgptFastMode, isTrue);
      await c.send('first');
      final sent = h.writes.last;
      expect(sent.path, '/api/tasks');
      expect(sent.workspace, 'one');
      expect(sent.data['ultra_selected'], isTrue);
      final settings = row(sent.data['conversation_settings']);
      expect(settings.containsKey('ultra_selected'), isFalse);
      expect(settings['reasoning_effort'], 'max');
      expect(settings['thinking_mode'], isTrue);
      expect(settings['chatgpt_fast_mode'], isTrue);
      expect(settings['work_mode'], 'execute');
    },
  );

  test(
    'Agent writes only changed fields and rereads metadata, with Fast scoped to the current workspace',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.agent, existing: true);
      await c.setModel(oauth, effort: 'high', chatgptFastMode: true);
      expect(h.writes.single.path, '/api/chatgpt-fast-mode');
      expect(h.writes.single.data['enabled'], isTrue);
      expect(c.chatgptFastMode, isTrue);
      await c.setModel(other, effort: 'low', thinking: false);
      expect(h.writes.skip(1).map((w) => w.path), [
        '/api/model',
        '/api/thinking-mode',
        '/api/reasoning-effort',
      ]);
      expect(
        h.writes.every(
          (w) => w.workspace == 'one' && w.data['conversation_id'] == 'conv_a',
        ),
        isTrue,
      );
      expect(c.model, other);
      expect(c.effort, 'low');
      expect(c.thinking, isFalse);
      expect(c.chatgptFastMode, isTrue);
      await c.newThread();
      expect(h.writes.last.data['previous_conversation_id'], 'conv_a');
      expect(c.chatgptFastMode, isTrue);
      await c.switchWorkspace('two');
      expect(
        h.writes.last.data.containsKey('previous_conversation_id'),
        isFalse,
      );
      expect(c.chatgptFastMode, isFalse);
    },
  );

  test(
    'Swarm can change during execution, with a selection snapshot on runtime guidance',
    () async {
      final h = ModelHost()..running = true;
      final c = await controller(h, Lane.agent, existing: true);
      expect(c.running, isTrue);
      await c.setModel(other, effort: 'max');
      expect(h.writes, isEmpty);
      await c.setSwarm(true);
      expect(h.writes.single.method, 'PUT');
      expect(h.writes.single.path, '/api/conversations/conv_a/ultra');
      expect(h.writes.single.data, {'ultra_selected': true});
      expect(c.swarm, isTrue);
      await c.send('go');
      expect(h.writes.last.path, '/api/tasks/run-1/runtime_guidance');
      expect(h.writes.last.data['ultra_selected'], isTrue);
      expect(h.writes.last.data.containsKey('reasoning_effort'), isFalse);
    },
  );

  test(
    'Existing Agent continuation also carries the current Swarm selection',
    () async {
      final h = ModelHost()..meta['ultra_selected'] = true;
      final c = await controller(h, Lane.agent, existing: true);
      await c.send('continue');
      expect(h.writes.last.data['ultra_selected'], isTrue);
      expect(h.writes.last.data.containsKey('conversation_settings'), isFalse);
    },
  );

  test(
    'Asta changes only model and never writes Agent or Chat controls',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.asta);
      await c.setModel(oauth, effort: 'high', chatgptFastMode: true);
      await c.setSwarm(true);
      expect(h.writes.single.path, '/api/asta');
      expect(h.writes.single.data, {'model': oauth});
      expect(c.model, oauth);
      expect(c.swarm, isFalse);
      expect(c.chatgptFastMode, isFalse);
    },
  );

  test(
    'Asta model changes read back even before a conversation is created',
    () async {
      final h = ModelHost()..astaId = null;
      final c = await controller(h, Lane.asta);
      expect(c.model, simple);
      await c.setModel(oauth);
      expect(c.model, oauth);
      expect(h.writes.single.data, {'model': oauth});
    },
  );

  test(
    'Rejected writes never acknowledge or alter the selected value',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.agent, existing: true);
      h.failNext = true;
      await c.setSwarm(true);
      expect(c.swarm, isFalse);
      expect(c.error, 'model update rejected');
      expect(c.recovering, isTrue);
      await c.refresh();
      expect(c.recovering, isFalse);
      expect(c.swarm, isFalse);
    },
  );

  test(
    'Leaving during a scoped model change cannot apply later settings to another thread',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.agent, existing: true);
      final block = Completer<void>();
      h.delay = block;
      final write = c.setModel(other, effort: 'low', thinking: false);
      await c.switchLane(Lane.chat);
      block.complete();
      await write;
      expect(c.model, oauth);
      expect(c.thinking, isTrue);
      expect(h.writes.map((w) => w.path), ['/api/model']);
    },
  );

  test(
    'Refresh picks up hidden models and account defaults without overwriting a deliberate draft',
    () async {
      final h = ModelHost();
      final c = await controller(h, Lane.agent);
      h.hidden.add(oauth);
      h.defaultModel = other;
      h.defaultEffort = 'high';
      await c.refreshSettings();
      expect(c.models.where((m) => m.key == oauth), isEmpty);
      expect(c.model, other);
      expect(c.effort, 'high');
      await c.setModel(other, effort: 'low');
      h.hidden.clear();
      h.defaultModel = oauth;
      await c.refreshSettings();
      expect(c.models.any((m) => m.key == oauth), isTrue);
      expect(c.model, other);
      expect(c.effort, 'low');
    },
  );
}
