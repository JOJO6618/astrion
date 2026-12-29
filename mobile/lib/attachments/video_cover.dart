import 'dart:convert';
import 'package:flutter/services.dart';
import '../data/attachment_downloads.dart';
import '../data/conversations.dart';

typedef VideoPoster = ({Uint8List jpeg, int seconds});

// The selection, outgoing bubble and receipt share the same byte identity.
// No strong reference to the original video is retained by this cache.
final _local = Expando<Future<VideoPoster?>>();
final _remote = Expando<Map<(String?, String), Future<VideoPoster?>>>();
const _channel = MethodChannel('com.cyjai.astrion.mobile/video-cover');

void useGalleryCover(Uint8List bytes, Uint8List jpeg, int seconds) {
  _local[bytes] = Future.value((jpeg: jpeg, seconds: seconds));
}

Future<VideoPoster?> localCover(Uint8List bytes, String name) =>
    _local[bytes] ??= _extract(bytes, name);

Future<VideoPoster?> _extract(Uint8List bytes, String name) async {
  VideoPoster? result;
  try {
    await AttachmentDownloads().use(
      identity: 'preview',
      name: name,
      chunks: Stream.value(bytes),
      current: () => true,
      open: (file) async {
        final data = await _channel.invokeMapMethod<String, dynamic>(
          'read',
          file.path,
        );
        if (data != null) {
          result = (
            jpeg: data['jpeg'] as Uint8List,
            seconds: (data['seconds'] as num).round(),
          );
        }
      },
    );
  } catch (_) {
    // Unsupported containers still have the play action.
  }
  return result;
}

Future<VideoPoster?> remoteCover(Conversations c, ChatFile file) {
  final cache = _remote[c.modelOwner] ??= {};
  final key = (file.workspaceId, file.url!);
  if (cache.length >= 24 && !cache.containsKey(key)) {
    cache.remove(cache.keys.first);
  }
  return cache.putIfAbsent(key, () async {
    try {
      final data = await c.remote.videoCover(key.$2, workspace: key.$1);
      return (
        jpeg: base64Decode(data['jpeg'] as String),
        seconds: (data['seconds'] as num).round(),
      );
    } catch (_) {
      cache.remove(key);
      return null;
    }
  });
}
