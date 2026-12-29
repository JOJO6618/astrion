import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import 'session.dart';
import 'wire.dart';

const threadLifetime = Duration(hours: 24);

bool recentOpen(DateTime opened, DateTime now) {
  final age = now.difference(opened);
  return age >= const Duration(minutes: -1) && age < threadLifetime;
}

String _digest(String value) => sha256.convert(utf8.encode(value)).toString();

// Compression and decoding can touch an entire conversation. Do not run
// either in a frame callback, or capture a controller in the isolate closure.
Future<Uint8List> _pack(Row value) => Isolate.run(
  () => Uint8List.fromList(gzip.encode(utf8.encode(jsonEncode(value)))),
);
Future<Row> _unpack(Uint8List data) =>
    Isolate.run(() => jsonDecode(utf8.decode(gzip.decode(data))) as Row);

/// One encrypted history and a small, independently replaceable live tail.
/// File times represent visits, never polling or background notification work.
/// The hash in a filename is an opaque lookup key, not an authorization token.
class ThreadStore {
  ThreadStore(String device) : _device = _digest(device);
  final String _device;
  final _writes = WriteSession();
  static const _channel = MethodChannel('com.cyjai.astrion.mobile/history');
  static final _queues = <String, Future<void>>{};
  static final _openingKeys = <String, Future<Uint8List>>{};
  static const _rootName = 'astrion-history-v1';
  static final _owned = RegExp(
    r'^[a-f0-9]{64}\.(history|live)(\.[a-f0-9-]+\.tmp)?$',
  );
  Uint8List? _key;
  Timer? _sweep;
  final _latest = <String, Object>{};

  static Future<Directory> _root() async =>
      Directory('${(await getApplicationCacheDirectory()).path}/$_rootName');
  Future<Directory> _directory() async =>
      Directory('${(await _root()).path}/$_device');
  String get _keyName => 'astrion.history.v1.$_device';

  Future<Uint8List> _getKey() async {
    if (_key != null) return _key!;
    final pending = _openingKeys.putIfAbsent(_device, () async {
      final saved = await deviceStorage.read(key: _keyName);
      if (saved != null) {
        final bytes = base64Decode(saved);
        if (bytes.length != 32)
          throw const FormatException('Invalid history key');
        return bytes;
      }
      final random = Random.secure();
      final key = Uint8List.fromList(
        List.generate(32, (_) => random.nextInt(256)),
      );
      if (_writes.closed) throw StateError('Session closed');
      await deviceStorage.write(key: _keyName, value: base64Encode(key));
      return key;
    });
    try {
      return _key = await pending;
    } finally {
      if (identical(_openingKeys[_device], pending))
        _openingKeys.remove(_device);
    }
  }

  Future<Uint8List> _cipher(String method, String name, Uint8List data) async {
    final result = await _channel.invokeMethod<Uint8List>(method, {
      'key': await _getKey(),
      'data': data,
      'scope': '$_rootName/$_device/$name',
    });
    if (result == null) throw const FormatException('History not available');
    return result;
  }

  // Writes to a single conversation are serialized across page/controller
  // changes. Logout waits for readers as well: opening an entry can touch it.
  Future<void> _enqueue(String scope, Future<void> Function() operation) {
    if (_writes.closed) return Future.value();
    final id = '$_device/${_digest(scope)}';
    final next = (_queues[id] ?? Future<void>.value())
        .then((_) async {
          if (!_writes.closed) await operation();
        })
        .catchError((Object _) {
          // Locked keychain, evicted file or disk pressure: keep the Host usable.
          // Never fall back to a plaintext file.
        });
    _queues[id] = next;
    return _writes.track(
      next.whenComplete(() {
        if (identical(_queues[id], next)) _queues.remove(id);
      }),
    );
  }

  Future<Row?> _readFile(Directory dir, String name, DateTime visit) async {
    final file = File('${dir.path}/$name');
    if (!await file.exists()) return null;
    if (!recentOpen(await file.lastModified(), visit)) {
      await file.delete();
      return null;
    }
    final bytes = await _cipher('open', name, await file.readAsBytes());
    final value = await _unpack(bytes);
    if (_writes.closed) return null;
    await file.setLastModified(visit);
    return value;
  }

  Future<Row?> read(String scope, DateTime visit) async {
    Row? saved;
    await _enqueue(scope, () async {
      final dir = await _directory();
      final name = _digest(scope);
      final body = await _readFile(dir, '$name.history', visit);
      if (body == null || body['scope'] != scope || body['messages'] is! List)
        return;
      saved = body;
      final live = await _readFile(dir, '$name.live', visit);
      if (live != null && live['stamp'] == body['stamp']) body['live'] = live;
    });
    return _writes.closed ? null : saved;
  }

  void save(
    String scope,
    DateTime visit,
    Row data, {
    bool live = false,
    void Function()? onFailure,
  }) {
    if (_writes.closed) return;
    final fileName = '${_digest(scope)}.${live ? 'live' : 'history'}';
    final ticket = Object();
    _latest[fileName] = ticket;
    unawaited(
      _enqueue(scope, () async {
        bool current() =>
            !_writes.closed && identical(_latest[fileName], ticket);
        if (!current() || !recentOpen(visit, DateTime.now())) return;
        try {
          final bytes = await _pack({'scope': scope, ...data});
          if (!current()) return;
          final encrypted = await _cipher('seal', fileName, bytes);
          if (!current()) return;
          final dir = await _directory();
          await dir.create(recursive: true);
          final dest = '${dir.path}/$fileName';
          final temp = File('$dest.${uuid()}.tmp');
          try {
            await temp.writeAsBytes(encrypted, flush: true);
            await temp.setLastModified(visit);
            if (current()) await temp.rename(dest);
          } finally {
            if (await temp.exists()) await temp.delete();
          }
        } catch (_) {
          // Deduplicate scheduled writes, but let a later poll retry a failed
          // current version. A superseded ticket must not dirty a newer one.
          if (current()) onFailure?.call();
          rethrow;
        } finally {
          if (current()) _latest.remove(fileName);
        }
      }),
    );
  }

  void forget(String scope) {
    final name = _digest(scope);
    _latest.remove('$name.history');
    _latest.remove('$name.live');
    unawaited(
      _enqueue(scope, () async {
        final dir = await _directory();
        for (final kind in ['history', 'live']) {
          final file = File('${dir.path}/$name.$kind');
          if (await file.exists()) await file.delete();
        }
      }),
    );
  }

  void maintain() {
    if (_writes.closed || _sweep != null) return;
    void run() {
      if (_writes.closed) return;
      unawaited(_writes.track(_purge().catchError((Object _) {})));
    }

    run();
    _sweep = Timer.periodic(const Duration(minutes: 30), (_) => run());
  }

  static Future<void> _purge() async {
    final root = await _root();
    if (!await root.exists()) return;
    final now = DateTime.now();
    await for (final dir in root.list(followLinks: false)) {
      if (dir is! Directory ||
          !RegExp(
            r'^[a-f0-9]{64}$',
          ).hasMatch(dir.uri.pathSegments.where((s) => s.isNotEmpty).last))
        continue;
      await for (final file in dir.list(followLinks: false)) {
        if (file is! File || !_owned.hasMatch(file.uri.pathSegments.last))
          continue;
        try {
          final modified = await file.lastModified();
          if (recentOpen(modified, now)) continue;
          if (await file.lastModified() == modified) await file.delete();
        } on FileSystemException {
          // A concurrent replacement or OS cache eviction is harmless.
        }
      }
    }
  }

  void dispose() {
    _sweep?.cancel();
    _sweep = null;
  }

  Future<void> clear() async {
    dispose();
    _writes.close();
    await Future.wait(
      _queues.entries
          .where((e) => e.key.startsWith('$_device/'))
          .map((e) => e.value)
          .toList(),
    );
    _key = null;
    await deviceStorage.delete(key: _keyName);
    final dir = await _directory();
    if (await dir.exists()) await dir.delete(recursive: true);
  }

  static Future<void> clearAll() async {
    final dir = await _root();
    if (await dir.exists()) await dir.delete(recursive: true);
  }
}
