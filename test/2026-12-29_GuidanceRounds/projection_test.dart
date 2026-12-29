import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/display.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversationDisplay/projection_test.dart'
    show reply, tool, user;

void main() {
  Row input(String id, {bool lead = false, int? ms}) => user(
    id,
    id == 'first' ? 'user' : 'guidance',
    text: lead ? 'same' : id,
    info: {
      'starts_work': !lead,
      if (lead) 'guidance_lead_in': true,
      if (!lead)
        'work_timer': {
          'status': ms == null ? 'working' : 'completed',
          if (ms != null) 'duration_ms': ms,
        },
    },
  );

  for (final count in [1, 3]) {
    test('keep $count queued inputs outside both folds and previews', () {
      final projection = MessageProjection();
      final history = [
        input('first', ms: 2100),
        ...tool('one', 'read_file'),
        user('inline', 'guidance', info: {'starts_work': false}),
        reply('a', 'first answer'),
        for (var i = 1; i < count; i++) input('lead$i', lead: true),
        input('next'),
      ];
      final prefix = [
        'user',
        'work',
        'assistant',
        for (var i = 0; i < count; i++) 'user',
      ];
      final active = projection.build(
        historyItems(
          history: history,
          lane: Lane.agent,
          aliases: {},
          active: true,
        ),
        lane: Lane.agent,
        active: true,
      );
      expect(active.map((m) => m.role), prefix);
      expect(active[1].children.last.text, 'inline');
      expect(active[2].text, 'first answer');
      expect(active.skip(3).where((m) => m.startsWork).single.text, 'next');
      expect(projection.replies.values, ['first answer']);

      history.last = input('next', ms: 3900);
      history.addAll([
        ...tool('two', 'read_file'),
        reply('b', 'second answer'),
      ]);
      final items = historyItems(
        history: history,
        lane: Lane.agent,
        aliases: {},
      );
      final done = projection.build(items, lane: Lane.agent);
      expect(done.map((m) => m.role), [...prefix, 'work', 'assistant']);
      expect(
        done
            .where((m) => m.role == 'work')
            .map((m) => m.elapsed?.inMilliseconds),
        [2100, 3900],
      );
      expect(done.skip(3).take(count).map((m) => m.messageId), [
        for (var i = 1; i < count; i++) 'lead$i',
        'next',
      ]);
      expect(projection.replies.values, ['first answer', 'second answer']);
      final preview = projection.build(items, lane: Lane.agent, preview: true);
      expect(preview.map((m) => m.text), [
        'first',
        'first answer',
        for (var i = 1; i < count; i++) 'same',
        'next',
        'second answer',
      ]);
      final open = projection.build(items, lane: Lane.agent, foldWork: false);
      expect(open.where((m) => m.role == 'user').length, count + 2);
      expect(open.where((m) => m.role == 'work'), isEmpty);
    });
  }
}
