import 'dart:math';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart' as wire;
import 'package:astrion_mobile/ui/welcome_copy.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as f;
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-27_MobileInteraction/interaction_test.dart' show Sample;

class _Host extends f.Host {
  bool empty = false;
  final profile = <String, dynamic>{
    'user_name': '  小明  ',
    'use_custom_names': true,
  };

  @override
  Future<wire.Row> get(String path, {String? workspace}) async {
    if (empty && path == '/api/host/workspaces') {
      return {
        'data': {'workspaces': []},
      };
    }
    if (path == '/api/personalization') return {'data': profile};
    final body = await super.get(path, workspace: workspace);
    if (path == '/api/chat/settings') {
      return {
        'data': <String, dynamic>{
          ...wire.row(body['data']),
          'personalization': profile,
        },
      };
    }
    return body;
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('only an explicit, enabled personal name is displayed', () async {
    final c = f.controller(_Host());
    expect(c.welcomeName, isEmpty);
    await c.start();
    expect(c.error, isNull);
    expect(c.welcomeName, '小明');
    c.setDisplayPreferences({'compact_message_display': 'hide_all'});
    expect(c.welcomeName, '小明');
    c.setDisplayPreferences({'use_custom_names': false});
    expect(c.welcomeName, isEmpty);
    c.setDisplayPreferences({'user_name': ' Jo\n Jo  '});
    expect(c.welcomeName, isEmpty);
    c.setDisplayPreferences({'use_custom_names': true});
    expect(c.welcomeName, 'Jo Jo');
    c.setDisplayPreferences({'user_name': '  '});
    expect(c.welcomeName, isEmpty);
    await c.refreshDisplayPreferences();
    expect(c.welcomeName, '小明');
    expect(f.controller(f.Host('other')).welcomeName, isEmpty);
  });

  test(
    'only explicit new pages redraw, including a new blank with the same route',
    () async {
      final host = _Host();
      final c = f.controller(host);
      final picker = WelcomePicker(random: Random(13));
      WelcomeChoice selected() =>
          picker.forPage(c.welcomeOwner, agent: c.lane == Lane.agent);
      await c.start();
      final chat = selected();
      c.setDraft('Hello');
      await c.refresh();
      expect(selected(), same(chat));
      await c.newThread();
      final second = selected();
      expect(second.questionId, isNot(chat.questionId));
      await c.switchLane(Lane.agent);
      final agent = selected();
      expect(agent.questionId, startsWith('A'));
      await c.switchWorkspace('two');
      expect(selected(), same(agent));
      await c.open(f.second);
      await c.switchWorkspace('one');
      expect(c.conversationId, isNull);
      final before = selected();
      final model = c.modelOwner;
      c.setDraft('one only');
      await c.switchWorkspace('two', fromWelcome: true);
      expect(c.error, isNull);
      expect(c.workspaceId, 'two');
      expect(c.conversationId, isNull);
      expect(c.modelOwner, isNot(same(model)));
      expect(c.draft, isNot('one only'));
      expect(selected(), same(before));
      await c.switchWorkspace('one', fromWelcome: true);
      expect(c.draft, 'one only');
      expect(selected(), same(before));
      await c.open(f.second);
      await c.switchWorkspace('one');
      await c.switchWorkspace('two');
      expect(c.conversationId, f.second.id);
      await c.open(f.first);
      await c.newThread();
      expect(selected(), isNot(same(before)));
      await c.switchLane(Lane.chat);
      expect(selected().questionId, startsWith('C'));
    },
  );

  test(
    'missing workspaces keep the welcome page and never enable an unbound send',
    () async {
      final host = _Host()..empty = true;
      final c = f.controller(host);
      await c.start();
      await c.switchLane(Lane.agent);
      expect(c.error, isNull);
      expect(c.loading || c.canSend, isFalse);
      expect(c.workspaceId, isNull);
      final welcome = c.welcomeOwner;
      host.empty = false;
      await c.refresh();
      expect(c.workspaceId, 'one');
      expect(c.welcomeOwner, same(welcome));
      expect(c.canSend, isTrue);
    },
  );

  test(
    'network retry, resume and preference changes keep the selected page',
    () async {
      final host = _Host();
      final c = f.controller(host);
      await c.start();
      host.offline = true;
      await c.newThread();
      expect(c.offline, isTrue);
      final original = c.welcomeOwner;
      host.offline = false;
      await c.refresh();
      expect(c.error, isNull);
      expect(c.welcomeOwner, same(original));
      c.setActive(true);
      await f.waitUntil(() => !c.refreshing);
      c.setActive(false);
      c.setDisplayPreferences({'user_name': '另一位'});
      expect(c.welcomeOwner, same(original));
    },
  );

  withSurface('opening the drawer and the picker never changes an empty page', (
    t,
  ) async {
    final h = Harness(t, source: Sample()..current = Lane.agent);
    await h.mount();
    String text(String key) =>
        t.widget<Text>(find.byKey(ValueKey('welcome-$key'))).data!;
    final initial = (text('heading'), text('question'));
    await t.tap(find.byKey(const ValueKey('history')).last);
    await h.settle();
    await t.tapAt(const Offset(395, 350));
    await h.settle();
    expect((text('heading'), text('question')), initial);
    await t.tap(find.byKey(const ValueKey('welcome-workspace')));
    await h.settle();
    expect(find.text('Studio'), findsWidgets);
    await t.tapAt(const Offset(20, 30));
    await h.settle();
    expect((text('heading'), text('question')), initial);
  });
}
