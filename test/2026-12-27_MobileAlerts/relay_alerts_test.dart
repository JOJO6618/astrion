import 'dart:io';

import 'package:astrion_mobile/alerts/activity.dart';
import 'package:astrion_mobile/alerts/alerts.dart';
import 'package:astrion_mobile/connect/session_store.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileRemote/fixture.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'headless worker recovers paired HTTPS session and publishes one private completion',
    () async {
      HttpOverrides.global = null;
      final remote = await connectFixture();
      addTearDown(closeFixture);
      FlutterSecureStorage.setMockInitialValues({
        'astrion.mobile.session.v1': saved!,
      });
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      await c.setModel(
        c.models.firstWhere((m) => m.key.contains('mobile-e2e')).key,
        thinking: false,
      );
      await c.send('never relay this private title');
      expect(c.error, isNull);
      final id = c.conversationId!;
      c.setActive(false);
      final active = rows(
        (await remote.get('/api/conversation-tabs/activity'))['data'],
      );
      final event = active.firstWhere(
        (e) => threadId(e['conversation_id']) == id,
      );
      // The fixture is fast. Seed exactly the run we submitted as the last known
      // foreground run even if the first HTTPS round-trip already saw completion.
      final task = parseTask({
        ...event,
        'running': true,
        'run_status': 'running',
      });
      String value = scanActivity(remote.scope, [task]).checkpoint;
      const worker = MethodChannel('com.cyjai.astrion.mobile/alerts.worker');
      final notices = <Map>[];
      final finished = <bool>[];
      final messenger = binding.defaultBinaryMessenger;
      var scope = remote.scope;
      messenger.setMockMethodCallHandler(worker, (call) async {
        if (call.method == 'begin') return {'scope': scope, 'value': value};
        if (call.method == 'publish') {
          final args = call.arguments as Map;
          expect(args['scope'], remote.scope);
          value = args['value'] as String;
          expect(value, isNot(contains('private')));
          notices.addAll((args['notices'] as List).cast<Map>());
          return true;
        }
        if (call.method == 'finish') finished.add(call.arguments as bool);
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(worker, null));
      await pollAlerts();
      expect(finished, [true]);
      expect(notices, hasLength(1));
      expect(notices.single['route'], alertRoute(remote.scope, task.thread));
      expect(notices.single['body'], anyOf('任务已完成', 'Your task is complete'));
      expect(notices.single.toString(), isNot(contains('private')));
      expect(await readSession(), saved);
      await pollAlerts();
      expect(notices, hasLength(1));
      scope = 'another-device';
      await pollAlerts();
      expect(finished, [true, true, false]);
      expect(notices, hasLength(1));
      expect((await remote.get('/api/session-status'))['logged_in'], isTrue);
    },
    skip: !Platform.environment.containsKey('MOBILE_TEST_RELAY'),
  );
}
