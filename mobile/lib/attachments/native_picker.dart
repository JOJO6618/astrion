import 'dart:async';

import 'package:cross_file/cross_file.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../data/entities.dart';
import '../ui/style.dart';
import 'controls.dart';
import 'flight.dart';
import 'media.dart';
import 'video_cover.dart';

/// One transaction per home. The host invalidates it when the visible
/// conversation changes, including while Photos is downloading an original.
class NativeAttachmentPicker {
  static const _presenter = MethodChannel(
    'com.cyjai.astrion.mobile/attachments',
  );
  static int _sequence = 0;
  _Transaction? _current;

  void cancel() {
    final active = _current;
    _current = null;
    active?.cancel();
  }

  Future<List<PickedFile>> pick(
    BuildContext context, {
    required AttachmentPolicy policy,
    required Rect anchor,
    Rect? Function()? currentAnchor,
    ValueChanged<AttachmentFlight>? onFlight,
  }) {
    if (_current != null) return Future.value(const []);
    final id = '${DateTime.now().microsecondsSinceEpoch}-${++_sequence}';
    final transaction = _Transaction(context, policy, id, onFlight);
    _current = transaction;
    unawaited(
      transaction.open(anchor, currentAnchor).whenComplete(() {
        if (identical(_current, transaction)) _current = null;
      }),
    );
    return transaction.selection.future;
  }
}

List<double> _rect(Rect r) => [r.left, r.top, r.width, r.height];

class _Transaction {
  _Transaction(this.context, this.policy, this.id, this.onFlight)
    : channel = MethodChannel('${NativeAttachmentPicker._presenter.name}/$id');

  final BuildContext context;
  final AttachmentPolicy policy;
  final String id;
  final MethodChannel channel;
  final ValueChanged<AttachmentFlight>? onFlight;
  final selection = Completer<List<PickedFile>>();
  final _landed = Completer<void>();
  List<PickedFile> _prepared = const [];
  int? _ticket;
  bool _disposed = false;
  bool get _live => !_disposed && context.mounted;

  void _end() {
    if (_disposed) return;
    _disposed = true;
    channel.setMethodCallHandler(null);
    if (!selection.isCompleted) selection.complete(const []);
    if (!_landed.isCompleted) _landed.complete();
  }

  void cancel() {
    if (!_disposed) unawaited(_notify('cancel'));
    _end();
  }

  Future<void> _notify(String method, [Object? arguments]) async {
    try {
      await channel.invokeMethod<void>(method, arguments);
    } on MissingPluginException {
      // A layout callback can finish just after the native controller closed.
    } on PlatformException {
      if (_live && method == 'targets') cancel();
    }
  }

  Future<void> open(Rect anchor, Rect? Function()? currentAnchor) async {
    channel.setMethodCallHandler(_handle);
    var last = anchor;
    void trackAnchor(Duration _) {
      if (!_live || selection.isCompleted) return;
      final frame = currentAnchor?.call();
      if (frame != null && frame.isFinite && !frame.isEmpty && frame != last) {
        last = frame;
        unawaited(_notify('anchor', _rect(frame)));
      }
      WidgetsBinding.instance.addPostFrameCallback(trackAnchor);
    }

    if (currentAnchor != null) {
      WidgetsBinding.instance.addPostFrameCallback(trackAnchor);
    }
    try {
      await NativeAttachmentPicker._presenter.invokeMethod<void>('open', {
        'id': id,
        'anchor': _rect(anchor),
        'limit': policy.remaining ?? 0,
        'imagesOnly': policy.imagesOnly,
        'zh': context.zh,
        'dark': context.dark,
        'still': context.still,
        'haptics': context.vibrates,
      });
    } on Object {
      if (!_disposed && context.mounted && !selection.isCompleted) {
        hint(context, context.tr('无法打开附件菜单', 'Couldn’t open attachments'));
      }
    } finally {
      _end();
    }
  }

  Future<Object?> _handle(MethodCall call) async {
    if (!_live) return false;
    switch (call.method) {
      case 'unfocus':
        FocusManager.instance.primaryFocus?.unfocus();
        return null;
      case 'check':
        final data = call.arguments as Map;
        final images = data['images'] as int;
        final videos = data['videos'] as int;
        final limit = policy.remaining;
        if (limit == null) return '';
        if (images + videos > limit) {
          return context.issue(PickIssue.count, policy);
        }
        if (videos + policy.existing.where((file) => file.video).length > 1) {
          return context.issue(PickIssue.videoCount, policy);
        }
        return '';
      case 'prepare':
        if (selection.isCompleted) return false;
        final data = call.arguments as Map;
        final ticket = data['ticket'] as int;
        _ticket = ticket;
        _prepared = const [];
        bool current() => _live && ticket == _ticket && !selection.isCompleted;
        try {
          final entries = (data['files'] as List).cast<Map>();
          final files = await policy.readSelection([
            for (final entry in entries) XFile(entry['path'] as String),
          ], current);
          if (!current()) return false;
          if (files.isEmpty || files.length != entries.length) {
            throw PickIssue.unreadable;
          }
          for (final (i, file) in files.indexed) {
            if (!file.video) continue;
            final cover = entries[i]['cover'];
            final duration = entries[i]['seconds'];
            if (cover is Uint8List && duration is int) {
              useGalleryCover(file.bytes, cover, duration);
            } else {
              unawaited(localCover(file.bytes, file.name));
            }
          }
          _prepared = files;
          return '';
        } catch (error) {
          if (!context.mounted || !current()) return false;
          return context.issue(error, policy);
        }
      case 'commit':
        final message = call.arguments as Map;
        if (selection.isCompleted ||
            _prepared.isEmpty ||
            message['ticket'] != _ticket) {
          return false;
        }
        final animate = message['animate'] == true && onFlight != null;
        if (animate) {
          final flight = AttachmentFlight.native(_prepared, _landed.future);
          onFlight!(flight);
          _trackTargets(flight);
        }
        selection.complete(_prepared);
        return animate;
      case 'landed':
        if (!_landed.isCompleted) _landed.complete();
        // Let the composer reveal its real thumbnails before UIKit is removed.
        await WidgetsBinding.instance.endOfFrame;
        return null;
      default:
        throw MissingPluginException(call.method);
    }
  }

  void _trackTargets(AttachmentFlight flight) {
    void send(Duration _) {
      if (!_live || _landed.isCompleted) return;
      final stripKey = flight.strip;
      final strip = stripKey == null ? null : bounds(stripKey);
      final targets = <Map<String, Object?>>[];
      for (final file in _prepared) {
        final key = flight.target(file);
        final target = key == null ? null : bounds(key);
        targets.add({
          if (target != null) 'rect': _rect(target),
          if (strip != null) 'strip': _rect(strip),
          'lift': flight.keyboardLift + flight.composerGrowth,
          if (flight.keyboardTop.isFinite) 'bottom': flight.keyboardTop,
          'keyboard': flight.hasKeyboard,
        });
      }
      if (targets.any((target) => target.containsKey('rect'))) {
        unawaited(_notify('targets', targets));
      }
      WidgetsBinding.instance.addPostFrameCallback(send);
    }

    WidgetsBinding.instance.addPostFrameCallback(send);
  }
}
