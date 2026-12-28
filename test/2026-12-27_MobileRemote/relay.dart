import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'package:astrion_mobile/network/remote.dart';
import 'fixture.dart';

Future<void> main() async {
  try {
    final remote = await connectFixture();
    for (final bad in [
      'http://unsafe.example',
      'https://user@host.example',
      'https://host.example:0',
      'host.example/x',
      'https://host.example?port=1',
    ]) {
      try {
        serverOrigin(bad);
        throw StateError('invalid origin accepted');
      } on RemoteError catch (error) {
        check(error.status == 0, 'invalid origin');
      }
    }
    for (final bad in [
      '//other.example/a',
      'https://other.example',
      '/api/status#external',
      '/api/test\n',
    ]) {
      await remote
          .get(bad)
          .then<void>(
            (_) => throw StateError('nonlocal address accepted'),
            onError: (Object error) => check(
              error is RemoteError && error.status == 0,
              'reject external paths',
            ),
          );
    }
    await remote
        .upload(
          '/api/chat/media',
          'too-large.jpg',
          Uint8List(16 * 1024 * 1024),
          'image/jpeg',
          field: 'media',
        )
        .then<void>(
          (_) => throw StateError('oversized upload accepted'),
          onError: (Object error) => check(
            error is RemoteError && error.status == 413,
            '16 MiB aggregate limit',
          ),
        );
    final large = await remote.get(
      '/api/conversations/conv_20261227_034500_731/bootstrap',
      workspace: 'default',
    );
    check(
      large['data']['messages'][0]['content'] == '${'验证分块' * 1450000}END',
      '17.4 MB compressed chunk reassembly',
    );
    check(
      (await remote.get('/api/session-status'))['logged_in'] == true,
      'Relay session status',
    );
    final png = await File('assets/icon.png').readAsBytes();
    final result = await remote.upload(
      '/api/chat/media',
      '相机.png',
      png,
      'image/png',
      field: 'media',
    );
    final id = result['data']['media_id'];
    final image = await remote.bytes('/api/chat/media/$id');
    check(base64.encode(image) == base64.encode(png), 'multipart roundtrip');
    await session.saved;
    final snapshot = saved!;
    for (final field in ['account', 'fingerprint']) {
      final mismatched = jsonDecode(snapshot) as Map<String, dynamic>;
      mismatched[field] = 'changed';
      check(
        RemoteSession().restoreCached(jsonEncode(mismatched)) == null,
        'reject mismatched cache $field',
      );
      check(
        await RemoteSession.resumeReadOnly(jsonEncode(mismatched)) == null,
        'reject mismatched restored $field',
      );
    }
    final expired = jsonDecode(snapshot) as Map<String, dynamic>;
    for (final cookie in (expired['cookies'] as Map).values) {
      cookie['until'] = 1;
    }
    check(
      RemoteSession().restoreCached(jsonEncode(expired)) == null,
      'ignore expired cache',
    );
    final cached = RemoteSession();
    final preview = cached.restoreCached(snapshot);
    check(
      preview?.scope == remote.scope,
      'restore locally before authorization',
    );
    final responses = await Future.wait([
      preview!.get('/api/session-status'),
      preview.get('/api/conversation-tabs/activity'),
    ]);
    check(
      responses.first['logged_in'] == true && responses.last['success'] == true,
      'one verification before concurrent requests',
    );
    cached.dispose();
    final background = await RemoteSession.resumeReadOnly(snapshot);
    check(
      background?.current?.scope == remote.scope,
      'read-only background restore',
    );
    await background!.current!
        .post('/api/chat/media', {})
        .then<void>(
          (_) => throw StateError('background write accepted'),
          onError: (Object error) => check(
            error is RemoteError && error.status == 401,
            'no credentials for writes',
          ),
        );
    background.dispose();
    check(
      (await remote.get('/api/session-status'))['logged_in'] == true,
      'no ticket rotation in background',
    );
    session.dispose();
    session = RemoteSession(
      persist: (data) async {
        saved = data;
      },
    );
    await session.connect(relay, resume: snapshot);
    final fresh = session.current!;
    check(
      fresh.scope == remote.scope && fresh.deviceName == remote.deviceName,
      'stable restored scope',
    );
    check(
      (await fresh.get('/api/session-status'))['logged_in'] == true,
      'recovered Host',
    );
    await fresh
        .post('/api/chat/media', {})
        .then<void>(
          (_) => throw StateError('missing multipart accepted'),
          onError: (Object error) => check(
            error is RemoteError && error.status == 400,
            'error status',
          ),
        );
    await remote
        .get('/api/session-status')
        .then<void>(
          (_) => throw StateError('stale client survived'),
          onError: (Object error) =>
              check(error is RemoteError && error.status == 0, 'bound client'),
        );
    await session.logout();
    check(saved == null, 'logout clears persisted cookies');
    bool expiredCalled = false;
    final revoked = RemoteSession(onExpired: () => expiredCalled = true);
    final stale = revoked.restoreCached(snapshot)!;
    await stale
        .get('/api/session-status')
        .then<void>(
          (_) => throw StateError('revoked access accepted'),
          onError: (Object error) =>
              check(error is RemoteError && error.status == 401, 'revoked'),
        );
    check(
      revoked.current == null && expiredCalled,
      'retire visible cache on revocation',
    );
    revoked.dispose();
    await session.connect(relay, resume: snapshot);
    check(
      session.step == ConnectStep.account,
      'logged out session cannot be restored',
    );
    stdout.writeln(
      'PASS HTTPS origins, direct/paired login, enrollment, fingerprint, multipart, '
      '17.4 MB compressed history, read-only background client, restart, logout.',
    );
  } finally {
    await closeFixture();
  }
}
