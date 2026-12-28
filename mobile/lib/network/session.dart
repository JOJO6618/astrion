part of 'remote.dart';

enum ConnectStep { server, account, devices, hostPassword, ready }

class RemoteDevice {
  final String id, name, fingerprint, kind;
  final bool approved, online;
  bool get available => approved && online && kind == 'host';

  RemoteDevice._(Map<String, dynamic> row)
    : id = row['id'] as String,
      name = row['name'] as String,
      kind = row['kind'] as String,
      fingerprint = row['fingerprint'] as String,
      approved = row['approved'] == true,
      online = row['online'] == true;
}

/// The UI serializes sign-in and pairing. Persist only server-issued cookies
/// and a device selection, never passwords, one-time tickets or CSRF tokens.
class RemoteSession {
  RemoteSession({this.persist, this.onExpired});

  final Future<void> Function(String?)? persist;
  final void Function()? onExpired;

  ConnectStep step = ConnectStep.server;
  String get origin => _transport?.origin ?? '';
  bool get relay => _transport?.relay ?? false;
  String get hostLabel => _pending?.deviceName ?? '';
  String account = '';
  List<RemoteDevice> devices = const [];
  Remote? _pending;
  Remote? current;
  _Transport? _transport;
  _Transport? _probe;
  Future<void> _writes = Future.value();
  Object? storageError;
  Future<void> get saved => _writes;

  void _save() {
    if (persist == null || current?._cached == true) return;
    final transport = _transport;
    final snapshot = transport == null
        ? null
        : jsonEncode({
            'origin': origin,
            'relay': relay,
            'cookies': transport.saved,
            'selected': current?._device?.id,
            'fingerprint': current?._device?.fingerprint,
            'deviceName': current?._device?.name,
            'scope': current?.scope,
            'account': account,
            'window': current?._window,
            'connected': current != null,
          });
    _writes = _writes.then((_) async {
      try {
        await persist!(snapshot);
        storageError = null;
      } catch (error) {
        // Failure to access the Keychain must never fall back to plaintext.
        storageError = error;
      }
    });
  }

  /// A background wake may read the still-authorized view. It must not
  /// rotate a ticket, trigger Host login or write older cookies to Keychain.
  static Future<RemoteSession?> resumeReadOnly(String snapshot) async {
    final record = jsonDecode(snapshot);
    if (record is! _Json || record['connected'] != true) return null;
    final client = RemoteSession();
    try {
      await client._connect(record['origin'], resume: snapshot, readOnly: true);
      if (client.current != null) return client;
    } catch (_) {
      client.dispose();
      rethrow;
    }
    client.dispose();
    return null;
  }

  Future<void> connect(String input, {String? resume}) =>
      _connect(input, resume: resume, readOnly: false);

  /// Bind an unexpired, previously authenticated cache before any networking.
  /// The first group of requests shares one verification. A network outage
  /// leaves the cache readable; an authorization failure retires this binding.
  Remote? restoreCached(String snapshot) {
    if (current != null || _transport != null) return null;
    final record = jsonDecode(snapshot);
    if (record is! _Json ||
        record['connected'] != true ||
        record['origin'] is! String ||
        record['relay'] is! bool ||
        record['account'] is! String ||
        record['scope'] is! String ||
        record['cookies'] is! _Json) {
      return null;
    }
    final origin = serverOrigin(record['origin']);
    if (origin != record['origin']) return null;
    final viaRelay = record['relay'] == true;
    RemoteDevice? device;
    String? window;
    if (viaRelay) {
      final id = record['selected'];
      final fingerprint = record['fingerprint'];
      final view = record['window'];
      if (id is! String ||
          !_deviceId.hasMatch(id) ||
          fingerprint is! String ||
          fingerprint.isEmpty ||
          view is! String ||
          view.isEmpty ||
          record['deviceName'] is! String ||
          (record['account'] as String).isEmpty) {
        return null;
      }
      device = RemoteDevice._({
        'id': id,
        'name': record['deviceName'],
        'fingerprint': fingerprint,
        'kind': 'host',
        'approved': true,
      });
      window = view;
    } else if (record['selected'] != null ||
        record['window'] != null ||
        record['account'] != '') {
      return null;
    }
    final transport = _Transport(origin, viaRelay, _save, record['cookies'])
      ..requireDiscovery = true;
    _transport = transport;
    account = record['account'];
    final preview = Remote._(this, transport, device, window).._cached = true;
    if (!transport.hasLogin ||
        preview.scope != record['scope'] ||
        viaRelay &&
            !transport.saved.containsKey('$_deviceCookie${preview.deviceId}')) {
      _clear();
      return null;
    }
    step = ConnectStep.ready;
    current = preview;
    return preview;
  }

  Future<void> _verifyCached(Remote source) async {
    final transport = source._transport;
    final device = source._device;
    final invalid = RemoteError(
      401,
      _tr('设备授权已失效，请重新连接', 'Device access expired. Reconnect to continue.'),
    );
    try {
      if (!transport.hasLogin) throw invalid;
      if (device != null) {
        if (!transport.saved.containsKey('$_deviceCookie${device.id}')) {
          throw invalid;
        }
        final data = await (await transport.send('GET', '/api/me')).json();
        source._checkBound();
        if (data['name'] != account) throw invalid;
        _loadDevices(data);
        final actual = devices
            .where((value) => value.id == device.id)
            .firstOrNull;
        if (actual == null ||
            !actual.approved ||
            actual.kind != 'host' ||
            actual.fingerprint != device.fingerprint) {
          throw invalid;
        }
        if (!actual.online) {
          throw RemoteError(503, _tr('电脑暂时离线', 'The computer is offline'));
        }
        final response = await (await transport.send(
          'GET',
          '/d/${device.id}/.astrion/context',
          headers: const {'X-Astrion-View': '1'},
        )).json();
        source._checkBound();
        if (response['view'] != source._window) throw invalid;
      }
      final status = await (await source._send(
        'GET',
        '/api/session-status',
      )).json();
      source._checkBound();
      if (status['logged_in'] != true) throw invalid;
      source._foregroundLogin = true;
      source._cached = false;
      _save();
    } on RemoteError catch (error) {
      if (error.status == 401 || error.status == 403 || error.status == 404) {
        _expired(source);
      }
      rethrow;
    }
  }

  /// Discover the role before submitting even a restored cookie.
  Future<void> _connect(
    String input, {
    String? resume,
    required bool readOnly,
  }) async {
    final address = serverOrigin(input);
    final record = resume == null ? null : jsonDecode(resume);
    _probe?.close();
    final probe = _Transport(address, false, () {});
    _probe = probe;
    late final bool isRelay;
    try {
      isRelay = await probe.discover();
    } catch (_) {
      probe.close();
      rethrow;
    }
    if (!identical(_probe, probe)) return;
    _probe = null;
    final restored =
        record is _Json &&
            record['origin'] == address &&
            record['relay'] == isRelay
        ? record
        : null;
    _clear();
    _transport = _Transport(
      address,
      isRelay,
      _save,
      restored?['cookies'] as _Json?,
      probe._client,
    );
    if (readOnly && !_transport!.hasLogin) return;
    if (!isRelay) {
      await _open(null, null, readOnly: readOnly);
      return;
    }
    step = ConnectStep.account;
    if (!_transport!.hasLogin) {
      _save();
      return;
    }
    try {
      await refresh();
    } on RemoteError catch (error) {
      if (error.status == 401) return;
      rethrow;
    }
    final selected = restored?['selected'];
    for (final device in devices) {
      if (device.id == selected &&
          device.available &&
          restored?['fingerprint'] == device.fingerprint &&
          restored?['account'] == account) {
        final previous = restored?['window'];
        if (previous is String &&
            _transport!.saved.containsKey('$_deviceCookie$selected')) {
          final response = await _transport!.send(
            'GET',
            '/d/${device.id}/.astrion/context',
            headers: const {'X-Astrion-View': '1'},
          );
          if (response.status != 401 && response.status != 403) {
            final view = (await response.json())['view'];
            if (view is String && view == previous) {
              await _open(device, view, readOnly: readOnly);
              break;
            }
          }
        }
        if (!readOnly) await open(device);
        break;
      }
    }
  }

  Future<_Json> _accountCall(String path, [_Json? body]) async {
    final transport = _transport;
    if (transport == null || !transport.relay) {
      throw StateError('No relay connection');
    }
    final reply = await transport.send(
      body == null ? 'GET' : 'POST',
      path,
      headers: {if (body != null) 'Content-Type': _jsonType},
      timeout: path == '/api/account/password'
          ? const Duration(seconds: 105)
          : const Duration(seconds: 20),
      payload: body == null ? null : utf8.encode(jsonEncode(body)),
    );
    if (!identical(_transport, transport)) {
      throw RemoteError(0, _tr('连接已关闭', 'Connection closed'));
    }
    if (reply.status == 401 && path != '/api/account/password') {
      _clearLogin();
    }
    return reply.json();
  }

  Future<void> signIn(String name, String password, {String? invite}) async {
    final result = await _accountCall('/api/account/password', {
      'name': name.trim(),
      'password': password,
      if (invite != null) 'invite': invite.trim(),
    });
    if (result['ok'] != true || !_transport!.hasLogin) {
      throw RemoteError(
        401,
        _tr('登录失败，请检查账号和密码', 'Check your username and password'),
      );
    }
    await refresh();
  }

  Future<void> refresh() async {
    final data = await _accountCall('/api/me');
    _loadDevices(data);
  }

  void _loadDevices(_Json data) {
    if (data['devices'] is! List || data['name'] is! String) {
      throw RemoteError(502, _tr('设备列表无效', 'Invalid device list'));
    }
    final rows = (data['devices'] as List).whereType<_Json>();
    devices = List.unmodifiable(
      rows
          .where(
            (r) =>
                r['id'] is String &&
                _deviceId.hasMatch(r['id']) &&
                r['name'] is String &&
                r['fingerprint'] is String &&
                r['kind'] is String,
          )
          .map(RemoteDevice._),
    );
    account = data['name'];
    if (step == ConnectStep.account) step = ConnectStep.devices;
  }

  Future<String> enroll() async {
    final code = (await _accountCall('/api/enrollments', {}))['code'];
    if (code is! String || !RegExp(r'^[\w-]{43}$').hasMatch(code)) {
      throw RemoteError(502, _tr('配对码无效', 'Invalid pairing code'));
    }
    return code;
  }

  Future<void> approve(RemoteDevice device) async {
    if (device.approved ||
        !devices.any(
          (d) =>
              !d.approved &&
              d.id == device.id &&
              d.fingerprint == device.fingerprint,
        )) {
      throw RemoteError(
        409,
        _tr('设备已变化，请重新核对', 'Device changed. Verify the fingerprint again.'),
      );
    }
    await _accountCall('/api/devices/${device.id}/approve', {});
    await refresh();
  }

  Future<void> open(RemoteDevice device) async {
    if (!device.available ||
        !devices.any(
          (d) =>
              d.available &&
              d.id == device.id &&
              d.fingerprint == device.fingerprint,
        )) {
      throw RemoteError(
        409,
        _tr('设备不可用，请刷新', 'Device unavailable. Refresh to try again.'),
      );
    }
    final id = device.id;
    final result = await _accountCall('/api/devices/$id/open', {});
    final target = Uri.tryParse(result['url'] as String? ?? '');
    final invalid = RemoteError(
      502,
      _tr('中转返回的设备地址无效', 'Invalid device ticket'),
    );
    if (target == null ||
        target.scheme != 'https' ||
        !target.hasAuthority ||
        target.origin != origin ||
        target.userInfo.isNotEmpty ||
        target.hasQuery ||
        target.path != '/d/$id/.astrion/open' ||
        !RegExp(r'^[\w-]{43}$').hasMatch(target.fragment)) {
      throw invalid;
    }
    final claim = await _accountCall('/d/$id/.astrion/claim', {
      'code': target.fragment,
    });
    final window = claim['view'];
    if (claim['ok'] != true ||
        window is! String ||
        window.isEmpty ||
        !_transport!.saved.containsKey('$_deviceCookie$id')) {
      throw invalid;
    }
    await _open(device, window);
  }

  Future<void> _open(
    RemoteDevice? device,
    String? window, {
    bool readOnly = false,
  }) async {
    final candidate = Remote._(this, _transport!, device, window);
    if (readOnly) {
      final status = await (await candidate._send(
        'GET',
        '/api/session-status',
      )).json();
      if (status['logged_in'] == true) _attach(candidate);
      return;
    }
    final ready = await candidate._ready();
    if (!identical(_transport, candidate._transport)) return;
    if (!ready) {
      _pending = candidate;
      step = ConnectStep.hostPassword;
    } else {
      _attach(candidate);
    }
  }

  Future<void> hostLogin(String password) async {
    final remote = _pending!;
    await remote._authenticate(password);
    if (identical(remote, _pending)) _attach(remote);
  }

  void _attach(Remote remote) {
    _pending = null;
    current = remote;
    step = ConnectStep.ready;
    _save();
  }

  void _expired(Remote source) {
    if (current != source) return;
    current = null;
    if (relay) {
      step = ConnectStep.devices;
    } else {
      step = ConnectStep.server;
    }
    _save();
    onExpired?.call();
  }

  void disconnect() {
    current = null;
    _pending = null;
    step = relay ? ConnectStep.devices : ConnectStep.server;
    _save();
  }

  void _clearLogin() {
    current = null;
    _pending = null;
    account = '';
    devices = const [];
    step = ConnectStep.account;
    _transport?._cookies.clear();
    _save();
  }

  void _clear() {
    current = null;
    _pending = null;
    _probe?.close();
    _probe = null;
    _transport?.close();
    _transport = null;
    account = '';
    devices = const [];
    step = ConnectStep.server;
  }

  /// Clear local secrets even if the server is no longer reachable.
  Future<void> logout() async {
    try {
      if (relay && _transport!.hasLogin) {
        await _accountCall('/api/account/logout', {});
      } else if (current != null && !current!._cached) {
        await current!._send('POST', '/logout');
      }
    } finally {
      _clear();
      _save();
      await _writes;
    }
  }

  void dispose() => _clear();
}
