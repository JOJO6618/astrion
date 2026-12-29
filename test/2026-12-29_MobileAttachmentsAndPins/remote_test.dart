import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'package:astrion_mobile/attachments/video_cover.dart';
import 'package:astrion_mobile/ui/video_attachment.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/cache.dart';
import 'package:astrion_mobile/data/wire.dart' as wire;
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/new_thread_pull.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:astrion_mobile/ui/welcome_copy.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as f;
import '../2026-12-27_MobileFrontend/scene.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;

class _Host extends f.Host {
  List<wire.Row> pins = [
    for (final ws in ['', 'one', 'two'])
      {'workspace_id': ws, 'conversation_id': 'conv_a'},
  ];
  final titles = <String>[];
  final covers = <(String?, String)>[];
  @override
  Future<wire.Row> videoCover(String path, {String? workspace}) async {
    covers.add((workspace, path));
    return {
      'seconds': 65.3,
      'jpeg': base64Encode([1, 2, 3]),
    };
  }

  @override
  Future<wire.Row> get(String path, {String? workspace}) async {
    if (path == '/api/personalization') {
      return {
        'success': true,
        'data': {'sidebar_pinned_conversations': pins},
      };
    }
    if (path.startsWith('/api/chat/conversations/conv_a?mobile_sync=')) {
      return {
        'data': {
          'display': {'next_event_idx': 0, 'task': null, 'state': {}},
          'document': {
            'id': 'conv_a',
            'title': 'Pinned chat',
            'metadata': {
              'chat': {'revision': 1, 'latest_leaf_id': 'q'},
            },
            'messages': [
              {'message_id': 'q', 'role': 'user', 'content': 'Pinned body'},
            ],
          },
        },
      };
    }
    if (path.endsWith('/metadata')) {
      titles.add(path);
      return {
        'data': {
          'id': 'conv_a',
          'workspace_id': workspace,
          'title': workspace ?? 'Pinned chat',
        },
      };
    }
    return super.get(path, workspace: workspace);
  }

  @override
  Future<wire.Row> post(String path, wire.Row data, {String? workspace}) async {
    if (path == '/api/personalization') {
      expect(data.keys, ['sidebar_pinned_conversations']);
      pins = wire.rows(data.values.single).toList();
      return {'success': true};
    }
    return super.post(path, data, workspace: workspace);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  test(
    'hidden chat keeps mixed pins, scopes, search and no Chat history requests',
    () async {
      final host = _Host();
      final c = f.controller(host)..setShowChat(false, initial: true);
      await c.start();
      await c.refreshSidebar();
      await f.waitUntil(
        () =>
            c.sections.first.key == 'pinned' &&
            c.sections.first.threads.length == 3,
      );
      expect(c.lane, Lane.agent);
      expect(c.sections.first.threads.map((t) => t.workspaceId), [
        null,
        'one',
        'two',
      ]);
      expect(c.sections.first.threads.first.title, 'Pinned chat');
      expect(c.sections.skip(1).expand((s) => s.threads), isEmpty);
      expect(c.sections.any((s) => s.key == 'chat:'), isFalse);
      expect(host.titles, contains('/api/chat/conversations/conv_a/metadata'));
      await c.open(c.sections.first.threads.first);
      expect(c.error, isNull);
      expect(c.lane, Lane.chat);
      expect(c.conversationId, 'conv_a');
      expect(c.messages.single.text, 'Pinned body');
      expect(c.homeLane, Lane.agent);
      expect(c.showChat, isFalse);
      expect(
        host.reads.where((p) => p.startsWith('/api/chat/conversations')),
        isEmpty,
      );
      c.setSidebarQuery('Pinned');
      expect(c.sections.first.threads.single.lane, Lane.chat);
      c.setSidebarQuery('');
      await c.setPinned(f.second, false);
      expect(host.pins.map((t) => t['workspace_id']), ['', 'one']);
      expect(c.sections.last.threads.single.id, 'conv_a');
      await c.setPinned(f.second, true);
      expect(host.pins.map((t) => t['workspace_id']), ['two', '', 'one']);
      c.setShowChat(true);
      expect(c.sections.any((s) => s.key == 'chat:'), isTrue);
    },
  );

  test(
    'both blank modes retain greeting and restore only their own drafts',
    () async {
      final c = f.controller(_Host());
      final picker = WelcomePicker();
      await c.start();
      final original = picker.forPage(c.welcomeOwner, agent: false);
      c.setDraft('chat');
      await c.switchWorkspace('two', fromWelcome: true);
      expect(c.lane, Lane.agent);
      expect(c.conversationId, isNull);
      expect(c.draft, isEmpty);
      expect(
        picker.forPage(c.welcomeOwner, agent: true).headingId,
        original.headingId,
      );
      c.setDraft('two');
      await c.switchWelcomeChat();
      expect(c.lane, Lane.chat);
      expect(c.draft, 'chat');
      await c.switchWorkspace('two', fromWelcome: true);
      expect(c.draft, 'two');
    },
  );

  test(
    'Chat visibility defaults on, preserves local media and dock preferences',
    () async {
      FlutterSecureStorage.setMockInitialValues({
        'mobile.appearance.v1': 'system//1/0/1/1/1',
      });
      final a = Appearance();
      await a.load();
      expect(a.showChat, isTrue);
      await a.change(chat: false);
      final b = Appearance();
      await b.load();
      expect(b.showChat, isFalse);
      expect(b.pinned && b.mediaPages, isTrue);
    },
  );

  test(
    'over 20 workspaces retain Chat directory ahead of network and isolate connections',
    () async {
      final cache = LocalViews('fixture');
      cache.rememberHistory('chat:', const [
        ThreadInfo(id: 'before', title: 'Already here', lane: Lane.chat),
      ]);
      for (var i = 0; i < 70; i++) {
        cache.rememberHistory('agent:w$i', [
          ThreadInfo(
            id: 'id$i',
            title: 'title',
            lane: Lane.agent,
            workspaceId: 'w$i',
          ),
        ]);
      }
      await cache.flush();
      expect(
        await LocalViews('fixture').history('agent:w69', Lane.agent, 'w69'),
        isNotEmpty,
      );
      expect(
        await LocalViews('other').history('chat:', Lane.chat, null),
        isEmpty,
      );
      final gate = Completer<void>();
      final host = f.Host()..wait = gate.future;
      final c = f.controller(host);
      final starting = c.start();
      await f.waitUntil(() => c.sections.first.threads.isNotEmpty);
      expect(c.sections.first.threads.single.title, 'Already here');
      gate.complete();
      await starting;
    },
  );

  test(
    'same URL preview is shared within one workspace only, with no original read',
    () async {
      final host = _Host();
      final c = f.controller(host);
      ChatFile video(String workspace) => ChatFile(
        name: 'x.mp4',
        mime: 'video/mp4',
        workspaceId: workspace,
        url: '/user_upload/x.mp4',
      );
      final first = remoteCover(c, video('one'));
      expect(remoteCover(c, video('one')), same(first));
      expect((await first)?.seconds, 65);
      await remoteCover(c, video('two'));
      expect(host.covers, [
        ('one', '/user_upload/x.mp4'),
        ('two', '/user_upload/x.mp4'),
      ]);
      expect(host.reads, isEmpty);
    },
  );

  testWidgets('gallery cover and duration survive the outgoing tile', (
    tester,
  ) async {
    final bytes = Uint8List.fromList([0, 1, 2]);
    final image = base64Decode(
      'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLttAAAAABJRU5ErkJggg==',
    );
    useGalleryCover(bytes, image, 65);
    final cover = localCover(bytes, 'movie.mov');
    expect(localCover(bytes, 'other.mov'), same(cover));
    await tester.pumpWidget(
      MaterialApp(
        home: Center(
          child: SizedBox.square(
            dimension: 72,
            child: VideoTile(poster: cover),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.byType(Image), findsOneWidget);
    expect(find.text('1:05'), findsOneWidget);
  });

  testWidgets(
    'offline, synchronizing and failed images never become file chips',
    (tester) async {
      final scene = Scene();
      addTearDown(scene.dispose);
      for (final mime in ['image/jpeg', 'video/mp4']) {
        for (final ready in [false, true]) {
          await tester.pumpWidget(
            MaterialApp(
              home: Center(
                child: FileTile(
                  data: scene,
                  file: ChatFile(
                    name: 'very long file name.jpg',
                    mime: mime,
                    url: ready && mime.startsWith('image') ? '/a' : null,
                  ),
                  load: () async => throw const FormatException('Unavailable'),
                  retry: () {},
                  preview: ready,
                ),
              ),
            ),
          );
          await tester.pump();
          final box = tester.getSize(
            find.byKey(const ValueKey('attachment-square')),
          );
          expect(box.width, box.height);
          expect(find.text('very long file name.jpg'), findsNothing);
        }
      }
    },
  );

  testWidgets(
    'direct overdrag arms, reverses, cancels and commits only on release',
    (tester) async {
      final controller = ScrollController();
      addTearDown(controller.dispose);
      var count = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: NewThreadPull(
              controller: controller,
              owner: 'one',
              bottom: 20,
              onCreate: () => count++,
              child: ListView(
                controller: controller,
                physics: const BouncingScrollPhysics(
                  parent: AlwaysScrollableScrollPhysics(),
                ),
                children: const [SizedBox(height: 1400)],
              ),
            ),
          ),
        ),
      );
      controller.jumpTo(controller.position.maxScrollExtent);
      await tester.pump();
      final armed = find.byKey(const ValueKey('pull-new-armed'));
      Future<TestGesture> pull() async {
        final gesture = await tester.startGesture(const Offset(300, 520));
        for (var i = 0; i < 9; i++) {
          await gesture.moveBy(const Offset(0, -38));
          await tester.pump(const Duration(milliseconds: 25));
        }
        expect(armed, findsOneWidget);
        expect(count, 0);
        return gesture;
      }

      final reverse = await pull();
      await reverse.moveBy(const Offset(0, 220));
      await tester.pump();
      await reverse.up();
      await tester.pumpAndSettle();
      expect(count, 0);
      controller.jumpTo(controller.position.maxScrollExtent);
      await tester.pump();
      await (await pull()).cancel();
      await tester.pumpAndSettle();
      expect(count, 0);
      final release = await pull();
      await release.up();
      await tester.pump(const Duration(milliseconds: 220));
      expect(count, 1);
      await tester.pumpAndSettle();
      controller.jumpTo(controller.position.maxScrollExtent + 200);
      await tester.pumpAndSettle();
      expect(count, 1);
    },
  );

  testWidgets(
    'running Agent accepts a new thread through the real transcript',
    (tester) async {
      final scene = Scene()
        ..current = Lane.agent
        ..id = 'conv_a'
        ..active = true
        ..items = [
          ChatItem(
            id: 'm',
            role: 'assistant',
            text: List.filled(40, 'Test').join('\n'),
          ),
        ];
      final h = Harness(tester, source: scene);
      await h.mount();
      final state = tester.state<TranscriptState>(find.byType(Transcript));
      state.reveal(animated: false);
      await tester.pump();
      final gesture = await tester.startGesture(const Offset(200, 570));
      for (var i = 0; i < 10; i++) {
        await gesture.moveBy(const Offset(0, -36));
        await tester.pump(const Duration(milliseconds: 22));
      }
      expect(scene.id, 'conv_a');
      expect(find.byKey(const ValueKey('pull-new-armed')), findsOneWidget);
      await gesture.up();
      await h.settle();
      expect(scene.id, isNull);
      expect(scene.lane, Lane.agent);
      await h.settle();
    },
  );
}
