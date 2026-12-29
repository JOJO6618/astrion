import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import '../language.dart';

part 'http.dart';
part 'session.dart';

class MediaSlice {
  const MediaSlice(this.bytes, this.total, this.mime, this.etag);
  final Uint8List bytes;
  final int total;
  final String? mime, etag;
}

const _jsonType = 'application/json';
const _partsType = 'application/vnd.astrion.parts+json';

/// Bound once to a specific login, device and Host window. Old clients fail
/// closed after a switch, even when the new device has the same workspace ID.
class Remote {
  Remote._(this._session, this._transport, this._device, this._window)
    : scope = sha256
          .convert(
            utf8.encode(
              jsonEncode([
                _transport.origin,
                _session.account,
                _device?.id,
                _device?.fingerprint,
              ]),
            ),
          )
          .toString();

  final RemoteSession _session;
  final _Transport _transport;
  final RemoteDevice? _device;
  final String? _window;
  String? _csrf;
  bool _foregroundLogin = false;
  bool _cached = false;
  Future<void>? _verification;
  Future<void>? _pendingChallenge;
  String get deviceName => _device?.name ?? Uri.parse(origin).authority;
  String get deviceId => _device?.id ?? 'host';
  String get origin => _transport.origin;
  final String scope;

  Future<Map<String, dynamic>> get(String path, {String? workspace}) =>
      request('GET', path, workspace: workspace);

  Future<Map<String, dynamic>> post(
    String path,
    Map<String, dynamic> data, {
    String? workspace,
  }) => request('POST', path, data: data, workspace: workspace);

  Future<Map<String, dynamic>> request(
    String method,
    String path, {
    Map<String, dynamic>? data,
    String? workspace,
  }) async {
    if (_cached) await _verifyCached();
    _checkBound();
    final reply = await _send(
      method.toUpperCase(),
      path,
      workspace: workspace,
      payload: data == null ? null : utf8.encode(jsonEncode(data)),
      type: data == null ? null : _jsonType,
    );
    final value = await (reply.mime == _partsType ? await _parts(reply) : reply)
        .json();
    _checkBound();
    return value;
  }

  Future<Map<String, dynamic>> videoCover(
    String path, {
    String? workspace,
  }) async {
    if (_cached) await _verifyCached();
    _checkBound();
    // An older Host that ignores this representation must not send the movie.
    final response = await _send(
      'GET',
      path,
      workspace: workspace,
      videoCover: true,
      range: 'bytes=0-0',
    );
    _checkBound();
    if (response.status != 200 || response.mime != 'application/json') {
      throw const FormatException('Video cover unavailable');
    }
    return response.json();
  }

  Future<Uint8List> bytes(String path, {String? workspace}) async {
    final collected = BytesBuilder(copy: false);
    await for (final chunk in fileChunks(path, workspace: workspace)) {
      collected.add(chunk);
    }
    return collected.takeBytes();
  }

  /// Read one absolute range, retaining the same login and Relay binding as downloads.
  Future<MediaSlice> mediaSlice(
    String path,
    int start,
    int end, {
    String? workspace,
  }) async {
    if (_cached) await _verifyCached();
    _checkBound();
    if (start < 0 || end < start || end - start >= 4 * _mib) {
      throw const FormatException('Invalid media range');
    }
    final response = await _send(
      'GET',
      path,
      workspace: workspace,
      parts: false,
      range: 'bytes=$start-$end',
    );
    _checkBound();
    final bytes = response.bytes;
    if (response.status == 200 && bytes.isNotEmpty) {
      if (start >= bytes.length) throw const FormatException('Outside media');
      return MediaSlice(
        Uint8List.sublistView(bytes, start, min(end + 1, bytes.length)),
        bytes.length,
        response.mime,
        response.etag,
      );
    }
    final range = RegExp(
      r'^bytes (\d+)-(\d+)/(\d+)$',
    ).firstMatch(response.contentRange ?? '');
    if (response.status != 206 ||
        range == null ||
        int.parse(range[1]!) != start ||
        bytes.isEmpty ||
        int.parse(range[2]!) != start + bytes.length - 1 ||
        start + bytes.length > min(end + 1, int.parse(range[3]!))) {
      throw const FormatException('Invalid media response');
    }
    return MediaSlice(
      bytes,
      int.parse(range[3]!),
      response.mime,
      response.etag,
    );
  }

  // Relay already forwards byte ranges. Read the real resource in bounded
  // chunks and reject any gap, overlap, changed entity or switched device.
  Stream<Uint8List> fileChunks(String path, {String? workspace}) async* {
    if (_cached) await _verifyCached();
    const chunk = 4 * _mib;
    int offset = 0;
    int? total;
    String? tag;
    final invalid = RemoteError(
      409,
      _tr('文件已变化或下载不完整，请重试', 'File changed or incomplete. Retry the download.'),
    );
    while (true) {
      _checkBound();
      final response = await _send(
        'GET',
        path,
        workspace: workspace,
        parts: false,
        range: 'bytes=$offset-${offset + chunk - 1}',
      );
      _checkBound();
      if (response.status == 200 && offset == 0) {
        yield response.bytes;
        return;
      }
      final match = RegExp(
        r'^bytes (\d+)-(\d+)/(\d+)$',
      ).firstMatch(response.contentRange ?? '');
      if (response.status != 206 ||
          match == null ||
          int.tryParse(match[1]!) != offset)
        throw invalid;
      final end = int.tryParse(match[2]!);
      final length = int.tryParse(match[3]!);
      if (end == null ||
          length == null ||
          end < offset ||
          end >= length ||
          end - offset + 1 != response.bytes.length ||
          response.bytes.length > chunk ||
          total != null && (total != length || tag != response.etag))
        throw invalid;
      tag = response.etag;
      total = length;
      yield response.bytes;
      offset = end + 1;
      if (offset == total) return;
    }
  }

  Future<Map<String, dynamic>> upload(
    String path,
    String name,
    Uint8List bytes,
    String mime, {
    String? workspace,
    String field = 'file',
    Map<String, String>? fields,
  }) async {
    if (_cached) await _verifyCached();
    _checkBound();
    if (!RegExp(r'^[a-zA-Z0-9.+_-]+/[a-zA-Z0-9.+_-]+$').hasMatch(mime)) {
      mime = 'application/octet-stream';
    }
    _checkSize(bytes.length);
    final random = Random.secure();
    final boundary =
        'Astrion${base64Url.encode(List.generate(24, (_) => random.nextInt(256)))}';
    final body = BytesBuilder(copy: false);
    void add(String s) => body.add(utf8.encode(s));
    String clean(String value) =>
        value.replaceAll(RegExp(r'[\x00-\x1f\x7f"\\/]'), '_');
    fields?.forEach((key, value) {
      add(
        '--$boundary\r\nContent-Disposition: form-data; name="${clean(key)}"\r\n\r\n$value\r\n',
      );
    });
    add(
      '--$boundary\r\nContent-Disposition: form-data; name="${clean(field)}"; filename="${clean(name)}"\r\n'
      'Content-Type: $mime\r\n\r\n',
    );
    body.add(bytes);
    add('\r\n--$boundary--\r\n');
    final reply = await _send(
      'POST',
      path,
      workspace: workspace,
      payload: body.takeBytes(),
      type: 'multipart/form-data; boundary=$boundary',
    );
    _checkBound();
    return reply.json();
  }

  void _checkSize(int size) {
    if (_window != null && size > 16 * _mib) {
      throw RemoteError(
        413,
        _tr('文件和请求内容合计不能超过 16 MB', 'The Relay accepts up to 16 MB per request'),
      );
    }
  }

  void _checkBound() {
    if (!identical(_session.current, this)) {
      throw RemoteError(0, _tr('此设备已断开连接', 'Device disconnected'));
    }
  }

  Future<void> _verifyCached() {
    _checkBound();
    return _verification ??= _session._verifyCached(this).whenComplete(() {
      _verification = null;
    });
  }

  /// Login calls use the same endpoint and private cookie jar as ordinary
  /// requests. There is no automatic replay of a write on network failure.
  Future<_Reply> _send(
    String method,
    String input, {
    String? workspace,
    Uint8List? payload,
    String? type,
    bool parts = true,
    bool videoCover = false,
    String? range,
  }) async {
    final path = _localPath(input);
    final relay = _window != null;
    final writing = method != 'GET' && method != 'HEAD';
    _checkSize(payload?.length ?? 0);
    if (_csrf == null && writing && _foregroundLogin) {
      _checkBound();
      // Restoring an authenticated Host can display cached views immediately
      // after session-status. Fetch a CSRF token only for the first write.
      await (_pendingChallenge ??= _challenge().whenComplete(() {
        _pendingChallenge = null;
      }));
      _checkBound();
    }
    if (_csrf == null &&
        (writing || path == '/logout' || path.startsWith('/logout?'))) {
      throw RemoteError(401, _tr('请重新登录', 'Sign in again'));
    }
    final response = await _transport.send(
      method,
      relay
          ? '/d/$deviceId/.astrion/http?path=${Uri.encodeQueryComponent(path)}'
          : path,
      headers: {
        if (relay) 'X-Astrion-View': '1',
        if (relay) 'X-Astrion-Window': _window,
        if (videoCover)
          'X-Requested-With': 'Astrion-Video-Cover-1'
        else if (relay && parts && method == 'GET' && path.startsWith('/api/'))
          'X-Requested-With': 'Astrion-Parts-1',
        if (workspace != null && workspace.isNotEmpty)
          'X-Astrion-Workspace-Id': workspace,
        if (range != null) 'Range': range,
        if (type != null) 'Content-Type': type,
        if (writing) 'X-CSRF-Token': _csrf!,
      },
      payload: payload,
    );
    final error = response.failure;
    if (relay && !response.forwarded) {
      if (response.status == 401 || response.status == 403) {
        _session._expired(this);
        throw RemoteError(
          response.status,
          _tr('设备授权已失效，请重新连接', 'Device access expired. Reconnect to continue.'),
        );
      }
      throw error ??
          RemoteError(502, _tr('电脑暂时无法响应', 'Computer is unavailable'));
    }
    if (error != null) {
      if (error.status == 401 ||
          error.status == 403 && error.message == 'CSRF validation failed') {
        _session._expired(this);
      }
      throw error;
    }
    return response;
  }

  /// Fetch this snapshot's exact byte ranges. Missing or expired chunks never
  /// cause a second execution of the underlying request.
  Future<_Reply> _parts(_Reply reply) async {
    final manifest = await reply.json();
    final key = manifest['key'], size = manifest['size'];
    const part = 4 * _mib;
    final bad = RemoteError(502, _tr('对话分块数据无效', 'Invalid conversation chunk'));
    if (key is! String ||
        !RegExp(r'^[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$').hasMatch(key) ||
        size is! int ||
        size <= 0 ||
        size > 256 * _mib ||
        manifest['part'] != part ||
        manifest['mime'] != _jsonType) {
      throw bad;
    }
    final path = '/api/remote-response/$key/';
    try {
      final result = Uint8List(size);
      for (int offset = 0; offset < size; offset += part) {
        _checkBound();
        final response = await _send('GET', '$path$offset', parts: false);
        final end = min(size, offset + part);
        if (response.mime != 'application/octet-stream' ||
            response.bytes.length != end - offset) {
          throw bad;
        }
        result.setRange(offset, end, response.bytes);
      }
      return _Reply(200, _jsonType, true, result);
    } catch (_) {
      unawaited(_cancelParts(path));
      rethrow;
    }
  }

  Future<void> _cancelParts(String path) async {
    try {
      await _send('GET', '${path}cancel', parts: false);
    } catch (_) {
      /* Server evicts abandoned snapshots after 45 seconds. */
    }
  }

  Future<void> _challenge() async {
    final token = (await (await _send(
      'GET',
      '/api/csrf-token',
    )).json())['token'];
    if (token is! String || token.isEmpty) {
      throw RemoteError(502, _tr('登录凭证无效', 'Invalid sign-in challenge'));
    }
    _csrf = token;
  }

  Future<bool> _ready() async {
    final status = await (await _send('GET', '/api/session-status')).json();
    if (status['logged_in'] == true) {
      _foregroundLogin = true;
      return true;
    }
    final mode = await (await _send('GET', '/api/host-mode-enabled')).json();
    if (mode['config_valid'] != true || mode['enabled'] != true) {
      throw RemoteError(
        503,
        _tr('电脑的登录设置不可用', 'Host login configuration is unavailable'),
      );
    }
    if (mode['password_required'] != false) return false;
    await _authenticate(null);
    return true;
  }

  Future<void> _authenticate(String? password) async {
    await _challenge();
    final reply = await _send(
      'POST',
      '/host-login',
      type: _jsonType,
      payload: utf8.encode(
        jsonEncode({if (password != null) 'password': password}),
      ),
    );
    final value = await reply.json();
    if (value['success'] != true) {
      throw RemoteError(401, _tr('登录失败', 'Sign-in failed'));
    }
    // Host rotates both the challenge cookie and the CSRF token.
    await _challenge();
  }
}
