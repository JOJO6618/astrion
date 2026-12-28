import 'dart:convert';
import 'dart:io';
import 'package:flutter_test/flutter_test.dart';
import 'package:astrion_mobile/settings/host_settings.dart';
import '../2026-12-27_MobileRemote/fixture.dart';

typedef Source = SettingSource;
void main() {
  test(
    'temporary Host settings read and write',
    () async {
      HttpOverrides.global = null;
      final settings = HostSettings(await connectFixture());
      try {
        for (final endpoint in Source.values) {
          final response = await settings.read(
            endpoint,
            workspace: endpoint == Source.paths ? 'default' : null,
          );
          check(response['success'] == true, endpoint.name);
          check(
            !jsonEncode(response).contains('isolated-fixture-only'),
            'secret redaction',
          );
        }
        final initial = Source.personal.unpack(
          await settings.read(Source.personal),
        );
        await settings.save(Source.personal, {
          'user_name': 'Mobile Tester',
          'enabled': true,
        });
        for (final value in ['full', 'hidden', 'hide_all', 'brief']) {
          final response = await settings.save(Source.personal, {
            'compact_message_display': value,
          });
          final prefs = Source.personal.unpack(response);
          check(
            prefs['user_name'] == 'Mobile Tester' && prefs['enabled'] == true,
            'field merge',
          );
          check(
            prefs['default_permission_mode'] ==
                initial['default_permission_mode'],
            'no implicit permission change',
          );
        }
        await settings.save(Source.personal, {
          'search_provider': 'exa',
          'exa_api_key': 'dummy-fixture-key',
        });
        final prefs = await settings.read(Source.personal);
        check(
          !jsonEncode(prefs).contains('dummy-fixture-key') &&
              prefs['data']['exa_api_key_set'] == true,
          'hide search API key',
        );
        await settings.save(Source.personal, {'exa_api_key': ''});
        await settings.save(Source.personal, {
          'hidden_models': ['mobile-e2e'],
        });
        await settings.save(Source.personal, {'hidden_models': []});
        await settings.save(Source.chat, {
          'chat_instructions': 'Mobile Chat integration',
          'chat_network_enabled': false,
        });
        await settings.save(Source.dream, {'nightly_time': '03:07'});
        await settings.save(Source.asta, {'free_pokes': false});
        await settings.save(Source.blocking, {
          'enabled': true,
          'rules': ['mobile-temporary'],
        });
        await settings.save(Source.codexNetwork, {'proxy_enabled': false});
        final service = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        var discoveryCalls = 0;
        service.listen((request) async {
          if (request.method == 'GET' &&
              request.uri.path == '/v1/models' &&
              request.headers.value(HttpHeaders.authorizationHeader) ==
                  'Bearer local-only-fixture') {
            discoveryCalls++;
            request.response.headers.contentType = ContentType.json;
            request.response.write(
              jsonEncode({
                'data': [
                  {'id': 'phone-mock-chat', 'object': 'model'},
                ],
              }),
            );
          } else {
            request.response.statusCode = 404;
          }
          await request.response.close();
        });
        try {
          await settings.request(
            'POST',
            '/api/providers/connect',
            body: {
              'provider_id': 'phone-local',
              'name': 'Local provider fixture',
              'base_url': 'http://127.0.0.1:${service.port}/v1',
              'api_key': 'local-only-fixture',
            },
          );
          final catalog = await settings.read(Source.providers);
          check(
            !jsonEncode(catalog).contains('local-only-fixture'),
            'conceal credential',
          );
          final provider = (catalog['catalog'] as List).firstWhere(
            (e) => e['entry_kind'] == 'connection' && e['custom'] == true,
          );
          check(provider['models_count'] == 1, 'provider model discovery');
          await settings.request(
            'POST',
            '/api/providers/${provider['id']}/refresh',
          );
          check(discoveryCalls == 2, 'refresh provider');
          await settings.request('DELETE', '/api/providers/${provider['id']}');
          final finalRows =
              (await settings.read(Source.providers))['catalog'] as List;
          check(
            !finalRows.any((e) => e['id'] == provider['id']),
            'provider disconnected',
          );
        } finally {
          await service.close(force: true);
        }
        await settings.storeCustomModel(null, {
          'model_name': 'phone-test',
          'model_id': 'unit-model',
          'apikey': 'dummy-model-key',
          'url': 'https://example.invalid/v1',
          'multimodal': 'image',
          'context_window': 8000,
        });
        await settings.storeCustomModel('phone-test', {
          'model_name': 'phone-renamed',
          'model_id': 'unit-model',
          'apikey': '',
          'url': 'https://example.invalid/v1',
        });
        final entries = await settings.read(Source.custom);
        check(
          !jsonEncode(entries).contains('dummy-model-key'),
          'masked custom credential',
        );
        final model = (entries['models'] as List).firstWhere(
          (m) => m['model_name'] == 'phone-renamed',
        );
        check(
          model['apikey_set'] == true && model['context_window'] == 8000,
          'preserve model credentials and fields',
        );
        try {
          await settings.storeCustomModel('phone-renamed', {
            'url': 'https://different.invalid/v1',
          });
          throw StateError('secret reuse across destinations');
        } on SettingsFailure catch (e) {
          check(e.status == 400, 'different endpoint');
        }
        await settings.request('DELETE', '/api/custom-models/phone-renamed');
        await settings.saveMcp(null, {
          'id': 'mobileMcp',
          'name': 'Test',
          'transport': 'streamable_http',
          'enabled': false,
          'url': 'https://example.invalid/mcp',
          'timeout_seconds': 10,
        });
        await settings.saveMcp('mobileMcp', {'name': 'Updated'});
        final mcp = Source.mcp.unpack(await settings.read(Source.mcp));
        check(
          (mcp['servers'] as List).any(
            (m) => m['name'] == 'Updated' && m['enabled'] == false,
          ),
          'update inactive MCP',
        );
        await settings.request(
          'PUT',
          '/api/mcp/access/main',
          body: {'server_ids': <String>[]},
        );
        await settings.request(
          'PUT',
          '/api/mcp/access/sub/default',
          body: {'inherit': false, 'server_ids': <String>[]},
        );
        await settings.request('DELETE', '/api/mcp/servers/mobileMcp');
        await settings.request(
          'POST',
          '/api/host/workspaces/rename',
          body: {'workspace_id': 'default', 'label': 'Test project'},
        );
        final workspaces = Source.workspace.unpack(
          await settings.read(Source.workspace),
        );
        check(
          (workspaces['workspaces'] as List).any(
            (w) => w['label'] == 'Test project',
          ),
          'workspace rename',
        );
        final paths = await settings.read(Source.paths, workspace: 'default');
        if (paths['enabled'] == true) {
          final file = '${paths['workspace_path']}/fixture-example';
          final granted = await settings.savePaths(
            workspace: 'default',
            scope: 'workspace',
            previous: paths,
            writable: [],
            readable: [file],
          );
          check(
            granted['workspace_readable_extra_paths'].single == file,
            'workspace-only read access',
          );
          await settings.savePaths(
            workspace: 'default',
            scope: 'workspace',
            previous: granted,
            writable: [],
            readable: [],
          );
        }
        await settings.request('POST', '/api/storage-stats/refresh', body: {});
        final remote = await settings.read(Source.remote);
        await settings.request(
          'PATCH',
          '/api/remote/device/policy',
          body: {'id': remote['device']['id'], 'allow_direct': false},
        );
        check(
          (await settings.read(Source.remote))['policy']['allow_direct'] ==
              false,
          'preserve sandbox mode',
        );
        await settings.request(
          'POST',
          '/api/sandbox/data-access',
          body: {'allowed': false},
        );
        check(
          (await settings.read(Source.dataAccess))['saved'] == false,
          'keep protected data private',
        );
        check(
          Source.storage.unpack(
                await settings.read(Source.storage),
              )['available'] ==
              true,
          'storage scan',
        );
        print(
          'PASS ${Source.values.length} settings endpoints, Host preference merges, Chat, agents, custom models, MCP, workspace and storage',
        );
      } finally {
        await closeFixture();
      }
    },
    timeout: const Timeout(Duration(minutes: 2)),
    skip: !Platform.environment.containsKey('MOBILE_TEST_RELAY'),
  );
}
