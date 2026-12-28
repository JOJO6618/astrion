import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:path_provider/path_provider.dart';

import 'session.dart';

/// Owns the temporary file until the system share sheet or preview closes.
/// Only the main app isolate creates transfers, never the notification worker.
class AttachmentDownloads {
  static const _folder = 'astrion-transfers-v1';
  static Future<void>? _startup;
  final _session = WriteSession();
  final _active = <String>{};
  final _folders = <Directory>{};

  static Future<Directory> _root() async =>
      Directory('${(await getApplicationCacheDirectory()).path}/$_folder');

  // A killed app may not reach finally. Finish removing its leftovers before
  // the first transfer, once per process, including after device switches.
  static Future<void> prepare() =>
      _startup ??= clearAll().catchError((Object _) {});

  static Future<void> clearAll() async => _discard(await _root());

  static Future<void> _discard(Directory dir) async {
    try {
      if (await dir.exists()) await dir.delete(recursive: true);
    } on FileSystemException {
      // The OS or sign-out may already have reclaimed this private cache.
    }
  }

  static String _basename(String name) {
    final value = name
        .split(RegExp(r'[/\\]'))
        .last
        .replaceAll(RegExp(r'[\x00-\x1f\x7f:]'), '_')
        .trim();
    if (value.isEmpty || value == '.' || value == '..') return 'attachment';
    if (utf8.encode(value).length <= 240) return value;
    // Keep the extension even for a long server-provided filename.
    return 'attachment-${String.fromCharCodes(value.runes.toList().reversed.take(55).toList().reversed)}';
  }

  Future<void> use({
    required String identity,
    required String name,
    required Stream<Uint8List> chunks,
    required bool Function() current,
    required Future<void> Function(File) open,
  }) async {
    bool valid() => !_session.closed && current();
    if (!valid() || !_active.add(identity)) return;
    Directory? created;
    try {
      await prepare();
      if (!valid()) return;
      final root = await _root();
      await root.create(recursive: true);
      final dir = await root.createTemp('file-');
      created = dir;
      _folders.add(dir);
      if (!valid()) return;
      final target = File('${dir.path}/${_basename(name)}');
      final sink = await target.open(mode: FileMode.writeOnly);
      try {
        await for (final part in chunks) {
          if (!valid()) return;
          // Apply backpressure to the network and bound memory to a chunk.
          await sink.writeFrom(part);
        }
      } finally {
        await sink.close();
      }
      if (valid()) await open(target);
    } finally {
      if (created != null) {
        _folders.remove(created);
        await _discard(created);
      }
      _active.remove(identity);
    }
  }

  Future<void> clear() async {
    _session.close();
    await Future.wait(_folders.toList().map(_discard));
  }
}
