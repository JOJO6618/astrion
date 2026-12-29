import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/session.dart';
import 'package:astrion_mobile/data/thread_store.dart';
import 'package:astrion_mobile/data/wire.dart' as wire;
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversations/controller_test.dart' as fixture;
import '../2026-12-28_MobileRunningOpen/polling_test.dart' as running;

wire.Row view(String label, String kind, {bool delta = false}) {
  final result = running.activeView(label: label, delta: delta);
  final data = result['data'];
  if (!delta) {
    data['messages'] = [
      {'role': 'user', 'message_id': 'old-u', 'content': 'old'},
      {'role': 'assistant', 'message_id': 'old-a', 'content': 'done'},
      {'role': 'user', 'message_id': 'u', 'content': 'start task'},
    ];
  }
  final actions = data['display']['messages'][0]['actions'];
  if (kind == 'text') {
    actions[0] = {
      'type': 'text',
      'id': 'live-text',
      'content': label,
      'streaming': true,
    };
  } else {
    actions[0]['tool']['arguments'] = {'path': 'private-tool-argument'};
  }
  return result;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  for (final kind in ['tool', 'text', 'v4']) {
    test(
      'reopen a running conversation without a prompt-only paint ($kind)',
      () async {
        FlutterSecureStorage.setMockInitialValues({});
        final dir = await Directory.systemTemp.createTemp(
          'mobile-first-paint-',
        );
        final messenger =
            TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
        const paths = MethodChannel('plugins.flutter.io/path_provider');
        const cipher = MethodChannel('com.cyjai.astrion.mobile/history');
        final disk = Completer<void>();
        final network = Completer<wire.Row>();
        messenger.setMockMethodCallHandler(paths, (_) async => dir.path);
        messenger.setMockMethodCallHandler(cipher, (call) async {
          if (call.method == 'open') await disk.future;
          return call.arguments['data'];
        });
        final host = fixture.Host('paint-$kind');
        final c = Conversations(host)..setActive(false);
        final reader = ThreadStore(host.scope);
        try {
          host.snapshot = () => view('first', kind);
          await c.start();
          await c.open(fixture.first);
          host.snapshot = () => view('saved', kind, delta: true);
          await c.refresh();
          await c
              .newThread(); // Force the latest live revision past throttling.
          if (kind == 'v4') {
            MapEntry<String, String>? entry;
            for (var i = 0; i < 100; i++) {
              final values = await deviceStorage.readAll();
              final found = values.entries
                  .where(
                    (e) =>
                        e.value.contains('thread:agent:one:conv_a') &&
                        e.value.contains('saved'),
                  )
                  .firstOrNull;
              if (found != null) {
                entry = found;
                break;
              }
              await Future<void>.delayed(const Duration(milliseconds: 5));
            }
            expect(entry, isNotNull);
            final old = jsonDecode(entry!.value) as wire.Row;
            old['projection'] = 4;
            old.remove('active');
            (old['items'] as List).removeLast();
            await deviceStorage.write(key: entry.key, value: jsonEncode(old));
          }
          final seen = <String>[];
          String? query;
          host.bootstrap = (path, _) async {
            query = Uri.parse(path).queryParameters['mobile_sync'];
            return network.future;
          };
          c.addListener(() {
            final rows = c.transcript(foldWork: true).rows;
            if (rows.isEmpty) return;
            final tail = rows.last;
            final label = tail.label ?? tail.text;
            if (seen.lastOrNull != label) seen.add(label);
          });
          final opened = c.open(fixture.first);
          if (kind != 'v4') {
            await fixture.waitUntil(() => c.cached);
            expect(seen, ['saved']);
            expect(c.messages.last.source, 'preview');
            expect(c.messages.last.tool, isNull);
            expect(c.messages.last.messageId, isNull);
            expect(c.messages.last.streaming, kind == 'text');
            expect(c.running || c.canSend, isFalse);
            expect(query, isNull);
            final values = await deviceStorage.readAll();
            expect(
              values.values.join(),
              isNot(contains('private-tool-argument')),
            );
          }
          disk.complete();
          await fixture.waitUntil(() => query != null);
          expect(query, 'v2.${'a' * 43}.3');
          expect(seen, ['saved']);
          expect(c.messages.last.source, isNot('preview'));
          network.complete(view('new', kind, delta: true));
          await opened;
          expect(seen, ['saved', 'new']);
          expect(c.cached, isFalse);
          expect(c.running, isTrue);
        } finally {
          if (!disk.isCompleted) disk.complete();
          if (!network.isCompleted) network.complete(view('end', kind));
          c.dispose();
          await reader.clear();
          messenger.setMockMethodCallHandler(paths, null);
          messenger.setMockMethodCallHandler(cipher, null);
          await dir.delete(recursive: true);
        }
      },
    );
  }
}
