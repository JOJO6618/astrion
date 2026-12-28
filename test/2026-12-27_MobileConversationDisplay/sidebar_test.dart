import 'dart:async';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversations/controller_test.dart' as fixtures;

class SidebarHost extends fixtures.Host {
  SidebarHost([super.scope]);
  final operations = <(String, String, String?)>[];
  final waits = <String, Completer<Row>>{};
  final pages = <(String?, int)>[];
  final removed = <String?>{};
  String chatTitle = 'Chat alpha';
  bool failTwo = false;
  bool mismatched = false;
  int queries = 0;
  int attempts = 0;
  int count = 42;
  bool prepended = false;

  @override
  Future<Row> get(String path, {String? workspace}) async {
    attempts++;
    if (offline) throw RemoteError(0, 'disconnected');
    final uri = Uri.parse(path);
    final q = uri.queryParameters['q'];
    if (uri.path == '/api/chat/conversations') {
      if (q != null)
        return {
          'data': [
            {'id': 'conv_a', 'title': 'chat $q'},
          ],
        };
      return {
        'data': [
          if (!removed.contains(null)) {'id': 'conv_a', 'title': chatTitle},
        ],
      };
    }
    if (uri.path == '/api/conversations/search') {
      queries++;
      if (waits.containsKey(q)) return waits[q]!.future;
      return {
        'data': {
          'groups': [
            for (final ws in ['two', 'unknown', 'one'])
              {
                'workspace_id': ws,
                'results': [
                  {'conversation_id': 'conv_a', 'title': '$ws $q'},
                  {'id': 'wrong', 'title': 'other', 'workspace_id': 'foreign'},
                ],
              },
          ],
        },
      };
    }
    if (uri.path == '/api/conversations') {
      if (workspace == 'two' && failTwo) throw RemoteError(503, 'unavailable');
      final offset = int.parse(uri.queryParameters['offset']!);
      final limit = int.parse(uri.queryParameters['limit']!);
      pages.add((workspace, offset));
      final total = workspace == 'one' ? count : 3;
      final items = [
        for (
          int i = offset - (prepended ? 1 : 0);
          i < (offset + limit).clamp(0, total) - (prepended ? 1 : 0);
          i++
        )
          if (i != 0 || !removed.contains(workspace))
            {
              'id': i == 0 ? 'conv_a' : 'conv_$i',
              'title': '$workspace alpha $i',
            },
        if (mismatched)
          {'id': 'foreign', 'workspace_id': 'wrong', 'title': 'foreign'},
      ];
      return {
        'data': {'conversations': items, 'has_more': offset + limit < total},
      };
    }
    return super.get(path, workspace: workspace);
  }

  @override
  Future<Row> request(
    String method,
    String path, {
    Row? data,
    String? workspace,
  }) async {
    operations.add((method, path, workspace));
    if (method == 'DELETE') removed.add(workspace);
    if (method == 'PATCH') chatTitle = data!['title'] as String;
    return {'success': true};
  }
}

HistorySection section(Conversations c, String? ws) =>
    c.sections.singleWhere((s) => s.workspaceId == ws);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'new threads at the top do not make expanded pages skip a conversation',
    () async {
      final host = SidebarHost()..count = 75;
      final c = fixtures.controller(host);
      await c.start();
      await c.refreshSidebar();
      await c.loadMoreHistory('one');
      expect(section(c, 'one').threads.length, 60);
      host.prepended = true;
      await c.open(fixtures.first);
      await c.refreshHistory();
      final rows = section(c, 'one').threads;
      expect(rows.first.id, 'conv_-1');
      expect(rows[50].id, 'conv_49');
      expect(rows.last.id, 'conv_58');
      expect(rows.map((t) => t.id).toSet(), hasLength(60));
    },
  );

  test(
    'independent paging and route identity even when three conversations share the same id',
    () async {
      final host = SidebarHost();
      final c = fixtures.controller(host);
      await c.start();
      await c.refreshSidebar();
      expect(c.sections.map((s) => s.workspaceId), [null, 'one', 'two']);
      expect(section(c, 'one').threads, hasLength(30));
      expect(section(c, 'one').hasMore, isTrue);
      expect(section(c, 'two').threads, hasLength(3));
      await c.loadMoreHistory('one');
      expect(host.pages, contains(('one', 30)));
      expect(section(c, 'one').threads, hasLength(42));
      expect(section(c, 'one').hasMore, isFalse);
      expect(section(c, 'two').threads, hasLength(3));
      final chat = section(c, null).threads.single;
      final one = section(c, 'one').threads.first;
      final two = section(c, 'two').threads.first;
      await c.open(two);
      expect(c.workspaceId, 'two');
      expect(c.title, 'Reply from two');
      await c.rename(chat, 'New chat name');
      expect(c.title, 'Reply from two');
      expect(section(c, null).threads.single.title, 'New chat name');
      expect(host.operations.last, (
        'PATCH',
        '/api/chat/conversations/conv_a/title',
        null,
      ));
      await c.delete(one);
      expect(host.operations.last, (
        'DELETE',
        '/api/conversations/conv_a',
        'one',
      ));
      expect(c.workspaceId, 'two');
      expect(c.conversationId, 'conv_a');
      expect(section(c, 'one').threads.where((t) => t.id == 'conv_a'), isEmpty);
      expect(section(c, 'two').threads.first.id, 'conv_a');
      expect(section(c, null).threads.single.id, 'conv_a');
      await c.delete(two);
      expect(c.conversationId, isNull);
      expect(c.workspaceId, 'two');
      expect(host.operations.last, (
        'DELETE',
        '/api/conversations/conv_a',
        'two',
      ));
    },
  );

  test(
    'active view does not grant a malformed thread access to its workspace',
    () async {
      final host = SidebarHost()..mismatched = true;
      final c = fixtures.controller(host);
      await c.start();
      await c.refreshSidebar();
      await c.open(fixtures.first);
      final malformed = [
        const ThreadInfo(id: 'conv_a', title: 'Invalid', lane: Lane.agent),
        const ThreadInfo(
          id: 'conv_a',
          title: 'Invalid',
          lane: Lane.agent,
          workspaceId: 'unknown',
        ),
        const ThreadInfo(
          id: 'conv_a',
          title: 'Invalid',
          lane: Lane.chat,
          workspaceId: 'one',
        ),
      ];
      for (final thread in malformed) {
        await c.open(thread);
        await c.delete(thread);
        await c.rename(thread, 'oops');
      }
      expect(c.workspaceId, 'one');
      expect(c.conversationId, 'conv_a');
      expect(host.operations, isEmpty);
      expect(
        c.sections.expand((s) => s.threads).where((t) => t.title == 'foreign'),
        isEmpty,
      );
    },
  );

  test(
    'local filtering is synchronous, delayed remote query never overwrites the latest',
    () async {
      final host = SidebarHost();
      final c = fixtures.controller(host);
      await c.start();
      await c.refreshSidebar();
      c.setSidebarQuery('two alpha 1');
      expect(c.sidebarQuery, 'two alpha 1');
      expect(section(c, 'two').threads.single.title, 'two alpha 1');
      expect(section(c, 'one').threads, isEmpty);
      expect(host.queries, 0);
      final delayed = Completer<Row>();
      host.waits['slow'] = delayed;
      final request = c.refreshSidebar(query: 'slow');
      await c.refreshSidebar(query: 'new');
      delayed.complete({
        'data': {
          'groups': [
            {
              'workspace_id': 'one',
              'results': [
                {'id': 'conv_a', 'title': 'stale'},
              ],
            },
          ],
        },
      });
      await request;
      expect(c.sidebarQuery, 'new');
      expect(section(c, 'one').threads.single.title, 'one new');
      expect(section(c, 'two').threads.single.title, 'two new');
      expect(section(c, null).threads.single.title, 'chat new');
      expect(c.sections, hasLength(3));
      c.setSidebarQuery('');
      expect(section(c, 'two').threads, hasLength(3));
      await Future<void>.delayed(const Duration(milliseconds: 280));
      expect(host.queries, 2);
    },
  );

  test(
    'cache is bound to device and workspace, failed sections retain their prior results',
    () async {
      final source = fixtures.controller(SidebarHost());
      await source.start();
      await source.refreshSidebar();
      await source.loadMoreHistory('one');
      await Future<void>.delayed(const Duration(milliseconds: 45));
      final host = SidebarHost()..offline = true;
      final resumed = fixtures.controller(host);
      await resumed.start();
      final probes = host.attempts;
      await resumed.refreshSidebar();
      await fixtures.waitUntil(
        () =>
            resumed.sections.length == 3 &&
            resumed.sections.every((s) => s.cached),
      );
      expect(section(resumed, 'one').threads.first.title, 'one alpha 0');
      expect(section(resumed, 'two').threads.first.title, 'two alpha 0');
      expect(section(resumed, null).threads.single.title, 'Chat alpha');
      expect(resumed.offline, isTrue);
      await resumed.refreshSidebar(query: 'one alpha');
      expect(section(resumed, 'one').threads, hasLength(30));
      await resumed.loadMoreHistory('one');
      expect(section(resumed, 'one').threads, hasLength(42));
      await resumed.refreshSidebar(query: 'one alpha 0');
      expect(section(resumed, 'one').threads.single.id, 'conv_a');
      expect(section(resumed, 'two').threads, isEmpty);
      await resumed.refreshSidebar();
      expect(host.attempts, probes);
      final other = fixtures.controller(SidebarHost('other')..offline = true);
      await other.start();
      await other.refreshSidebar();
      expect(other.sections.expand((s) => s.threads), isEmpty);
      host.offline = false;
      host.failTwo = true;
      await resumed.refresh();
      await resumed.refreshSidebar();
      expect(section(resumed, 'one').error, isNull);
      expect(section(resumed, 'one').cached, isFalse);
      expect(section(resumed, 'two').error, 'unavailable');
      expect(section(resumed, 'two').cached, isTrue);
      expect(section(resumed, 'two').threads, hasLength(3));
      host.failTwo = false;
      await resumed.refreshSection('two');
      expect(section(resumed, 'two').error, isNull);
      expect(section(resumed, 'two').cached, isFalse);
    },
  );
}
