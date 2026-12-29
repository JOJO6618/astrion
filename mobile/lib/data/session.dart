import 'dart:async';
import 'dart:convert';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'wire.dart';

const deviceStorage = FlutterSecureStorage(
  aOptions: AndroidOptions(encryptedSharedPreferences: true),
  iOptions: IOSOptions(
    accessibility: KeychainAccessibility.first_unlock_this_device,
  ),
);

int _generation = 0;
final _writesInProgress = <Future<void>>{};

/// Call before deleting all Keychain data on logout. Existing views cannot
/// recreate values after deletion, including from a late dispose or debounce.
Future<void> stopLocalWrites() async {
  _generation++;
  await Future.wait(_writesInProgress.toList());
}

class WriteSession {
  final int _created = _generation;
  bool _ended = false;
  bool get closed => _ended || _created != _generation;
  void close() => _ended = true;
  Future<void> track(Future<void> write) {
    _writesInProgress.add(write);
    return write.whenComplete(() => _writesInProgress.remove(write));
  }
}

/// Small, device/account-scoped recovery journal. Never store raw media here.
/// Serializing operations prevents a delayed pre-acceptance write from
/// resurrecting a submission or restoring an old workspace on restart.
class RecoveryJournal {
  RecoveryJournal(String device) : _key = 'astrion.mobile.v1.$device';
  final String _key;
  final _secure = deviceStorage;
  final _session = WriteSession();
  bool get _closed => _session.closed;
  final _values = <String, dynamic>{};
  Future<void> _writes = Future.value();
  Timer? _debounce;

  Future<void> read() async {
    try {
      final stored = await _secure.read(key: _key);
      if (!_closed && stored != null) {
        _values.addAll({...row(jsonDecode(stored)), ..._values});
      }
    } catch (_) {
      // Keychain locked or app in a platform test harness. Session stays in RAM.
    }
  }

  String get lane => str(_values['lane']);
  String get homeLane => str(_values['home_lane'], lane);
  String? get workspace => optional(_values['workspace']);
  String? selected(String key) => optional(_values['thread:$key']);
  void forgetThread(String route, String id) {
    if (selected(route) == id) _values.remove('thread:$route');
  }

  void visit(String mode, String key, String? id, String? workspace) {
    if (_closed) return;
    _values['lane'] = mode;
    // Asta has its own tab. Keep the last ordinary conversation route intact.
    if (mode == 'chat' || mode == 'agent') _values['home_lane'] = mode;
    _values['workspace'] = workspace;
    _values['thread:$key'] = id;
    unawaited(flush());
  }

  String draft(String scope) => str(_values['draft:$scope']);
  void setDraft(String scope, String text) {
    if (_closed) return;
    final key = 'draft:$scope';
    if (text.isEmpty) {
      _values.remove(key);
    } else {
      _values[key] = text;
    }
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 350), flush);
  }

  Row? payload(String scope) {
    final data = row(_values['send:$scope']);
    return data.isEmpty ? null : data;
  }

  Future<void> checkpoint(String scope, Row? data) {
    if (_closed) return Future.value();
    if (data == null) {
      _values.remove('send:$scope');
    } else {
      _values['send:$scope'] = data;
    }
    return flush();
  }

  Future<void> flush() {
    if (_closed) return Future.value();
    _debounce?.cancel();
    final serialized = jsonEncode(_values);
    _writes = _session.track(
      _writes.then((_) async {
        if (_closed) return;
        try {
          await _secure.write(key: _key, value: serialized);
        } catch (_) {
          // Never downgrade drafts or recovery receipts to plaintext storage.
        }
      }),
    );
    return _writes;
  }

  Future<void> clear() async {
    _session.close();
    _debounce?.cancel();
    _values.clear();
    await _writes;
    await _secure.delete(key: _key);
  }
}
