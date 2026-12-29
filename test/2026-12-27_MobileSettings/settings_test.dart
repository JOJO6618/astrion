import 'dart:convert';

import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:astrion_mobile/settings/host_settings.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

typedef Json = Map<String, dynamic>;

class Fixture implements Remote {
  @override
  String get scope => 'settings-model';
  @override
  String get origin => 'https://fixture.invalid';
  @override
  String get deviceName => 'Test computer with a long device name';
  @override
  String get deviceId => 'test-device';
  final reads = <String>[];
  final writes = <(String, String, Json?)>[];
  bool ignoreWrite = false;
  final prefs = <String, dynamic>{
    'compact_message_display': 'hide_all',
    'user_name': 'Sample',
    'enabled': true,
    'default_permission_mode': 'readonly',
    'hidden_models': ['unavailable'],
    'exa_api_key': 'private-fixture',
  };

  @override
  Future<Json> get(String path, {String? workspace}) async {
    reads.add(path);
    final body = <String, dynamic>{'success': true};
    switch (path) {
      case '/api/personalization':
        return {...body, 'data': Map.of(prefs)};
      case '/api/chat/settings':
        return {
          ...body,
          'data': {
            'settings': {'chat_default_model': 'other'},
            'models': [
              {'key': 'unavailable', 'name': 'Hidden model'},
              {'key': 'other', 'name': 'Public model'},
            ],
            'personalization': prefs,
          },
        };
      case '/api/session-status':
        return {
          ...body,
          'session': {'role': 'viewer'},
        };
      case '/api/host/workspaces':
        return {
          ...body,
          'data': {
            'workspaces': [
              {'workspace_id': 'w', 'label': 'Lab', 'path': '/tmp/lab'},
            ],
          },
        };
      case '/api/sandbox/status':
        return {
          ...body,
          'data': {'platform': 'macOS', 'sandbox_available': true},
        };
      case '/api/sandbox/data-access':
        return {...body, 'saved': false};
      case '/api/path-authorization':
        return {
          ...body,
          'enabled': true,
          'workspace_path': '/tmp/lab',
          'workspace_writable_paths': ['/tmp/other'],
          'workspace_readable_extra_paths': [],
        };
      case '/api/mcp/settings':
        return {
          ...body,
          'data': {
            'servers': [
              {
                'headers': {'Authorization': 'private-fixture'},
                'args': ['private-fixture'],
                'url':
                    'https://user:private-fixture@example.invalid/path?q=private-fixture',
                'env': {'API_KEY': 'private-fixture'},
              },
            ],
          },
        };
      case '/api/custom-models':
        return {
          ...body,
          'models': [
            {'apikey': 'private-fixture', 'extra_parameter': 'private-fixture'},
          ],
        };
      case '/api/codex/settings':
        return {
          ...body,
          'proxy': 'https://user:private-fixture@example.invalid',
          'error': 'private-fixture',
        };
      default:
        throw RemoteError(404, 'private-fixture');
    }
  }

  @override
  Future<Json> request(
    String method,
    String path, {
    Json? data,
    String? workspace,
  }) async {
    writes.add((method, path, data));
    if (!ignoreWrite && path == '/api/personalization') prefs.addAll(data!);
    return {'success': true};
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnsupportedError('unexpected request');
}

Future<void> tap(WidgetTester t, String label) async {
  final target = find.text(label).first;
  await t.ensureVisible(target);
  await t.pumpAndSettle();
  await t.tap(target);
  await t.pumpAndSettle();
}

Future<Conversations> open(
  WidgetTester t,
  Fixture remote, {
  bool zh = false,
}) async {
  t.view.physicalSize = const Size(342, 680);
  t.view.devicePixelRatio = 1;
  addTearDown(t.view.resetPhysicalSize);
  addTearDown(t.view.resetDevicePixelRatio);
  final c = Conversations(remote);
  addTearDown(c.dispose);
  final appearance = Appearance();
  if (!zh) await appearance.change(language: 'en');
  addTearDown(appearance.dispose);
  await t.pumpWidget(
    MaterialApp(
      theme: phoneTheme(zh ? Brightness.dark : Brightness.light),
      locale: Locale(zh ? 'zh' : 'en'),
      supportedLocales: const [Locale('zh'), Locale('en')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () => settingsSheet(
              context,
              c,
              appearance,
              () {},
              true,
              (v) async => v,
            ),
            child: const Text('open'),
          ),
        ),
      ),
    ),
  );
  await tap(t, 'open');
  return c;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test(
    'legacy local preferences retain values and default to folding work',
    () async {
      FlutterSecureStorage.setMockInitialValues({
        'mobile.appearance.v1': 'dark/en/1/0/1',
      });
      final previous = Appearance();
      await previous.load();
      expect(previous.mode, ThemeMode.dark);
      expect(previous.locale, const Locale('en'));
      expect(previous.pinned, isTrue);
      expect(previous.foldWork, isTrue);
      await previous.change(fold: false);
      final next = Appearance();
      await next.load();
      expect(next.foldWork, isFalse);
      expect(next.haptic, isTrue);
      expect(next.reduced, isFalse);
    },
  );

  test(
    'redact credentials from Host responses and errors before display',
    () async {
      final api = HostSettings(Fixture());
      for (final source in [
        SettingSource.personal,
        SettingSource.chat,
        SettingSource.mcp,
        SettingSource.custom,
        SettingSource.codexNetwork,
      ]) {
        expect(
          jsonEncode(await api.read(source)),
          isNot(contains('private-fixture')),
          reason: source.name,
        );
      }
      await expectLater(
        api.read(SettingSource.storage),
        throwsA(
          isA<SettingsFailure>()
              .having((e) => e.status, 'status', 404)
              .having(
                (e) => e.toString(),
                'safe',
                isNot(contains('private-fixture')),
              ),
        ),
      );
    },
  );
  test('readback mismatch never replays a mutation', () async {
    final fixture = Fixture()..ignoreWrite = true;
    final api = HostSettings(fixture);
    await expectLater(
      api.save(SettingSource.personal, {'user_name': 'Someone'}),
      throwsA(
        isA<SettingsFailure>()
            .having((e) => e.status, 'status', 409)
            .having((e) => e.changed, 'changed', true),
      ),
    );
    expect(fixture.writes, hasLength(1));
    expect(fixture.reads, ['/api/personalization']);
  });
  test(
    'workspace changes cannot silently replace newer authorizations',
    () async {
      final fixture = Fixture();
      final api = HostSettings(fixture);
      await expectLater(
        api.savePaths(
          workspace: 'w',
          scope: 'workspace',
          previous: {
            'workspace_path': '/tmp/lab',
            'workspace_writable_paths': [],
            'workspace_readable_extra_paths': [],
          },
          writable: [],
          readable: ['/tmp/file'],
        ),
        throwsA(
          isA<SettingsFailure>().having((e) => e.changed, 'changed', true),
        ),
      );
      expect(fixture.writes, isEmpty);
    },
  );
  test(
    'Chat choices respect hidden models without retaining the rest of personalization',
    () async {
      final data = (await HostSettings(
        Fixture(),
      ).read(SettingSource.chat))['data'];
      expect(data['models'], [
        {'key': 'other', 'name': 'Public model'},
      ]);
      expect(data.containsKey('personalization'), isFalse);
    },
  );

  testWidgets(
    'English preferences patch just the chosen field and update the timeline',
    (t) async {
      final fixture = Fixture();
      final c = await open(t, fixture);
      expect(fixture.reads, isEmpty);
      expect(find.text('English'), findsOneWidget);
      await tap(t, 'Desktop & message display');
      await tap(t, 'System messages');
      await tap(t, 'Brief');
      expect(c.compactMessageDisplay, 'brief');
      expect(fixture.writes, hasLength(1));
      expect(fixture.writes.single.$3, {'compact_message_display': 'brief'});
      expect(fixture.prefs['user_name'], 'Sample');
      expect(fixture.reads, ['/api/personalization', '/api/personalization']);
      await t.pump(const Duration(seconds: 4));
      await t.pumpAndSettle();
      expect(t.takeException(), isNull);
    },
  );
  testWidgets('denied providers do not read the catalog', (t) async {
    final fixture = Fixture();
    await open(t, fixture);
    await tap(t, 'Providers');
    expect(find.text('This account lacks permission.'), findsOneWidget);
    expect(fixture.reads, ['/api/session-status']);
    expect(fixture.writes, isEmpty);
  });
  testWidgets('cancel a permission change on a narrow Chinese screen', (
    t,
  ) async {
    final fixture = Fixture();
    await open(t, fixture, zh: true);
    await tap(t, '工作区与权限');
    await tap(t, '权限');
    await tap(t, '无限制');
    expect(find.text('会影响新对话的文件写入和命令执行。'), findsOneWidget);
    await tap(t, '取消');
    expect(fixture.writes, isEmpty);
    expect(fixture.prefs['default_permission_mode'], 'readonly');
    expect(t.takeException(), isNull);
  });
  testWidgets('older Host shows an explicit unsupported state', (t) async {
    final fixture = Fixture();
    await open(t, fixture);
    await tap(t, 'Remote control');
    expect(
      find.text('This Host does not support this setting.'),
      findsOneWidget,
    );
    expect(find.text('private-fixture'), findsNothing);
    expect(fixture.writes, isEmpty);
  });
}
