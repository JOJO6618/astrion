import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'web_glyphs.g.dart';

/// Web tool names and categories share their registry with the desktop client.
String toolIcon(String name, String? category) =>
    webToolIcons[name] ??
    webCategoryIcons[category] ??
    (name.startsWith('mcp_') ? 'mcp-logo' : 'wrench');

class WebIcon extends Icon {
  const WebIcon(
    super.icon, {
    super.key,
    super.color,
    super.size,
    super.semanticLabel,
  }) : _name = null,
       _provider = null,
       _fallback = '';
  const WebIcon.named(
    String name, {
    super.key,
    super.color,
    super.size,
    super.semanticLabel,
  }) : _name = name,
       _provider = null,
       _fallback = '',
       super(null);
  const WebIcon.provider(
    String? provider, {
    super.key,
    super.color,
    super.size,
    super.semanticLabel,
    String fallback = '',
  }) : _name = null,
       _provider = provider ?? '',
       _fallback = fallback,
       super(null);

  final String? _name;
  final String? _provider;
  final String _fallback;

  // Keep the platform glyph only for phone controls with no web counterpart.
  static final _symbols = <IconData, String>{
    CupertinoIcons.arrow_counterclockwise: 'refresh-cw',
    CupertinoIcons.arrow_down: 'arrow-left',
    CupertinoIcons.arrow_turn_up_right: 'square-arrow-out-up-right',
    CupertinoIcons.arrow_up: 'arrow-left',
    CupertinoIcons.bolt_fill: 'zap',
    CupertinoIcons.burst: 'asta',
    CupertinoIcons.burst_fill: 'asta',
    CupertinoIcons.camera: 'camera',
    CupertinoIcons.chat_bubble: 'chat-bubble',
    CupertinoIcons.chat_bubble_2_fill: 'message-circle-more',
    CupertinoIcons.checkmark: 'check',
    CupertinoIcons.checkmark_alt_circle: 'clipboard-check',
    CupertinoIcons.checkmark_circle: 'check',
    CupertinoIcons.chevron_down: 'chevron-down',
    CupertinoIcons.chevron_left: 'chevron-down',
    CupertinoIcons.chevron_right: 'chevron-down',
    CupertinoIcons.circle_lefthalf_fill: 'palette',
    CupertinoIcons.clock: 'clock',
    CupertinoIcons.clock_fill: 'clock',
    CupertinoIcons.desktopcomputer: 'monitor',
    CupertinoIcons.doc: 'file',
    CupertinoIcons.doc_on_doc: 'copy',
    CupertinoIcons.ellipsis: 'ellipsis',
    CupertinoIcons.exclamationmark_circle: 'circle-alert',
    CupertinoIcons.eye: 'eye',
    CupertinoIcons.folder: 'folder',
    CupertinoIcons.folder_fill: 'folder-open',
    CupertinoIcons.gear_alt: 'settings',
    CupertinoIcons.gear_alt_fill: 'settings',
    CupertinoIcons.globe: 'globe',
    CupertinoIcons.mic: 'mic',
    CupertinoIcons.pencil: 'pencil',
    CupertinoIcons.pin: 'pin',
    CupertinoIcons.plus: 'plus',
    CupertinoIcons.question_circle: 'message-circle-question-mark',
    CupertinoIcons.refresh: 'refresh-cw',
    CupertinoIcons.search: 'search',
    CupertinoIcons.share: 'square-arrow-out-up-right',
    CupertinoIcons.slider_horizontal_3: 'site-controls',
    CupertinoIcons.sparkles: 'sparkles',
    CupertinoIcons.speaker_2: 'volume-on',
    CupertinoIcons.square_grid_2x2: 'layout-grid',
    CupertinoIcons.square_grid_2x2_fill: 'layout-grid',
    CupertinoIcons.square_pencil: 'square-pen',
    CupertinoIcons.text_cursor: 'keyboard',
    CupertinoIcons.trash: 'trash',
    CupertinoIcons.xmark: 'x',
    Icons.terminal_rounded: 'terminal',
    Icons.code_rounded: 'terminal',
  };

  String? get assetName {
    if (_provider == null) return _name ?? _symbols[icon];
    final file = _provider
        .split(RegExp(r'[?#]'))
        .first
        .split('/')
        .last
        .toLowerCase();
    final key = file.replaceFirst(RegExp(r'\.svg$'), '');
    if (key == 'codex') return 'codex';
    if (!file.endsWith('.svg') &&
        webGlyphs.containsKey('providers/$key-color')) {
      return 'providers/$key-color';
    }
    return 'providers/$key';
  }

  @override
  Widget build(BuildContext context) {
    final name = assetName;
    if (name == null) return super.build(context);
    final theme = IconTheme.of(context);
    final side = size ?? theme.size ?? 21;
    final paint =
        color ?? theme.color ?? Theme.of(context).colorScheme.onSurface;
    final svg = webGlyphs[name];
    if (svg == null) {
      assert(_provider != null, 'Missing static/icons/$name.svg');
      final initial = _fallback.isEmpty ? _provider ?? '' : _fallback;
      return SizedBox.square(
        dimension: side,
        child: Center(
          child: Text(
            initial.trim().characters.take(1).toString().toUpperCase(),
            style: TextStyle(
              color: paint,
              fontSize: side * .72,
              fontWeight: FontWeight.w600,
              height: 1,
            ),
          ),
        ),
      );
    }
    final turns = switch (icon) {
      CupertinoIcons.chevron_right || CupertinoIcons.arrow_down => 3,
      CupertinoIcons.chevron_left || CupertinoIcons.arrow_up => 1,
      _ => 0,
    };
    final opaque = theme.opacity ?? 1;
    final tint = paint.withValues(alpha: paint.a * opaque);
    return Center(
      widthFactor: 1,
      heightFactor: 1,
      child: RotatedBox(
        quarterTurns: turns,
        child: SvgPicture.string(
          svg,
          width: side,
          height: side,
          semanticsLabel: semanticLabel,
          excludeFromSemantics: semanticLabel == null,
          colorFilter: name.endsWith('-color') || name == 'providers/opencode'
              ? null
              : ColorFilter.mode(tint, BlendMode.srcIn),
        ),
      ),
    );
  }
}
