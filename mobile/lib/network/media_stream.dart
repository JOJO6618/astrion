import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'remote.dart';

typedef ReadMedia = Future<MediaSlice> Function(int start, int end);

/// A single fixed asset for AVPlayer/ExoPlayer. Native clients cannot use the
/// authenticated Relay transport themselves. Never accept an upstream URL here.
class MediaStreamSource {
  MediaStreamSource._(this._server, this._read, this._current, this._mime);
  final HttpServer _server;
  final ReadMedia _read;
  final bool Function() _current;
  final String _mime;
  static final _random = Random.secure();
  final _key = base64Url.encode(List.generate(24, (_) => _random.nextInt(256)));
  bool _closed = false;
  int? _size;
  String? _tag;
  static const chunk = 512 * 1024;
  Uri get uri => Uri.http('127.0.0.1:${_server.port}', '/$_key');

  static Future<MediaStreamSource> open(
    ReadMedia read,
    bool Function() current,
    String mime,
  ) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final source = MediaStreamSource._(server, read, current, mime);
    server.listen(source._handle, onError: (_) => source.close());
    return source;
  }

  Future<MediaSlice> _part(int start, int end) async {
    if (_closed || !_current()) throw const FormatException('Expired media');
    final part = await _read(start, end);
    if (_closed ||
        !_current() ||
        part.bytes.isEmpty ||
        start + part.bytes.length > min(end + 1, part.total) ||
        (_size != null && (_size != part.total || _tag != part.etag))) {
      throw const FormatException('Media changed');
    }
    _size = part.total;
    _tag = part.etag;
    return part;
  }

  Future<void> _handle(HttpRequest request) async {
    final response = request.response;
    try {
      if (_closed ||
          !_current() ||
          request.uri.path != '/$_key' ||
          request.uri.hasQuery ||
          request.headers.host != '127.0.0.1' ||
          !{'GET', 'HEAD'}.contains(request.method)) {
        response.statusCode = 404;
        return;
      }
      final raw = request.headers.value(HttpHeaders.rangeHeader);
      final range = RegExp(r'^bytes=(\d*)-(\d*)$').firstMatch(raw ?? '');
      if (raw != null &&
          (range == null || range[1]!.isEmpty && range[2]!.isEmpty)) {
        response.statusCode = 416;
        return;
      }
      final suffix = range != null && range[1]!.isEmpty;
      final last = int.tryParse(range?[2] ?? '');
      if (suffix && _size == null) await _part(0, 0);
      var offset = suffix
          ? max(0, _size! - (last ?? 0))
          : int.parse(range?[1] ?? '0');
      final limit = suffix ? null : last;
      if ((_size != null && offset >= _size!) ||
          (limit != null && offset > limit)) {
        response.statusCode = 416;
        if (_size != null) {
          response.headers.set('Content-Range', 'bytes */$_size');
        }
        return;
      }
      final firstEnd = request.method == 'HEAD' ? offset : offset + chunk - 1;
      final ceiling = _size == null ? firstEnd : min(firstEnd, _size! - 1);
      var part = await _part(offset, min(ceiling, limit ?? ceiling));
      final end = min(part.total - 1, limit ?? part.total - 1);
      response.headers.set('Accept-Ranges', 'bytes');
      response.headers.set('Cache-Control', 'no-store');
      response.headers.set('X-Content-Type-Options', 'nosniff');
      final mime = part.mime ?? _mime;
      if (!mime.startsWith('video/') && !mime.startsWith('audio/')) {
        response.statusCode = 415;
        return;
      }
      response.headers.contentType = ContentType.parse(mime);
      if (range != null) {
        response.statusCode = 206;
        response.headers.set(
          'Content-Range',
          'bytes $offset-$end/${part.total}',
        );
      }
      response.contentLength = end - offset + 1;
      if (request.method == 'HEAD') return;
      while (!_closed && _current()) {
        response.add(part.bytes);
        await response.flush();
        offset += part.bytes.length;
        if (offset > end) break;
        part = await _part(offset, min(end, offset + chunk - 1));
      }
    } catch (_) {
      try {
        response.statusCode = 502;
      } catch (_) {
        /* Player sought elsewhere. */
      }
    } finally {
      try {
        await response.close();
      } catch (_) {
        /* Canceled seek. */
      }
    }
  }

  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _server.close(force: true);
  }
}
