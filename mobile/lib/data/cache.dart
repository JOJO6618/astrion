import 'dart:async';
import 'dart:convert';

import 'package:crypto/crypto.dart';

import 'entities.dart';
import 'session.dart';
import 'thread_store.dart' show recentOpen;
import 'wire.dart';

/// A small first-paint index, separate from the unbounded encrypted history
/// files. It may evict any preview without losing a conversation or its base.
/// All values (including the index) stay inside platform-encrypted storage.
///
/// The wire response is deliberately *not* persisted. No runtime identity,
/// permission, tool payload, attachment bytes, pending decision or editable
/// message id has a representation here.
class LocalViews {
  LocalViews(String device) : _prefix = 'astrion.preview.v1.$device.';
  final String _prefix;
  static const _secure = deviceStorage;
  final _digests = <String, String>{};
  final _recent = <String>[];
  final _opened = <String, int>{};
  late final _workspaceKey = _hash('workspaces');
  late final _fixedLists = {
    _workspaceKey,
    _hash('history:chat:'),
    _hash('pinned'),
  };
  String? _visibleHistory, _visibleThread;

  // Opening the drawer refreshes each workspace. Keep the selected local
  // view and the registry even on Hosts with more workspaces than slots.
  void select(String route, String scope) {
    _visibleHistory = _hash('history:$route');
    _visibleThread = _hash('thread:$scope');
  }

  Future<void> _writes = Future.value();
  final _session = WriteSession();
  bool get _closed => _session.closed;
  late final Future<void> _initialized = _open();

  Future<void> _open() async {
    try {
      final value = await _secure.read(key: '${_prefix}index');
      if (value != null && !_closed) {
        final index = jsonDecode(value);
        final keys = strings(index is List ? index : row(index)['keys']);
        final visits = row(row(index)['opened']);
        for (final key in keys.where(
          (id) => RegExp(r'^[a-f0-9]{64}$').hasMatch(id),
        )) {
          if (_closed) return;
          if (index is List) {
            // Earlier previews have no reliable visit time. Retain their lists
            // and remove only undated conversation snippets on first upgrade.
            final old = await _secure.read(key: '$_prefix$key');
            if (old == null) continue;
            if (str(row(jsonDecode(old))['scope']).startsWith('thread:')) {
              await _secure.delete(key: '$_prefix$key');
              continue;
            }
          } else if (visits.containsKey(key)) {
            final when = instant(visits[key]);
            if (when == null || !recentOpen(when, DateTime.now())) {
              await _secure.delete(key: '$_prefix$key');
              continue;
            }
            _opened[key] = when.millisecondsSinceEpoch;
          }
          _recent.add(key);
        }
        if (!_closed && (index is List || _recent.length != keys.length)) {
          await _storeIndex();
        }
      }
    } catch (_) {
      // A locked keychain or malformed preview should never delay networking.
    }
  }

  Future<void> _storeIndex() => _secure.write(
    key: '${_prefix}index',
    value: jsonEncode({'keys': _recent, 'opened': _opened}),
  );

  String _hash(String text) => sha256.convert(utf8.encode(text)).toString();

  Future<Row> _read(String scope) async {
    await _initialized;
    final key = _hash(scope);
    if (_closed || !_recent.contains(key)) return const {};
    try {
      final value = await _secure.read(key: '$_prefix$key');
      if (_closed || value == null || value.length > 32768) return const {};
      final entry = row(jsonDecode(value));
      return entry['scope'] == scope ? entry : const {};
    } catch (_) {
      return const {};
    }
  }

  void _write(String scope, Row? body) {
    if (_closed) return;
    final key = _hash(scope);
    String? serialized = body == null
        ? null
        : jsonEncode({'scope': scope, ...body});
    if (serialized != null &&
        serialized.length > 32768 &&
        body?['items'] is List) {
      final items = List.of(body!['items'] as List);
      while (serialized!.length > 32768 && items.isNotEmpty) {
        if (scope.startsWith('thread:')) {
          items.removeAt(0);
        } else {
          items.removeLast();
        }
        serialized = jsonEncode({'scope': scope, ...body, 'items': items});
      }
    }
    final value = serialized;
    if (value != null) {
      if (value.length > 32768) return;
      final digest = _hash(value);
      if (_digests[key] == digest) return;
      _digests[key] = digest;
    } else {
      _digests.remove(key);
    }
    _writes = _session.track(
      _writes.then((_) async {
        await _initialized;
        if (_closed) return;
        try {
          _recent.remove(key);
          _opened.remove(key);
          if (value == null) {
            await _secure.delete(key: '$_prefix$key');
          } else {
            if (body?['opened'] is int) _opened[key] = body!['opened'] as int;
            _recent.add(key);
            // Conversation previews and the directory cannot evict each other.
            // 64 workspace lists plus Chat, pins and the workspace registry.
            while (_opened.length > 20 ||
                _recent.length - _opened.length > 67) {
              final trimThreads = _opened.length > 20;
              final oldest = _recent.firstWhere(
                (id) =>
                    _opened.containsKey(id) == trimThreads &&
                    !_fixedLists.contains(id) &&
                    id != _visibleHistory &&
                    id != _visibleThread,
              );
              _recent.remove(oldest);
              _opened.remove(oldest);
              _digests.remove(oldest);
              await _secure.delete(key: '$_prefix$oldest');
            }
          }
          await _storeIndex();
          if (value != null) {
            await _secure.write(key: '$_prefix$key', value: value);
          }
        } catch (_) {
          _digests.remove(key);
        }
      }),
    );
  }

  Future<void> flush() => _writes;

  Future<void> clear() async {
    _session.close();
    await _initialized;
    await _writes;
    for (final key in [..._recent, 'index']) {
      await _secure.delete(key: '$_prefix$key');
    }
    _recent.clear();
    _digests.clear();
  }

  Future<List<Workspace>> workspaces() async {
    final value = await _read('workspaces');
    return [
      for (final w in rows(value['items']))
        if (optional(w['id']) != null)
          Workspace(id: str(w['id']), name: str(w['name'])),
    ];
  }

  void rememberWorkspaces(List<Workspace> workspaces) {
    _write('workspaces', {
      'items': [
        for (final w in workspaces.take(64))
          {'id': w.id, 'name': _clip(w.name, 100)},
      ],
    });
  }

  Future<List<Row>> pinned() async =>
      rows((await _read('pinned'))['items']).toList();

  void rememberPinned(Iterable<ThreadInfo> threads) {
    _write('pinned', {
      'items': [
        for (final t in threads.take(100))
          {
            'workspace_id': t.workspaceId ?? '',
            'conversation_id': t.id,
            'title': _clip(t.title, 120),
          },
      ],
    });
  }

  void rememberHistory(String route, List<ThreadInfo> threads) {
    _write('history:$route', {
      'items': [
        for (final t in threads.take(45))
          {
            'id': t.id,
            'title': _clip(t.title, 120),
            'preview': _clip(t.preview, 150),
            'updated': t.updatedAt?.millisecondsSinceEpoch,
          },
      ],
    });
  }

  Future<List<ThreadInfo>> history(String route, Lane lane, String? ws) async {
    final value = await _read('history:$route');
    return [
      for (final raw in rows(value['items']))
        if (optional(raw['id']) != null)
          ThreadInfo(
            id: str(raw['id']),
            title: str(raw['title']),
            lane: lane,
            workspaceId: ws,
            preview: str(raw['preview']),
            updatedAt: instant(raw['updated']),
          ),
    ];
  }

  void forget(String route, String scope) {
    _write('thread:$scope', null);
    _write('history:$route', null);
  }

  void rememberThread(
    String scope,
    String title,
    List<ChatItem> items,
    String? model,
    List<ModelChoice> models, {
    DateTime? opened,
    bool active = false,
  }) {
    final visit = opened ?? DateTime.now();
    if (!recentOpen(visit, DateTime.now())) return;
    final recent = <Row>[];
    int remaining = 12500;
    for (final item in items.reversed.take(100)) {
      // The visible caption is sufficient. Never serialize tool arguments,
      // results, nested items, or the underlying reasoning text.
      if (active && _captionRoles.contains(item.role)) {
        final label = _clip(item.label ?? '', 240);
        if (label.length > remaining) break;
        recent.add({
          'role': item.role,
          'label': label,
          if (item.category == 'compression') 'compression': true,
        });
        remaining -= label.length;
        if (remaining < 100 || recent.length >= 32) break;
        continue;
      }
      if (item.role != 'assistant' && item.role != 'user' ||
          (item.streaming && !active) ||
          item.failed ||
          item.optimistic) {
        continue;
      }
      // Keep message boundaries. A truncated code fence or markdown table
      // must not flash as a raw wall of text while a full snapshot loads.
      if (item.text.length > remaining) break;
      final text = item.text;
      final files = [
        for (final file in item.files.take(4))
          {'name': _clip(file.name, 100), 'mime': _clip(file.mime, 80)},
      ];
      if (text.isEmpty && files.isEmpty) continue;
      recent.add({
        'role': item.role,
        'text': text,
        if (active && item.streaming) 'streaming': true,
        'files': files,
        'time': item.time?.millisecondsSinceEpoch,
        if (item is PreviewAnswer) ...{
          'end': item.endsReply,
          if (item.workBefore) 'work': true,
          if (item.workBefore && item.elapsed != null)
            'ms': item.elapsed!.inMilliseconds,
          if (item.workBefore && item.interrupted) 'stopped': true,
        },
      });
      remaining -= text.length + files.length * 220;
      if (remaining < 100 || recent.length >= 32) break;
    }
    final choice = models.where((m) => m.key == model).firstOrNull;
    _write('thread:$scope', {
      'projection': 5,
      if (active) 'active': true,
      'opened': visit.millisecondsSinceEpoch,
      'title': _clip(title, 180),
      'items': recent.reversed.toList(),
      if (model != null) 'model': {'key': model, 'name': choice?.name ?? model},
    });
  }

  static const _captionRoles = {'tool', 'toolGroup', 'thinking'};

  Future<
    ({
      String title,
      List<ChatItem> items,
      ModelChoice? model,
      bool legacy,
      bool active,
    })?
  >
  thread(String scope) async {
    // A quick return must see the final flush from the page just left.
    await _writes;
    final value = await _read('thread:$scope');
    if (value.isEmpty) return null;
    final opened = instant(value['opened']);
    if (opened == null || !recentOpen(opened, DateTime.now())) {
      _write('thread:$scope', null);
      return null;
    }
    final version = value['projection'];
    if (version != 3 && version != 4 && version != 5) return null;
    final legacy = version == 3;
    final active = version == 5 && value['active'] == true;
    final model = row(value['model']);
    final items = <ChatItem>[];
    for (final item in rows(value['items'])) {
      final role = str(item['role']);
      final id = 'cached:${items.length}';
      if (active && _captionRoles.contains(role)) {
        items.add(
          ChatItem(
            id: id,
            role: role,
            source: 'preview',
            text: '',
            label: str(item['label']),
            category: item['compression'] == true ? 'compression' : null,
          ),
        );
        continue;
      }
      if (role != 'assistant' && role != 'user') continue;
      final text = str(item['text']);
      final time = instant(item['time']);
      final files = [
        for (final f in rows(item['files']))
          ChatFile(name: str(f['name']), mime: str(f['mime'])),
      ];
      if (!legacy && role == 'assistant' && item['end'] is bool) {
        final ms = item['ms'];
        items.add(
          PreviewAnswer(
            id: id,
            text: text,
            time: time,
            files: files,
            workBefore: item['work'] == true,
            endsReply: item['end'] == true,
            elapsed: ms is int && ms >= 0 ? Duration(milliseconds: ms) : null,
            interrupted: item['stopped'] == true,
          ),
        );
      } else {
        items.add(
          ChatItem(
            id: id,
            role: role,
            source: 'preview',
            text: text,
            streaming:
                active && role == 'assistant' && item['streaming'] == true,
            time: time,
            files: files,
          ),
        );
      }
    }
    return (
      legacy: legacy || (version == 4 && items.lastOrNull?.role == 'user'),
      active: active,
      title: str(value['title']),
      items: items,
      model: optional(model['key']) == null
          ? null
          : ModelChoice(key: str(model['key']), name: str(model['name'])),
    );
  }

  static String _clip(String value, int limit) {
    if (value.length <= limit) return value;
    final end = value.codeUnitAt(limit - 1);
    return '${value.substring(0, end >= 0xd800 && end <= 0xdbff ? limit - 1 : limit)}…';
  }
}
