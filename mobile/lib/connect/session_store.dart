import 'dart:async';

import 'package:flutter/services.dart';
import '../data/attachment_downloads.dart';
import '../data/session.dart' show deviceStorage, stopLocalWrites;
import '../data/thread_store.dart';
import '../network/remote.dart';

const _storage = deviceStorage;
const _key = 'astrion.mobile.session.v1';

RemoteSession? _active;
Remote? get activeRemote => _active?.current;

Future<String?> readSession() => _storage.read(key: _key);

/// Explicit sign-out affects this app's own secure storage only. Stop writes
/// from retired conversations before wiping all saved hosts and their drafts.
Future<void> clearSavedSessions() async {
  await stopLocalWrites();
  try {
    await const MethodChannel(
      'com.cyjai.astrion.mobile/alerts',
    ).invokeMethod<void>('clear');
  } on MissingPluginException {
    // This platform has no system notifications.
  } finally {
    final appearance = await _storage
        .read(key: 'mobile.appearance.v1')
        .catchError((_) => null);
    await _storage.deleteAll();
    if (appearance != null) {
      await _storage.write(key: 'mobile.appearance.v1', value: appearance);
    }
    try {
      await Future.wait([
        ThreadStore.clearAll(),
        AttachmentDownloads.clearAll(),
      ]);
    } on MissingPluginException {
      // No filesystem provider in a platform-independent host.
    }
  }
}

RemoteSession foregroundSession(void Function() onExpired) =>
    _active = RemoteSession(
      onExpired: onExpired,
      persist: (value) => value == null
          ? _storage.delete(key: _key)
          : _storage.write(key: _key, value: value),
    );

/// Returns an independent GET-only client or null if this computer is offline
/// or authorization has expired. The caller owns the returned session.
Future<RemoteSession?> restoreSession() async {
  try {
    await _active?.saved;
    final value = await readSession();
    if (value == null) return null;
    final session = await RemoteSession.resumeReadOnly(value);
    // A user may have switched computers or signed out during verification.
    if (session != null && await readSession() != value) {
      session.dispose();
      return null;
    }
    return session;
  } catch (_) {
    return null;
  }
}
