part of 'remote.dart';

const _mib = 1024 * 1024;
const _loginCookie = '__Host-astrion_relay';
const _deviceCookie = '__Host-astrion_web_';
final _deviceId = RegExp(r'^[a-f0-9]{32}$');

/// Match Remote discovery. Never redirect credentials to a server-supplied URL.
String serverOrigin(String input) {
  final value = input.trim();
  final address = value.contains('://') ? value : 'https://$value';
  final uri = Uri.tryParse(address);
  if (uri == null ||
      uri.scheme != 'https' ||
      uri.host.isEmpty ||
      uri.hasQuery ||
      uri.hasFragment ||
      uri.userInfo.isNotEmpty ||
      uri.port <= 0 ||
      uri.port > 65535 ||
      !RegExp(
        r'^https://(\[[a-f0-9:]+\]|[a-z0-9._-]+)(:\d+)?/?$',
        caseSensitive: false,
      ).hasMatch(address)) {
    throw RemoteError(
      0,
      _tr('请输入 HTTPS 域名，可包含端口', 'Enter an HTTPS domain with an optional port'),
    );
  }
  return uri.origin;
}

String _localPath(String path) {
  final uri = Uri.tryParse(path);
  if (uri == null ||
      uri.hasScheme ||
      uri.hasAuthority ||
      uri.hasFragment ||
      !path.startsWith('/') ||
      path.startsWith('//') ||
      RegExp(r'[\\\x00-\x1f\x7f]').hasMatch(path)) {
    throw RemoteError(0, _tr('请求地址无效', 'Invalid request path'));
  }
  return uri.toString();
}

typedef _Json = Map<String, dynamic>;
String _tr(String zh, String en) =>
    (selectedLanguage ?? Platform.localeName).startsWith('zh') ? zh : en;

class RemoteError implements Exception {
  final int status;
  final String message;
  final Map<String, dynamic>? body;

  const RemoteError(this.status, this.message, [this.body]);
  @override
  String toString() => message;
}

class _Reply {
  final int status;
  final String? mime;
  final bool forwarded;
  final Uint8List bytes;
  final String? contentRange, etag;

  const _Reply(
    this.status,
    this.mime,
    this.forwarded,
    this.bytes, {
    this.contentRange,
    this.etag,
  });

  RemoteError? get failure {
    if (status >= 200 && status < 300) return null;
    _Json? data;
    if (bytes.length < _mib) {
      try {
        final value = jsonDecode(utf8.decode(bytes));
        if (value is _Json) data = value;
      } on FormatException {
        /* Some proxies substitute their own error page. */
      }
    }
    final error = data?['error'] ?? data?['message'];
    final reason = error is String && error.isNotEmpty ? error : 'HTTP $status';
    return RemoteError(status, reason, data);
  }

  Future<_Json> json() async {
    final error = failure;
    if (error != null) throw error;
    if (status == 204) return {};
    try {
      final input = bytes;
      final value = input.length > 128 * 1024
          ? await Isolate.run(() => _decode(input))
          : _decode(input);
      if (value is _Json) return value;
    } on FormatException {
      /* Retain the original HTTP status. */
    }
    throw RemoteError(status, _tr('服务器返回了无效数据', 'Invalid server response'));
  }

  static dynamic _decode(Uint8List bytes) => jsonDecode(utf8.decode(bytes));
}

/// Root-scoped authentication cookies are held per origin. A paired Host's
/// own cookie never leaves that computer.
class _Transport {
  final String origin;
  final bool relay;
  final void Function() changed;
  final _cookies = <String, ({String value, int until})>{};
  final HttpClient _client;
  bool _closed = false;
  bool requireDiscovery = false;
  Future<void>? _discovery;
  int get _now => DateTime.now().millisecondsSinceEpoch ~/ 1000;

  _Transport(
    this.origin,
    this.relay,
    this.changed, [
    _Json? stored,
    HttpClient? probe,
  ]) : _client =
           probe ??
           (HttpClient()
             ..connectionTimeout = const Duration(seconds: 10)
             ..maxConnectionsPerHost = 6
             ..idleTimeout = const Duration(seconds: 25)
             ..userAgent = 'AstrionRemote/1.0') {
    stored?.forEach((key, data) {
      if (data is _Json &&
          data['value'] is String &&
          data['until'] is int &&
          data['until'] > _now &&
          _validName(key)) {
        _cookies[key] = (
          value: data['value'] as String,
          until: data['until'] as int,
        );
      }
    });
  }

  _Json get saved => {
    for (final entry in _cookies.entries)
      if (entry.value.until > _now)
        entry.key: {'value': entry.value.value, 'until': entry.value.until},
  };

  bool _validName(String name) => relay
      ? name == _loginCookie ||
            name.startsWith(_deviceCookie) &&
                _deviceId.hasMatch(name.substring(_deviceCookie.length))
      : RegExp(r'^[\w.-]+$').hasMatch(name);

  bool get hasLogin =>
      relay ? saved.containsKey(_loginCookie) : saved.isNotEmpty;

  Future<bool> discover() async {
    final descriptor = await (await send(
      'GET',
      '/.well-known/astrion-remote',
      limit: 8192,
      timeout: const Duration(seconds: 10),
      anonymous: true,
    )).json();
    if (descriptor['product'] != 'astrion' ||
        descriptor['protocol'] != 1 ||
        !const ['relay', 'host'].contains(descriptor['role'])) {
      throw RemoteError(
        0,
        _tr(
          '服务器不支持 Astrion Remote',
          'This server does not support Astrion Remote',
        ),
      );
    }
    return descriptor['role'] == 'relay';
  }

  Future<void> _verifyRole() async {
    if (await discover() != relay) {
      throw RemoteError(
        401,
        _tr('服务器类型已变化，请重新连接', 'The server changed. Reconnect to continue.'),
      );
    }
    requireDiscovery = false;
  }

  void close() {
    _closed = true;
    _client.close(force: true);
  }

  void _accept(
    List<Cookie> values,
    Map<String, String> sent,
    String? deviceCookie,
  ) {
    final now = _now;
    bool modified = false;
    for (final cookie in values) {
      final key = cookie.name;
      if (cookie.path != '/' ||
          !cookie.httpOnly ||
          cookie.domain != null ||
          !_validName(key) ||
          relay && key != _loginCookie && key != deviceCookie ||
          relay && !cookie.secure) {
        continue;
      }
      final old = _cookies[key];
      // A late poll must not reinstall a token after rotation or logout.
      if (old?.value != sent[key]) continue;
      final age = cookie.maxAge;
      if (cookie.value.isEmpty || (age != null && age <= 0)) {
        if (_cookies.remove(key) != null) modified = true;
        continue;
      }
      final until = age == null ? 0 : now + min<int>(age, 30 * 86400);
      _cookies[key] = (value: cookie.value, until: until);
      // Avoid a Keychain write per event delta during sliding renewal.
      if (old == null ||
          old.value != cookie.value ||
          old.until ~/ 3600 != until ~/ 3600) {
        modified = true;
      }
    }
    if (modified) changed();
  }

  Future<_Reply> send(
    String method,
    String path, {
    Map<String, String> headers = const {},
    Uint8List? payload,
    int limit = 256 * _mib,
    Duration timeout = const Duration(seconds: 50),
    bool anonymous = false,
  }) async {
    final uri = Uri.parse('$origin${_localPath(path)}');
    if (_closed || uri.origin != origin) {
      throw RemoteError(0, _tr('连接已关闭', 'Connection closed'));
    }
    if (!anonymous && requireDiscovery) {
      await (_discovery ??= _verifyRole().whenComplete(
        () => _discovery = null,
      ));
      if (_closed) throw RemoteError(0, _tr('连接已关闭', 'Connection closed'));
    }
    final now = _now;
    _cookies.removeWhere((_, entry) => entry.until != 0 && entry.until <= now);
    final device =
        relay && uri.pathSegments.length > 2 && uri.pathSegments.first == 'd'
        ? uri.pathSegments[1]
        : null;
    final target = device == null ? null : '$_deviceCookie$device';
    final sent = {
      if (!anonymous)
        for (final entry in _cookies.entries)
          if (!relay || entry.key == _loginCookie || entry.key == target)
            entry.key: entry.value.value,
    };
    try {
      final request = await _client.openUrl(method, uri);
      request.followRedirects = false;
      request.headers.set(HttpHeaders.acceptHeader, 'application/json');
      request.headers.set('Origin', origin);
      headers.forEach((k, v) => request.headers.set(k, v));
      for (final entry in sent.entries) {
        request.cookies.add(Cookie(entry.key, entry.value));
      }
      if (payload != null) {
        request.contentLength = payload.length;
        request.add(payload);
      }
      final response = await request.close().timeout(
        timeout,
        onTimeout: () {
          request.abort();
          throw TimeoutException('HTTP');
        },
      );
      final data = BytesBuilder(copy: false);
      final status = response.statusCode;
      final relayStatus = relay
          ? response.headers.value('x-astrion-host-status')
          : null;
      final maxSize = status >= 400 ? min(limit, _mib) : limit;
      await for (final chunk in response.timeout(timeout)) {
        if (data.length + chunk.length > maxSize) {
          throw RemoteError(
            status >= 400 ? status : 413,
            _tr('服务器响应超过大小限制', 'Response too large'),
          );
        }
        data.add(chunk);
      }
      if (!anonymous && !_closed && status >= 200 && status < 300) {
        _accept(response.cookies, sent, target);
      }
      return _Reply(
        int.tryParse(relayStatus ?? '') ?? status,
        response.headers.contentType?.mimeType,
        relayStatus != null || response.headers.value('x-astrion-exit') == '1',
        data.takeBytes(),
        contentRange: response.headers.value('content-range'),
        etag: response.headers.value('etag'),
      );
    } on TimeoutException {
      throw RemoteError(0, _tr('连接超时，请稍后重试', 'Connection timed out'));
    } on TlsException {
      throw RemoteError(
        0,
        _tr(
          '无法建立受信任的 HTTPS 连接',
          'Could not establish a trusted HTTPS connection',
        ),
      );
    } on IOException {
      throw RemoteError(
        0,
        _tr('连接中断，请检查网络和服务器地址', 'Check your network and server address'),
      );
    } on FormatException {
      throw RemoteError(0, _tr('服务器返回了无效数据', 'Invalid server response'));
    }
  }
}
