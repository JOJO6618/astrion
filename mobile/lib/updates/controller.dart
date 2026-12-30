import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

final updates = RemoteUpdates();

class Release {
  Release(Map<String, dynamic> item)
    : code = item['code'] as int,
      version = item['version'] as String,
      date = item['date'] as String,
      zh = item['zh'] as String,
      en = item['en'] as String,
      size = item['size'] as int? ?? 0;
  final int code, size;
  final String version, date, zh, en;
}

/// The activity owns installation and the service owns the download. This
/// session projects their state regardless of which Relay account is open.
class RemoteUpdates extends ChangeNotifier with WidgetsBindingObserver {
  static const channel = MethodChannel('astrion/remote_updates');
  static const interval = Duration(hours: 6);
  bool get supported => Platform.isAndroid;
  String version = '', phase = 'idle';
  int code = 0, percent = 0, ignored = -1;
  List<Release> history = const [];
  Release? get available =>
      history.isNotEmpty && history.first.code > code ? history.first : null;
  bool busy = false, checking = false, offline = false, operationError = false;
  bool hidden = false, viewing = false;
  bool get banner =>
      available != null &&
      !viewing &&
      !hidden &&
      (phase != 'available' || ignored != available!.code);
  bool get active =>
      const {'downloading', 'checking', 'installing'}.contains(phase);
  bool _visible = true, _started = false;
  Timer? _next, _poll;
  DateTime? _last;
  int _request = 0;

  Future<void> start() async {
    if (!supported || _started) return;
    _started = true;
    WidgetsBinding.instance.addObserver(this);
    await _read('state');
    await check();
  }

  void stop() {
    _started = false;
    _request++;
    WidgetsBinding.instance.removeObserver(this);
    _next?.cancel();
    _poll?.cancel();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _visible = state == AppLifecycleState.resumed;
    _next?.cancel();
    _poll?.cancel();
    if (_visible) {
      unawaited(_read('state'));
      _schedule();
    }
  }

  void _schedule() {
    _next?.cancel();
    if (!_started || !_visible) return;
    final remaining = (_last ?? DateTime.now())
        .add(interval)
        .difference(DateTime.now());
    _next = Timer(remaining.isNegative ? Duration.zero : remaining, check);
  }

  Future<void> check() async {
    if (checking || !_started) return;
    checking = true;
    _last = DateTime.now();
    notifyListeners();
    try {
      final data = await channel.invokeMapMethod<String, dynamic>('check');
      if (!_started) return;
      offline = false;
      if (data != null && !busy) _apply(data);
    } on PlatformException {
      offline = true;
    } finally {
      checking = false;
      _schedule();
      if (_started) notifyListeners();
    }
  }

  void _apply(Map<String, dynamic> data) {
    final old = available?.code;
    final previous = phase;
    version = data['version'];
    code = data['code'];
    ignored = data['ignored'];
    phase = data['phase'];
    if (data['installError'] == true) operationError = true;
    if (data['json'] != null) {
      final records = jsonDecode(data['json'])['releases'] as List;
      history = records.cast<Map<String, dynamic>>().map(Release.new).toList();
    }
    final size = available?.size ?? 0;
    percent = size == 0
        ? 0
        : ((data['bytes'] as int) * 100 ~/ size).clamp(0, 100);
    if (old != available?.code ||
        (previous != phase && (phase == 'ready' || phase == 'failed'))) {
      hidden = false;
    }
    _poll?.cancel();
    if (active && _visible && _started) {
      _poll = Timer(const Duration(milliseconds: 300), () => _read('state'));
    }
    notifyListeners();
  }

  Future<void> _read(String method, [int? target]) async {
    final id = ++_request;
    try {
      final data = await channel.invokeMapMethod<String, dynamic>(method, {
        'code': target,
      });
      if (id == _request && _started && data != null) _apply(data);
    } on PlatformException {
      if (id == _request && _started) {
        operationError = true;
        notifyListeners();
      }
    }
  }

  void showDetails(bool value) {
    viewing = value;
    notifyListeners();
  }

  Future<void> action(String name, {int? target}) async {
    if (busy ||
        available == null ||
        (target != null && available!.code != target)) {
      return;
    }
    busy = true;
    operationError = false;
    hidden = name == 'ignore' || name == 'cancel';
    _poll?.cancel();
    try {
      await _read(name, available!.code);
    } finally {
      busy = false;
      notifyListeners();
    }
  }

  void dismiss() {
    if (phase == 'available') {
      unawaited(action('ignore'));
    } else {
      hidden = true;
      operationError = false;
      notifyListeners();
    }
  }
}
