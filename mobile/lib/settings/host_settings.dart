import 'dart:convert';

import '../network/remote.dart';
import '../data/wire.dart' show Row, row, rows, str, strings, pathPart;

/// The shape and update verb are part of each Rust handler's contract. Keep
/// separate endpoints independent, so e.g. no Codex service cannot block Chat.
enum SettingSource {
  personal('personalization', view: 'data'),
  session('session-status', view: 'session'),
  chat('chat/settings', method: 'PATCH', view: 'data.settings'),
  providers('providers/catalog'),
  models('v1/models'),
  custom('custom-models'),
  choices('sub_agents/models'),
  codex('codex/accounts'),
  codexNetwork('codex/settings'),
  workspace('host/workspaces', view: 'data'),
  sandbox('sandbox/status', view: 'data'),
  dataAccess('sandbox/data-access'),
  paths('path-authorization'),
  blocking('command-blocking'),
  hostPassword('host-password'),
  crosspet('crosspet'),
  remote('remote/device', method: 'PATCH'),
  sites('browser-site-permissions'),
  mcp('mcp/settings', view: 'data'),
  dream('dream', method: 'PATCH', view: 'settings'),
  asta('asta', method: 'PATCH', view: 'settings'),
  usage('usage-stats', view: 'data'),
  storage('storage-stats', view: 'data');

  const SettingSource(this.path, {this.method = 'POST', this.view = ''});
  final String path, method, view;
  String get endpoint => '/api/$path';
  Row unpack(Row response) {
    var current = response;
    if (view.isNotEmpty) {
      for (final key in view.split('.')) {
        current = row(current[key]);
      }
    }
    return current;
  }
}

class SettingsFailure implements Exception {
  const SettingsFailure(this.status, {this.changed = false});
  final int status;
  final bool changed;
}

String _urlLabel(String input) {
  final uri = Uri.tryParse(input);
  if (uri == null || uri.host.isEmpty) return '';
  return Uri(
    scheme: uri.scheme,
    host: uri.host,
    port: uri.hasPort ? uri.port : null,
    path: uri.path,
  ).toString();
}

/// No raw remote exceptions, provider secrets, proxy credentials, MCP process
/// environments or headers are handed to a widget, clipboard or local store.
Object? _redact(Object? value) {
  if (value is List) return value.map(_redact).toList();
  if (value is! Map) return value;
  final result = <String, dynamic>{};
  for (final entry in value.entries) {
    final key = entry.key as String;
    final data = entry.value;
    if (key == 'apikey' ||
        key.endsWith('api_key') ||
        key == 'password' ||
        key == 'token' ||
        key == 'access_token' ||
        key == 'refresh_token') {
      result['${key}_set'] = data is String && data.trim().isNotEmpty;
    } else if (const {
      'error',
      'models_error',
      'last_error',
      'headers',
      'env',
      'extra_parameter',
      'args',
      'login_flow',
      'skills_catalog_snapshot',
    }.contains(key)) {
      if (data != null && data != '') result['${key}_present'] = true;
    } else if (data is String &&
        const {
          'proxy',
          'effective_proxy',
          'url',
          'base_url',
          'searxng_base_url',
        }.contains(key)) {
      result[key] = data.isEmpty ? '' : _urlLabel(data);
      if (result[key] != data) result['${key}_redacted'] = true;
    } else {
      result[key] = _redact(data);
    }
  }
  return result;
}

class HostSettings {
  HostSettings(this.remote);
  final Remote remote;

  Future<Row> _request(
    String method,
    String path, {
    Row? body,
    String? workspace,
  }) async {
    try {
      final response = method == 'GET'
          ? await remote.get(path, workspace: workspace)
          : await remote.request(
              method,
              path,
              data: body,
              workspace: workspace,
            );
      if (response['success'] != true) throw const SettingsFailure(422);
      return response;
    } on RemoteError catch (e) {
      // Never surface a provider's response body. Errors may echo credentials.
      throw SettingsFailure(e.status);
    }
  }

  Future<Row> read(
    SettingSource source, {
    String? workspace,
    Map<String, String>? query,
  }) async {
    final suffix = query?.isNotEmpty == true
        ? '?${Uri(queryParameters: query).query}'
        : '';
    final response = await _request(
      'GET',
      '${source.endpoint}$suffix',
      workspace: workspace,
    );
    if (source.view.isNotEmpty && source.unpack(response).isEmpty) {
      throw const SettingsFailure(422);
    }
    if (source == SettingSource.chat) {
      final data = row(response['data']);
      final hidden = strings(
        row(data['personalization'])['hidden_models'],
      ).toSet();
      return row(
        _redact({
          ...response,
          'data': {
            'settings': data['settings'],
            'models': rows(
              data['models'],
            ).where((e) => !hidden.contains(e['key'])).toList(),
          },
        }),
      );
    }
    return row(_redact(response));
  }

  Future<Row> request(
    String method,
    String path, {
    Row? body,
    String? workspace,
  }) async {
    final response = await _request(
      method,
      path,
      body: body,
      workspace: workspace,
    );
    return row(_redact(response));
  }

  /// Send just the changed fields. Never retry a mutation when a GET fails.
  Future<Row> save(SettingSource source, Row patch, {String? workspace}) async {
    await _request(
      source.method,
      source.endpoint,
      body: patch,
      workspace: workspace,
    );
    final response = await read(source, workspace: workspace);
    final values = source.unpack(response);
    for (final entry in patch.entries) {
      if (entry.key.endsWith('api_key')) {
        if (values['${entry.key}_set'] != str(entry.value).isNotEmpty) {
          throw const SettingsFailure(409, changed: true);
        }
        continue;
      }
      final current = values[entry.key];
      if (!values.containsKey(entry.key) || !_matches(current, entry.value)) {
        throw const SettingsFailure(409, changed: true);
      }
    }
    return response;
  }

  static bool _matches(dynamic a, dynamic b) {
    if (a == b) return true;
    if (a is List && b is List) {
      return a.length == b.length && b.every(a.contains);
    }
    if (a is Map && b is Map) {
      return b.keys.every((key) => _matches(a[key], b[key]));
    }
    return (a == null && b == '') || (a == '' && b == null);
  }

  /// A write replaces both lists. Do not overwrite edits made on the computer
  /// while the form was open or apply them to a newly selected workspace.
  Future<Row> savePaths({
    required String? workspace,
    required String scope,
    required Row previous,
    required List<String> writable,
    required List<String> readable,
  }) async {
    if (scope != 'workspace' && scope != 'global') {
      throw const SettingsFailure(400);
    }
    const target = SettingSource.paths;
    final prefix = scope == 'global' ? '' : 'workspace_';
    final rw = '${prefix}writable_paths';
    final ro = '${prefix}readable_extra_paths';
    bool same(Row current, Object? w, Object? r) =>
        current['enabled'] == true &&
        current['workspace_path'] == previous['workspace_path'] &&
        _matches(current[rw], w) &&
        _matches(current[ro], r);
    final fresh = await read(target, workspace: workspace);
    if (!same(fresh, previous[rw], previous[ro])) {
      throw const SettingsFailure(409, changed: true);
    }
    if (same(fresh, writable, readable)) return fresh;
    await _request(
      target.method,
      target.endpoint,
      workspace: workspace,
      body: {
        'scope': scope,
        'writable_paths': writable,
        'readable_extra_paths': readable,
      },
    );
    final result = await read(target, workspace: workspace);
    if (!same(result, writable, readable)) {
      throw const SettingsFailure(409, changed: true);
    }
    return result;
  }

  /// Custom models are replaced with PUT. Preserve the exact existing key and
  /// optional fields in memory only. Never carry a secret to a new destination.
  Future<void> storeCustomModel(String? original, Row fields) async {
    const target = SettingSource.custom;
    Row current = {};
    if (original != null) {
      final data = await _request('GET', target.endpoint);
      final item = rows(
        data['models'],
      ).where((e) => e['model_name'] == original).firstOrNull;
      if (item == null) throw const SettingsFailure(409, changed: true);
      current = item;
      if (fields['url'] != current['url']) current.remove('extra_parameter');
      if (str(fields['apikey']).isEmpty) {
        if (fields['url'] != current['url']) throw const SettingsFailure(400);
        fields = Map.of(fields)..remove('apikey');
      }
    }
    final body = <String, dynamic>{...current, ...fields}
      ..removeWhere((key, value) => value == null);
    await _request(
      original == null ? 'POST' : 'PUT',
      original == null
          ? target.endpoint
          : '${target.endpoint}/${pathPart(original)}',
      body: body,
    );
  }

  Future<void> saveMcp(String? id, Row fields) async {
    final path = id == null
        ? '/api/mcp/servers'
        : '/api/mcp/servers/${pathPart(id)}';
    final current = id == null
        ? <String, dynamic>{}
        : row((await _request('GET', path))['data']);
    if (id != null && current.isEmpty) {
      throw const SettingsFailure(409, changed: true);
    }
    // A destination change must not inherit any existing secret options.
    if (id != null &&
        ['url', 'command', 'args', 'transport', 'cwd'].any(
          (key) =>
              fields.containsKey(key) &&
              jsonEncode(fields[key]) != jsonEncode(current[key]),
        )) {
      current.remove('headers');
      current.remove('env');
    }
    await _request(
      id == null ? 'POST' : 'PUT',
      path,
      body: {...current, ...fields},
    );
  }
}
