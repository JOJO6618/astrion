import 'dart:typed_data';

import 'wire.dart';

/// Only the server's public, ordered messages are eligible for reuse. A
/// history fingerprint does not describe task state or authorize operations.
class HistoryRows {
  const HistoryRows(this.messages, this.version, [this.hashes]);
  final List<Row> messages;
  final String? version;
  final List<String>? hashes;

  static final _valid = RegExp(r'^[A-Za-z0-9_-]{43}$');
  String get query => version == null || hashes == null
      ? 'v2'
      : 'v2.$version.${messages.length}';

  static List<String> _hashes(Object? raw, int length) {
    if (raw is! List ||
        raw.length != length ||
        raw.any((h) => h is! String || !_valid.hasMatch(h))) {
      throw const InvalidDelta();
    }
    return raw.cast<String>();
  }

  static HistoryRows stored(Row value) {
    final token = optional(value['version']);
    if (token != null && !_valid.hasMatch(token)) throw const InvalidDelta();
    final messages = _rows(value['messages']);
    final hashes = value['hashes'] == null
        ? null
        : _hashes(value['hashes'], messages.length);
    return HistoryRows(messages, token, hashes);
  }

  static List<Row> _rows(Object? raw) {
    if (raw is! List || raw.any((m) => m is! Row)) throw const InvalidDelta();
    return raw.cast<Row>();
  }

  static HistoryRows merge(Row view, Row doc, HistoryRows? prior) {
    final changed = _rows(doc['messages']);
    // Older Hosts have no revision. Reuse a row only after checking its entire
    // payload, including edits, tool results and metadata, never just its id.
    if (!view.containsKey('mobile_history')) {
      if (prior == null || prior.version != null) {
        return HistoryRows(changed, null);
      }
      final old = prior.messages;
      var identicalOrder = changed.length == old.length;
      final merged = <Row>[];
      for (final (i, message) in changed.indexed) {
        if (i < old.length && sameWire(old[i], message)) {
          merged.add(old[i]);
        } else {
          identicalOrder = false;
          merged.add(message);
        }
      }
      return identicalOrder ? prior : HistoryRows(merged, null);
    }
    final meta = row(view['mobile_history']);
    final token = str(meta['version']);
    final count = meta['count'];
    if (!_valid.hasMatch(token) || count is! int || count < 0) {
      throw const InvalidDelta();
    }
    final added = _hashes(meta['hashes'], changed.length);
    if (!meta.containsKey('base')) {
      if (count != changed.length) throw const InvalidDelta();
      return HistoryRows(changed, token, added);
    }
    if (prior == null ||
        prior.hashes == null ||
        prior.version == null ||
        prior.version != meta['base'] ||
        meta['runs'] is! List ||
        count > prior.messages.length + changed.length) {
      throw const InvalidDelta();
    }
    final runs = meta['runs'] as List;
    if (token == prior.version &&
        changed.isEmpty &&
        count == prior.messages.length &&
        (count == 0 && runs.isEmpty ||
            runs.length == 1 &&
                runs.first is List &&
                (runs.first as List).length == 2 &&
                runs.first[0] == 0 &&
                runs.first[1] == count)) {
      return prior;
    }
    final seen = Uint8List(prior.messages.length);
    final result = <Row>[];
    final hashes = <String>[];
    int read = 0;
    for (final run in runs) {
      if (run is! List || run.length != 2) throw const InvalidDelta();
      final start = run[0], length = run[1];
      if (start is! int ||
          length is! int ||
          start < -1 ||
          length < 1 ||
          length > count - result.length)
        throw const InvalidDelta();
      if (start == -1) {
        if (length > changed.length - read) throw const InvalidDelta();
        result.addAll(changed.getRange(read, read + length));
        hashes.addAll(added.getRange(read, read + length));
        read += length;
      } else {
        if (length > prior.messages.length - start) throw const InvalidDelta();
        for (int i = start; i < start + length; i++) {
          if (seen[i] != 0) throw const InvalidDelta();
          seen[i] = 1;
          result.add(prior.messages[i]);
          hashes.add(prior.hashes![i]);
        }
      }
    }
    if (read != changed.length || result.length != count)
      throw const InvalidDelta();
    return HistoryRows(result, token, hashes);
  }

  /// An evicted Host index does not invalidate the user's local history. Match
  /// the new order by server-provided fingerprints, then request just the gaps.
  static Future<Row> recover(
    Row view,
    HistoryRows? prior, {
    required bool chat,
    required Future<Row> Function(String) fetch,
  }) async {
    final meta = row(view['mobile_history']);
    final token = str(meta['version']);
    final count = meta['count'];
    if (prior == null ||
        prior.hashes == null ||
        prior.version != meta['base'] ||
        !_valid.hasMatch(token) ||
        count is! int ||
        count < 0) {
      throw const InvalidDelta();
    }
    final wanted = _hashes(meta['recover'], count);
    final available = <String, List<int>>{};
    for (var i = prior.messages.length - 1; i >= 0; i--) {
      (available[prior.hashes![i]] ??= []).add(i);
    }
    final rebuilt = List<Row?>.filled(count, null);
    final gaps = <int>[];
    for (var i = 0; i < count; i++) {
      final old = available[wanted[i]];
      if (old == null || old.isEmpty) {
        gaps.add(i);
      } else {
        rebuilt[i] = prior.messages[old.removeLast()];
      }
    }
    // Keep each GET small even when a long history contains scattered edits.
    var latest = view;
    var cursor = 0;
    while (cursor < gaps.length) {
      final begin = cursor;
      final spec = StringBuffer();
      while (cursor < gaps.length && spec.length < 1400) {
        final from = cursor++;
        while (cursor < gaps.length && gaps[cursor] == gaps[cursor - 1] + 1) {
          cursor++;
        }
        if (spec.isNotEmpty) spec.write('_');
        spec.write('${gaps[from]}-${cursor - from}');
      }
      final range = spec.toString();
      latest = await fetch('v2.$token.get.$range');
      final reply = row(latest['mobile_history']);
      if (reply['retry'] == true) throw const HistoryChanged();
      if (reply['version'] != token ||
          reply['count'] != count ||
          reply['selected'] != range) {
        throw const InvalidDelta();
      }
      final doc = chat ? row(latest['document']) : latest;
      final incoming = _rows(doc['messages']);
      if (incoming.length != cursor - begin) throw const InvalidDelta();
      for (var i = begin; i < cursor; i++) {
        rebuilt[gaps[i]] = incoming[i - begin];
      }
    }
    final messages = rebuilt.cast<Row>();
    return {
      ...latest,
      if (chat)
        'document': {...row(latest['document']), 'messages': messages}
      else
        'messages': messages,
      'mobile_history': {'version': token, 'count': count, 'hashes': wanted},
    };
  }
}

class HistoryChanged implements Exception {
  const HistoryChanged();
}

class InvalidDelta implements Exception {
  const InvalidDelta();
}
