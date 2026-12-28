import 'dart:async';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../connect/session_store.dart';
import '../data/entities.dart';
import '../data/pending_activity.dart';
import '../network/remote.dart';
import 'activity.dart';

const _channel = MethodChannel('com.cyjai.astrion.mobile/alerts');
const _worker = MethodChannel('com.cyjai.astrion.mobile/alerts.worker');

/// The foreground UI handles visible events. Only a native background job
/// publishes system notifications, using the last visible activity as a seed.
class Alerts with WidgetsBindingObserver {
  Remote? _remote;
  void Function(ThreadInfo)? _open;
  List<TaskInfo>? _latest;
  bool _enabled = false;
  Timer? _coalescer;
  String? _last;
  String? _pending;
  static Alerts? _owner;

  Future<bool> start(Remote remote, void Function(ThreadInfo) open) async {
    _remote = remote;
    _open = open;
    _owner = this;
    WidgetsBinding.instance.addObserver(this);
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'tap' && _owner == this) {
        _pending = call.arguments as String?;
        _handleTap();
      }
    });
    Map<String, dynamic>? result;
    try {
      result = await _channel.invokeMapMethod<String, dynamic>('start', {
        'scope': remote.scope,
      });
    } on MissingPluginException {
      return false;
    } on PlatformException {
      return false;
    }
    if (_owner != this) return false;
    _enabled = result?['enabled'] == true;
    _pending ??= result?['route'] as String?;
    _handleTap();
    _flush();
    return _enabled;
  }

  Future<bool> enable(bool enabled) async {
    final scope = _remote?.scope;
    if (scope == null || _owner != this) return false;
    bool? granted;
    try {
      granted = await _channel.invokeMethod<bool>('enable', {
        'scope': scope,
        'enabled': enabled,
      });
    } on MissingPluginException {
      granted = false;
    } on PlatformException {
      granted = false;
    }
    if (_owner != this) return false;
    _enabled = granted == true;
    _last = null;
    _flush();
    return _enabled;
  }

  void update(List<TaskInfo> tasks) {
    if (_owner != this || identical(tasks, _latest)) return;
    _latest = tasks;
    _handleTap();
    _coalescer?.cancel();
    _coalescer = Timer(const Duration(milliseconds: 180), _flush);
  }

  void _handleTap() {
    if (_pending == null || _remote == null || !_enabled || _owner != this) {
      return;
    }
    final scope = _remote!.scope;
    final target = _pending!;
    final match = _latest
        ?.where((t) => alertRoute(scope, t.thread) == target)
        .firstOrNull;
    if (match == null) return;
    _pending = null;
    scheduleMicrotask(() {
      if (_owner == this && _enabled) _open?.call(match.thread);
    });
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.inactive ||
        state == AppLifecycleState.paused) {
      _flush();
    }
  }

  Future<void> _flush() async {
    final scope = _remote?.scope;
    final tasks = _latest;
    // A cold controller exposes an empty placeholder until its first fetch.
    if (scope == null ||
        tasks == null ||
        tasks.isEmpty ||
        !_enabled ||
        _owner != this) {
      return;
    }
    final next = scanActivity(scope, tasks).checkpoint;
    if (_last == next) return;
    _last = next;
    try {
      await _channel.invokeMethod<void>('baseline', {
        'scope': scope,
        'value': next,
      });
    } catch (_) {
      if (_last == next) _last = null;
    }
  }

  void dispose() {
    _coalescer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    if (_owner == this) {
      _owner = null;
      _channel.setMethodCallHandler(null);
    }
    _remote = null;
    _open = null;
  }
}

/// Runs on a separate native engine with no application UI or login flow.
@pragma('vm:entry-point')
Future<void> pollAlerts() async {
  WidgetsFlutterBinding.ensureInitialized();
  RemoteSession? session;
  var success = false;
  try {
    final config = await _worker.invokeMapMethod<String, dynamic>('begin');
    if (config == null) return;
    final started = Stopwatch()..start();
    session = await restoreSession();
    final remote = session?.current;
    if (remote == null || remote.scope != config['scope']) return;
    final zh =
        WidgetsBinding.instance.platformDispatcher.locale.languageCode == 'zh';
    var previous = config['value'] as String?;
    while (true) {
      final payload = await remote.get('/api/conversation-tabs/activity');
      if (payload['success'] != true || payload['data'] is! List) break;
      final tasks = await taskActivity(
        remote,
        payload['data'],
        current: () => started.elapsed.inSeconds < 15,
      );
      if (tasks.length != (payload['data'] as List).length ||
          tasks.any((t) => t.id.isEmpty || t.conversationId.isEmpty)) {
        break;
      }
      final scan = scanActivity(remote.scope, tasks, previous: previous);
      final keep = await _worker.invokeMethod<bool>('publish', {
        'scope': remote.scope,
        'value': scan.checkpoint,
        'notices': [
          for (final notice in scan.notices)
            {'id': notice.id, 'route': notice.route, 'body': notice.body(zh)},
        ],
      });
      if (keep != true) break;
      previous = scan.checkpoint;
      success = true;
      if (started.elapsed.inSeconds >= 15 ||
          (!scan.confirming && !scan.running)) {
        break;
      }
      await Future<void>.delayed(
        Duration(milliseconds: scan.confirming ? 1200 : 3200),
      );
    }
  } catch (_) {
    // Offline, expired or locked device. Never turn a missing poll into idle.
  } finally {
    session?.dispose();
    await _worker.invokeMethod<void>('finish', success);
  }
}
