import 'dart:async';
import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileRemote/fixture.dart';

void main() {
  test(
    'real Host keeps two simultaneous Agent workspace sections, search results and deletion isolated',
    () async {
      HttpOverrides.global = null;
      FlutterSecureStorage.setMockInitialValues({});
      final other = await Directory.systemTemp.createTemp(
        'mobile-display-workspace-',
      );
      addTearDown(() => other.delete(recursive: true));
      final remote = await connectFixture();
      addTearDown(closeFixture);
      final registration = await remote.post('/api/host/workspaces/create', {
        'path': other.path,
        'label': 'Mobile display fixture',
        'set_default': false,
      });
      final second = str(
        row(row(registration['data'])['workspace'])['workspace_id'],
      );
      expect(second, isNotEmpty);
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      expect(c.workspaces.map((w) => w.id), containsAll(['default', second]));
      final sent = <String, String>{};
      for (final ws in ['default', second]) {
        await c.switchWorkspace(ws);
        expect(c.error, isNull, reason: 'select fixture workspace');
        await c.setModel(
          c.models.firstWhere((m) => m.key.contains('mobile-e2e')).key,
          thinking: false,
        );
        await c.send('AstrionMobileSectionTest ${sent.length + 1}');
        expect(c.error, isNull, reason: 'post to isolated workspace');
        final end = DateTime.now().add(const Duration(seconds: 25));
        while (c.running && DateTime.now().isBefore(end)) {
          await Future<void>.delayed(const Duration(milliseconds: 90));
        }
        expect(c.running, isFalse);
        expect(c.displayMessages.first.role, 'user');
        expect(
          c.displayMessages.last.text,
          contains('the disconnected client.'),
        );
        sent[ws] = c.conversationId!;
      }
      HistorySection section(String ws) =>
          c.sections.singleWhere((s) => s.workspaceId == ws);
      await c.refreshSidebar();
      expect(c.sections.first.lane, Lane.chat);
      for (final ws in sent.keys) {
        expect(
          section(
            ws,
          ).threads.any((t) => t.id == sent[ws] && t.workspaceId == ws),
          isTrue,
        );
      }
      await c.refreshSidebar(query: 'AstrionMobileSectionTest');
      for (final ws in sent.keys) {
        final match = section(ws).threads.single;
        expect(match.workspaceId, ws);
        expect(match.id, sent[ws]);
      }
      final untouched = c.conversationId;
      await c.delete(section('default').threads.single);
      expect(c.error, isNull);
      expect(c.workspaceId, second);
      expect(c.conversationId, untouched);
      expect(section('default').threads, isEmpty);
      expect(section(second).threads.single.id, untouched);
      await c.refreshSidebar();
      expect(
        section('default').threads.where((t) => t.id == sent['default']),
        isEmpty,
      );
      expect(section(second).threads.single.id, untouched);
    },
    skip: Platform.environment['MOBILE_TEST_RELAY'] == null
        ? 'Run with test/2026-12-27_MobileRemote/run_relay.py --flutter.'
        : false,
    timeout: const Timeout(Duration(minutes: 5)),
  );
}
