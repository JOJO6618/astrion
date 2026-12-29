import 'dart:async';
import 'dart:convert';

import 'entities.dart';
import 'session.dart';
import 'wire.dart';

/// One receipt per conversation, scoped to this phone's connection. Keep it
/// separate from drafts and cached messages, which have different lifetimes.
class CompletionMarks {
  CompletionMarks(String device) : _key = 'astrion.completions.v1.$device';

  final String _key;
  final _session = WriteSession();
  final _read = <String, String>{};
  final _unread = <String, String>{};
  bool _initialized = false;
  Future<void> _writes = Future.value();

  bool get initialized => _initialized;
  String? unread(String scope) => _unread[scope];
  bool viewed(String scope, String task) => _read[scope] == task;

  Future<void> restore() async {
    try {
      final value = await deviceStorage.read(key: _key);
      if (_session.closed || value == null || _initialized) return;
      final saved = row(jsonDecode(value));
      final read = Map<String, String>.from(row(saved['read']));
      final unread = Map<String, String>.from(row(saved['unread']));
      _read.addAll(read);
      _unread.addAll(unread);
      _initialized = true;
    } catch (_) {
      // A missing or locked keychain starts with a fresh baseline.
    }
  }

  void update(List<TaskInfo> tasks) {
    if (_session.closed) return;
    var changed = !_initialized;
    for (final task in tasks) {
      if (task.lane == Lane.asta) continue;
      final scope =
          '${task.lane.name}:${task.workspaceId ?? ''}:${task.conversationId}';
      if (task.running || task.waiting || task.status != 'succeeded') {
        if (_unread.remove(scope) != null) changed = true;
        continue;
      }
      // The first successful index may contain months of old results. Later
      // indexes can include a whole new run between two consecutive polls.
      if (!_initialized) {
        _read[scope] = task.id;
      } else if (!viewed(scope, task.id) && _unread[scope] != task.id) {
        _unread[scope] = task.id;
        changed = true;
      }
    }
    _initialized = true;
    if (changed) _save();
  }

  void markViewed(String scope, String task) {
    if (_session.closed || viewed(scope, task)) return;
    if (_unread[scope] == task) _unread.remove(scope);
    _read[scope] = task;
    if (_initialized) _save();
  }

  void _save() {
    final value = jsonEncode({'read': _read, 'unread': _unread});
    _writes = _session.track(
      _writes.then((_) async {
        if (_session.closed) return;
        try {
          await deviceStorage.write(key: _key, value: value);
        } catch (_) {
          // Keep the in-memory state while secure storage is unavailable.
        }
      }),
    );
  }

  Future<void> clear() async {
    _session.close();
    _read.clear();
    _unread.clear();
    await _writes;
    await deviceStorage.delete(key: _key);
  }
}
