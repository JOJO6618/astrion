import 'dart:convert';

// Only decode protocol envelopes. File contents, terminal output and patches
// are literal text even when they happen to be valid JSON.
final _serialized = RegExp(r'^\[?\s*\{\s*"[^"]+"\s*:');
final _credentials = RegExp(
  r'''((?:^|\b|_)(?:authorization|(?:set[-_])?cookie|(?:x[-_])?api[-_]?key|access[-_]?token|refresh[-_]?token|auth[-_]?token|token|client[-_]?secret|secret|password|passwd|signature|x-amz-signature)\b["']?\s*(?:[:=]\s*|\s+)(?:(?:basic|bearer)\s+)?)(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\s&"',;]+)''',
  caseSensitive: false,
);
final _bearer = RegExp(r'\bBearer\s+[\w.\-~+/=]+', caseSensitive: false);
final _urlPassword = RegExp(r'(?<=://)[^/\s@:]+:[^/\s@]+@');
final _dataUrl = RegExp(
  r'data:[\w.+/-]*;base64,[a-z0-9+/=_-]+',
  caseSensitive: false,
);
final _cookie = RegExp(
  r'\b(?:set-cookie|cookie)\s*:\s*[^\r\n]+',
  caseSensitive: false,
);

String redactToolText(String value) => value
    .replaceAll(_cookie, '•••')
    .replaceAllMapped(_credentials, (m) {
      final prefix = m[1]!;
      final start = m[0]![prefix.length];
      final quote = start == '"' || start == "'" ? start : '';
      return '$prefix$quote•••$quote';
    })
    .replaceAll(_bearer, '•••')
    .replaceAll(_urlPassword, '')
    .replaceAll(_dataUrl, '•••');

String toolCaptionText(String value) {
  final start = value.trimLeft();
  if (start.toLowerCase().startsWith('data:') || _serialized.hasMatch(start)) {
    return '';
  }
  return redactToolText(value);
}

Object? toolValue(Object? value) {
  if (value is! String) return value;
  final trimmed = value.trimLeft();
  if (!trimmed.startsWith('{') && !trimmed.startsWith('[')) return value;
  try {
    return jsonDecode(trimmed);
  } on FormatException {
    if (_serialized.hasMatch(trimmed)) return const <String, dynamic>{};
    return value;
  }
}

final _privateKey = RegExp(
  r'authorization|cookie|credential|password|passwd|passphrase|secret|token|api[_-]?key|private[_-]?key|signature|session[_-]?id|bearer|auth[_-]?key|access[_-]?key|(^|[_-])auth($|[_-])|密码|口令|密钥|令牌',
  caseSensitive: false,
);
final _internal = RegExp(
  r'^(_.*|args|arguments|request|headers|request[_-]?headers|response[_-]?headers|metadata|raw|raw_result|transport|media_refs?|media_id|images?|videos?|audio|blob|binary|base64|.*_base64|data_url|schema|inputSchema|outputSchema|parameters|remote_source|task_id|conversation_id|binding|cursor|next_cursor|original_file|new_file|key|internal|private)$',
  caseSensitive: false,
);

bool privateToolKey(String key) => _privateKey.hasMatch(key);

/// Keep business fields only. The same filtered value is used for display and
/// copying. Nested text envelopes may contain metadata of their own.
Object? publicToolValue(Object? value, [int depth = 0]) {
  if (depth > 16 || value == null) return null;
  if (value is Map) {
    if (const {
      'image',
      'image_url',
      'audio',
      'video',
      'input_image',
      'resource',
    }.contains(value['type'])) {
      return null;
    }
    final out = <String, dynamic>{};
    final sensitive = [
      'name',
      'key',
      'label',
      'element',
      'target',
      'type',
      'field',
    ].any((key) => privateToolKey('${value[key] ?? ''}'));
    for (final entry in value.entries) {
      final key = entry.key.toString();
      if (_internal.hasMatch(key) ||
          privateToolKey(key) ||
          (sensitive &&
              const {
                'value',
                'text',
                'content',
                'input',
                'data',
              }.contains(key))) {
        continue;
      }
      final v = publicToolValue(entry.value, depth + 1);
      if (v != null) out[redactToolText(key)] = v;
    }
    return out.isEmpty ? null : out;
  }
  if (value is List) {
    final out = value
        .map((v) => publicToolValue(v, depth + 1))
        .whereType<Object>()
        .toList();
    return out.isEmpty ? null : out;
  }
  if (value is String) {
    if (value.trimLeft().toLowerCase().startsWith('data:')) return null;
    final decoded = toolValue(value);
    if (decoded is! String) return publicToolValue(decoded, depth + 1);
    return redactToolText(value);
  }
  return value is num || value is bool ? value : null;
}
