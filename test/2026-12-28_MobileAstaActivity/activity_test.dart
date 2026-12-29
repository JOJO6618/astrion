import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:astrion_mobile/ui/asta_message_row.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart' hide Row;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileModels/fixture.dart';

class AstaHost extends ModelHost {
  String? task = 't1';
  Row state = {
    'activity': {'state': 'tool', 'intent': 'Read notes'},
  };
  final messages = <Row>[
    {'id': 'u', 'role': 'user', 'sequence': 1, 'text': 'Hi'},
  ];

  @override
  Future<Row> get(String path, {String? workspace}) async {
    if (path == '/api/asta') {
      return {
        ...await super.get(path),
        'running': task != null,
        'task_id': task,
        'revision': messages.length,
        ...state,
      };
    }
    if (path.startsWith('/api/asta/messages') ||
        path.startsWith('/api/asta/changes')) {
      return {'revision': messages.length, 'messages': messages};
    }
    return super.get(path, workspace: workspace);
  }

  void reply() {
    messages.add({
      'id': 'answer',
      'role': 'assistant',
      'task_id': 't1',
      'sequence': 2,
      'status': 'streaming',
      'text': 'Done',
    });
  }
}

List<ChatItem> visible(Conversations c) => c.transcript(foldWork: true).rows;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'old Host keeps one label across gaps and clears on silent finish',
    () async {
      final h = AstaHost();
      final c = await controller(h, Lane.asta);
      final first = visible(c).last;
      expect(first.text, 'Read notes');
      expect(c.messages, hasLength(1));
      expect(c.waitingForFirstContent, isFalse);
      for (final activity in [
        null,
        {'state': 'wait'},
      ]) {
        h.state = {'activity': activity};
        await c.refresh();
        expect(visible(c).last, same(first));
      }
      h.state = {
        'activity': {'state': 'tool', 'intent': 'Next'},
      };
      await c.refresh();
      expect(visible(c).last.id, first.id);
      expect(visible(c).last.text, 'Next');
      h.task = null;
      await c.refresh();
      expect(visible(c), hasLength(1));
    },
  );

  test(
    'new Host bridges missed calls, even after a reply in the same batch',
    () async {
      final h = AstaHost();
      final c = await controller(h, Lane.asta);
      final key = visible(c).last.id;
      h.reply();
      h.state = {
        'activity': {'state': 'wait'},
        'activity_after': 'answer',
        'activity_hint': {'state': 'tool', 'intent': 'Follow up'},
      };
      await c.refresh();
      expect(visible(c).map((m) => m.text), ['Hi', 'Done', 'Follow up']);
      expect(visible(c)[1].id, key);
      expect(visible(c).last.id, isNot(key));
      h.task = 't2';
      h.state = {};
      await c.refresh();
      expect(visible(c).map((m) => m.text), ['Hi', 'Done']);
    },
  );

  testWidgets('same Asta row survives actual polling and a newer reply', (
    t,
  ) async {
    final h = AstaHost();
    FlutterSecureStorage.setMockInitialValues({});
    final c = Conversations(h)..setActive(false);
    await c.start();
    await c.switchLane(Lane.asta);
    final key = ValueKey(visible(c).last.id);
    final transcript = GlobalKey<TranscriptState>();
    c.addListener(() => transcript.currentState?.updateContent());
    final landing = GlobalKey();
    await t.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Transcript(
            key: transcript,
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
    );
    await t.pump(const Duration(milliseconds: 200));
    expect(find.byType(Activity), findsNothing);
    expect(find.byType(AstaMessageRow), findsNWidgets(2));
    expect(find.text('Read notes'), findsOneWidget);
    final element = t.element(find.byKey(key));
    h.state = {
      'activity': {'state': 'wait'},
    };
    c.setActive(true);
    await t.pump();
    await t.pump(const Duration(milliseconds: 220));
    await t.pump();
    expect(find.text('Read notes'), findsOneWidget);
    h.state = {
      'activity': {'state': 'tool', 'intent': 'Stale'},
    };
    h.reply();
    await t.pump(const Duration(milliseconds: 220));
    await t.pump();
    expect(visible(c).map((m) => m.text), ['Hi', 'Done']);
    expect(find.text('Read notes'), findsNothing);
    expect(t.element(find.byKey(key)), same(element));
    expect(find.byType(RichReply), findsOneWidget);
    await t.pumpWidget(const SizedBox());
    c.dispose();
  });
}
