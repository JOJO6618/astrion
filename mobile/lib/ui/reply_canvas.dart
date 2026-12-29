import 'dart:async';
import 'dart:convert';
import 'dart:io' show Platform;
import 'dart:math' as math;

import 'package:flutter/cupertino.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../data/reply_markup.dart';
import 'ios_surface.dart' show MaterialCapture;
import 'reading_layout.dart';
import 'style.dart';

const _viewType = 'com.cyjai.astrion.mobile/reader';
final _shell = Future.wait(
  [
    'frame.html',
    'style.css',
    'app.js',
  ].map((path) => rootBundle.loadString('assets/reader/$path')),
);

Widget _platform(
  Map<String, Object> args,
  PlatformViewCreatedCallback created, {
  bool capture = false,
}) {
  final gestures = <Factory<OneSequenceGestureRecognizer>>{
    if (capture) Factory<EagerGestureRecognizer>(EagerGestureRecognizer.new),
    if (!capture)
      Factory<HorizontalDragGestureRecognizer>(
        HorizontalDragGestureRecognizer.new,
      ),
  };
  if (Platform.isIOS) {
    return UiKitView(
      viewType: _viewType,
      creationParams: args,
      creationParamsCodec: const StandardMessageCodec(),
      gestureRecognizers: gestures,
      onPlatformViewCreated: created,
    );
  }
  if (Platform.isAndroid) {
    return AndroidView(
      viewType: _viewType,
      creationParams: args,
      creationParamsCodec: const StandardMessageCodec(),
      gestureRecognizers: gestures,
      onPlatformViewCreated: created,
    );
  }
  return const SizedBox.shrink();
}

class DocumentView extends StatelessWidget {
  const DocumentView({super.key, required this.path, required this.page});
  final String path;
  final int page;
  @override
  Widget build(BuildContext context) => _platform(
    {'pdfFile': path, 'page': page, 'dark': context.dark},
    (_) {},
    capture: true,
  );
}

class ReplyCanvas extends StatefulWidget {
  const ReplyCanvas({
    super.key,
    required this.part,
    this.slot,
    this.fullscreen = false,
  });
  final ReplyPart part;
  final (String?, int)? slot;
  final bool fullscreen;
  @override
  State<ReplyCanvas> createState() => _ReplyCanvasState();
}

class _ReplyCanvasState extends State<ReplyCanvas> {
  MethodChannel? _channel;
  Timer? _update;
  int _revision = 0;
  double _height = 86;
  double? _width;
  ReadingSizes? _sizes;
  Object? _sizeKey;
  bool _failed = false;
  bool? _dark;
  int _document = 0;
  String? _nonce;
  bool get _pending =>
      widget.part.kind == 'html' && widget.part.scripted && !widget.part.closed;
  bool get _fixed => widget.part.kind == 'html' && !widget.fullscreen;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_dark != context.dark) {
      _dark = context.dark;
      _schedule();
    }
  }

  @override
  void didUpdateWidget(ReplyCanvas oldWidget) {
    super.didUpdateWidget(oldWidget);
    final part = widget.part, old = oldWidget.part;
    if (old.kind != part.kind ||
        old.scripted != part.scripted ||
        (old.closed &&
            old.scripted &&
            (old.body != part.body || !part.closed))) {
      // A replaced interactive card needs a fresh JS realm. Appending prose,
      // closing a draft and theme changes all retain the same document.
      _update?.cancel();
      _update = null;
      _channel?.setMethodCallHandler(null);
      _channel = null;
      _nonce = null;
      _document++;
      _revision++;
      _failed = false;
    }
    if (old.body != part.body ||
        old.closed != part.closed ||
        old.kind != part.kind ||
        !mapEquals(old.attrs, part.attrs)) {
      _schedule();
    }
  }

  void _connect(int id) {
    if (!mounted) return;
    final channel = MethodChannel('$_viewType/$id');
    _channel?.setMethodCallHandler(null);
    _channel = channel;
    _nonce = null;
    channel.setMethodCallHandler((call) async {
      if (!mounted || _channel != channel || call.method != 'size') return;
      final match = RegExp(
        r'^astrion-(\d+)-(\d+)$',
      ).firstMatch('${call.arguments}');
      if (match == null || int.tryParse(match[1]!) != _revision) return;
      final height = double.parse(match[2]!).clamp(24.0, 4096.0);
      final key = _sizeKey;
      if (key != null) _sizes?.remember(key, height);
      if (!_fixed && _height != height) setState(() => _height = height);
    });
    _schedule();
  }

  void _schedule() {
    if (_channel == null || _pending) return;
    _failed = false;
    if (widget.part.closed) {
      _update?.cancel();
      _update = null;
      unawaited(_render());
    } else {
      _update ??= Timer(const Duration(milliseconds: 120), () {
        _update = null;
        if (mounted) unawaited(_render());
      });
    }
  }

  Future<void> _render() async {
    final revision = ++_revision;
    final channel = _channel;
    try {
      final files = await _shell;
      if (!mounted ||
          revision != _revision ||
          _pending ||
          channel != _channel) {
        return;
      }
      final part = widget.part;
      String hex(Color c) =>
          '#${c.toARGB32().toRadixString(16).padLeft(8, '0').substring(2)}';
      final initial = _nonce == null;
      if (initial) {
        final rng = math.Random.secure();
        _nonce = base64.encode(List.generate(18, (_) => rng.nextInt(256)));
      }
      final config =
          jsonEncode({
                'id': revision,
                if (part.kind == 'ui' && !widget.fullscreen) 'width': _width,
                'dark': context.dark,
                'closed': part.closed,
                'scripts': part.scripted && part.closed,
                'nonce': _nonce,
                'body': part.body,
                'ratio':
                    part.kind == 'html' &&
                        (!widget.fullscreen || part.attrs.containsKey('ratio'))
                    ? part.ratio
                    : null,
                'colors': {
                  'text': hex(context.ink),
                  'text-muted': hex(
                    Color.alphaBlend(context.secondary, context.paper),
                  ),
                  'chat-bg': hex(context.paper),
                  'surface': hex(context.cell),
                  'accent': hex(context.tint),
                  'border': hex(
                    Color.alphaBlend(
                      context.ink.withValues(alpha: .16),
                      context.paper,
                    ),
                  ),
                  'danger': hex(context.danger),
                  'success': context.dark ? '#4fd790' : '#158149',
                  'warning': context.dark ? '#ffbd61' : '#a05b00',
                },
              })
              .replaceAll('<', r'\u003c')
              .replaceAll('\u2028', r'\u2028')
              .replaceAll('\u2029', r'\u2029');
      if (!initial) {
        await channel?.invokeMethod<void>('update', config);
        return;
      }
      final html = files[0]
          .replaceFirst('/*HOST_STYLE*/', files[1])
          .replaceFirst(
            '/*HOST_SCRIPT*/',
            files[2].replaceFirst('/*REPLY_DATA*/', config),
          );
      await channel?.invokeMethod<void>('render', html);
    } catch (_) {
      if (mounted && revision == _revision) setState(() => _failed = true);
    }
  }

  @override
  void dispose() {
    _update?.cancel();
    _channel?.setMethodCallHandler(null);
    _channel = null;
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_pending) {
      return const SizedBox(height: 64, child: Center(child: WaitPulse()));
    }
    if (widget.fullscreen || _fixed) return _surface(context);
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = constraints.maxWidth;
        if (!width.isFinite || width <= 0) return const SizedBox.shrink();
        final part = widget.part;
        final key = part.closed
            ? (
                widget.slot,
                part.body.length,
                part.body.hashCode,
                part.scripted,
                width,
                _dark,
                MediaQuery.textScalerOf(context).scale(16),
              )
            : null;
        final resized = _width != width;
        if (resized || _sizeKey != key) {
          _sizes = ReadingList.sizesOf(context);
          _sizeKey = key;
          _width = width;
          final cached = key == null ? null : _sizes?.lookup(key);
          _height = cached ?? (resized ? 86 : _height);
          if (resized && _channel != null) {
            // Invalidate the old width even while a streamed update is queued.
            _revision++;
            _schedule();
          }
        }
        return ReadingBlock(child: _surface(context));
      },
    );
  }

  Widget _surface(BuildContext context) {
    final surface = KeyedSubtree(
      key: ValueKey(_document),
      child: _platform(
        const {},
        _connect,
        capture: widget.fullscreen || _height >= 4096,
      ),
    );
    final content = Stack(
      fit: StackFit.expand,
      children: [
        if (Platform.isIOS)
          Offstage(offstage: MaterialCapture.of(context), child: surface)
        else
          surface,
        if (_failed)
          Center(
            child: Tap(
              onTap: () {
                _nonce = null;
                setState(() => _failed = false);
                _schedule();
              },
              child: Text(context.tr('重新加载', 'Reload')),
            ),
          ),
        if (!widget.fullscreen && widget.part.closed && _fixed)
          Positioned(
            right: 5,
            top: 5,
            child: Tap(
              label: context.tr('全屏', 'Full screen'),
              size: 34,
              onTap: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (context) => Scaffold(
                    appBar: AppBar(),
                    body: SafeArea(
                      child: ReplyCanvas(
                        part: ReplyPart(
                          'html',
                          widget.part.body,
                          attrs: {
                            ...widget.part.attrs,
                            'ratio': widget.part.attrs['ratio'] ?? '1:1',
                          },
                        ),
                        fullscreen: true,
                      ),
                    ),
                  ),
                ),
              ),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: context.cell.withValues(alpha: .84),
                  shape: BoxShape.circle,
                ),
                child: const Icon(
                  CupertinoIcons.arrow_up_left_arrow_down_right,
                  size: 16,
                ),
              ),
            ),
          ),
      ],
    );
    if (widget.fullscreen) return content;
    if (_fixed) {
      return AspectRatio(aspectRatio: widget.part.ratio, child: content);
    }
    return SizedBox(height: _height, child: content);
  }
}
