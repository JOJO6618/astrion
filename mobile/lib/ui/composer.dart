import 'dart:math' as math;
import 'dart:ui' show lerpDouble;

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import '../attachments/cover.dart';
import '../attachments/flight.dart';
import '../data/entities.dart';
import 'composer_edge.dart' show composerSideInset;
import 'composer_edit_menu.dart';
import 'floating_menu.dart';
import 'ios_surface.dart';
import 'keyboard_viewport.dart';
import 'style.dart';
import '../attachments/video_cover.dart';
import 'video_attachment.dart';

typedef Submit = void Function(Rect? origin);

class Composer extends StatefulWidget {
  const Composer({
    super.key,
    required this.controller,
    required this.focus,
    required this.lane,
    required this.files,
    required this.model,
    required this.effort,
    required this.running,
    required this.busy,
    required this.enabled,
    required this.listening,
    required this.onSubmit,
    required this.onPick,
    required this.onRemove,
    required this.onModel,
    required this.onStop,
    required this.onMic,
    this.flight,
    this.attachmentCover,
    this.onPreview,
    this.onSize,
    this.onGeometry,
    this.searchField,
    this.hasConversation = false,
    this.settleLayout = false,
  });
  final bool settleLayout;
  final Widget? searchField;
  final TextEditingController controller;
  final FocusNode focus;
  final Lane lane;
  final List<PickedFile> files;
  final AttachmentFlight? flight;
  final AttachmentCover? attachmentCover;
  final String model, effort;
  final bool running, busy, enabled, listening, hasConversation;
  final Submit onSubmit;
  final void Function(Rect, Rect? Function()) onPick;
  final ValueChanged<int> onRemove;
  final ValueChanged<PickedFile>? onPreview;
  final VoidCallback? onModel, onStop;
  final VoidCallback onMic;
  final ValueChanged<double>? onSize;
  final void Function(double height, double radius)? onGeometry;

  @override
  State<Composer> createState() => _ComposerState();
}

class _ComposerState extends State<Composer>
    with SingleTickerProviderStateMixin {
  final fieldKey = GlobalKey();
  final plusKey = GlobalKey();
  final stripKey = GlobalKey();
  final uploads = ScrollController();
  final editMenu = ComposerEditMenu();
  late final AnimationController expand;
  double measured = -1;
  bool get expanded =>
      widget.focus.hasFocus ||
      widget.controller.text.isNotEmpty ||
      widget.files.isNotEmpty ||
      widget.listening;
  @override
  void initState() {
    super.initState();
    expand = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 285),
      reverseDuration: const Duration(milliseconds: 286),
      value: expanded ? 1 : 0,
    );
    widget.focus.addListener(changed);
    widget.controller.addListener(changed);
  }

  void changed() {
    if (!mounted) return;
    moveField();
    setState(() {});
  }

  // A single reversible motion owns the second row. Text wrapping is immediate.
  void moveField() {
    if (widget.settleLayout) {
      final target = expanded ? 1.0 : 0.0;
      if (expand.isAnimating || expand.value != target) expand.value = target;
      return;
    }
    if (expanded == expand.isForwardOrCompleted) return;
    if (expanded) {
      expand.animateTo(1, curve: const Cubic(.22, .68, .22, 1));
    } else {
      expand.animateBack(0, curve: const Cubic(.44, .06, .72, .97));
    }
  }

  @override
  void didUpdateWidget(Composer oldWidget) {
    super.didUpdateWidget(oldWidget);
    assert(
      oldWidget.focus == widget.focus &&
          oldWidget.controller == widget.controller,
    );
    moveField();
    final flight = widget.flight;
    if (flight != null && oldWidget.flight != flight) {
      flight.strip = stripKey;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || widget.flight != flight || !uploads.hasClients) return;
        uploads.jumpTo(uploads.position.maxScrollExtent);
      });
    }
  }

  @override
  void dispose() {
    uploads.dispose();
    widget.controller.removeListener(changed);
    widget.focus.removeListener(changed);
    expand.dispose();
    super.dispose();
  }

  Widget _upload(PickedFile file, int index) {
    final tile = _Upload(
      file: file,
      remove: () => widget.onRemove(index),
      onPreview: widget.onPreview,
    );
    final flight = widget.flight;
    final target = flight?.target(file);
    if (flight == null || target == null) return tile;
    return AnimatedBuilder(
      animation: flight.animation,
      child: tile,
      builder: (_, child) => Opacity(
        key: target,
        opacity: flight.animation.value < .05 ? 1 : 0,
        child: child,
      ),
    );
  }

  void attach() {
    final rect = bounds(plusKey);
    if (rect != null) {
      widget.onPick(rect, () => mounted ? bounds(plusKey) : null);
    }
  }

  Widget _attachmentButton(BuildContext context, double size) {
    final button = Semantics(
      identifier: 'astrion.attach',
      child: Tap(
        key: plusKey,
        label: context.tr('添加附件', 'Attach'),
        size: size,
        onTap: widget.busy ? null : attach,
        child: const Center(child: WebIcon(CupertinoIcons.plus, size: 23)),
      ),
    );
    // Opening the primary menu is still an interaction with the text field.
    return IosSurface.available ? TextFieldTapRegion(child: button) : button;
  }

  void send() {
    final rect = bounds(fieldKey);
    widget.onSubmit(
      rect == null
          ? null
          : Rect.fromLTWH(
              rect.left,
              rect.top + 15,
              rect.width,
              math.max(23, rect.height - 18),
            ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final entry = widget.controller.text;
    final hasText = entry.trim().isNotEmpty || widget.files.isNotEmpty;
    final sendNow = hasText && widget.enabled && !widget.busy;
    final stopNow = !sendNow && widget.onStop != null;
    final showCall = sendNow || stopNow || widget.busy;
    final placeholder = widget.listening
        ? context.tr('正在听写…', 'Listening…')
        : widget.lane == Lane.asta
        ? context.tr('给 Asta 发消息', 'Message Asta')
        : widget.running && widget.lane == Lane.agent
        ? context.tr('跟进', 'Follow up')
        : widget.hasConversation
        ? context.tr('发送消息', 'Message')
        : context.tr('有问题，随便问', 'Ask anything');
    final font = TextStyle(
      fontSize: 16,
      height: 1.42,
      letterSpacing: -.17,
      color: context.ink,
    );
    final scale = MediaQuery.textScalerOf(context);
    final available =
        MediaQuery.sizeOf(context).height -
        MediaQuery.viewPaddingOf(context).top;
    final inset = MediaQuery.viewInsetsOf(context).bottom;
    final flight = widget.flight;
    final targetInset = flight == null
        ? inset
        : KeyboardViewport.targetOf(context) ?? inset;
    return LayoutBuilder(
      builder: (context, outer) {
        const side = composerSideInset;
        const expandedLeft = 13.0;
        const expandedRight = 14.0;
        final fieldWidth = outer.maxWidth - 2 * side;
        final measure =
            TextPainter(
              text: TextSpan(
                text: entry.isEmpty ? ' ' : entry,
                style: DefaultTextStyle.of(context).style.merge(font),
              ),
              textScaler: scale,
              textDirection: TextDirection.ltr,
              maxLines: 6,
            )..layout(
              maxWidth: math.max(1, fieldWidth - expandedLeft - expandedRight),
            );
        final line = measure.preferredLineHeight;
        final textHeight = measure.height;
        measure.dispose();
        double fieldAt(double keyboard) => textHeight
            .clamp(
              line,
              math.max(line, math.min(6 * line, (available - keyboard) * .33)),
            )
            .toDouble();
        final field = fieldAt(inset);
        final finalField = flight == null ? field : fieldAt(targetInset);
        final photoHeight = widget.files.isEmpty ? 0.0 : 78.0;
        final secondRow = line + 17.5;
        return TweenAnimationBuilder<double>(
          tween: Tween(end: photoHeight),
          duration: context.motion(glide),
          curve: settle,
          builder: (context, photos, _) => AnimatedBuilder(
            animation: expand,
            builder: (context, _) {
              final t = context.still ? (expanded ? 1.0 : 0.0) : expand.value;
              final base = math.max(44.0, line + 18);
              final extra = field - line;
              final height = base + secondRow * t + extra + photos;
              if (flight != null) {
                // Account for both opening rows, including a multiline draft
                // that will have a smaller height cap once the keyboard opens.
                flight.composerGrowth =
                    secondRow * (1 - t) +
                    (photoHeight - photos) +
                    (finalField - field);
              }
              final radius = widget.searchField == null ? base / 2 : 22.0;
              // The paint clip follows this layout pass. Scroll padding may be
              // updated after the frame without exposing text below the field.
              widget.onGeometry?.call(
                widget.searchField == null ? height : 44,
                radius,
              );
              if ((measured - height).abs() > .1) {
                measured = height;
                WidgetsBinding.instance.addPostFrameCallback((_) {
                  if (mounted && measured == height) {
                    widget.onSize?.call(height);
                  }
                });
              }
              final left = lerpDouble(43, expandedLeft, t)!;
              final right = lerpDouble(
                showCall ? 2 * base : base + 2,
                expandedRight,
                t,
              )!;
              final pos = lerpDouble((base - line) / 2, 15, t)!;
              final hintSize = TextPainter(
                text: TextSpan(text: placeholder, style: font),
                maxLines: 1,
                textDirection: TextDirection.ltr,
                textScaler: scale,
              )..layout();
              final centered = math.max(
                0.0,
                (fieldWidth - hintSize.width) / 2 - 43,
              );
              final hintOffset = entry.isEmpty && !showCall
                  ? lerpDouble(centered, 1.5, t)!
                  : 0.0;
              hintSize.dispose();
              return _ComposerMaterial(
                cover: widget.attachmentCover,
                flight: flight,
                side: side,
                radius: radius,
                child:
                    widget.searchField ??
                    SizedBox(
                      height: height,
                      child: Stack(
                        children: [
                          if (widget.files.isNotEmpty &&
                              (photos > 0 || widget.flight != null))
                            Positioned(
                              left: 9,
                              right: 8,
                              top: 8,
                              height: 72,
                              child: Opacity(
                                key: stripKey,
                                opacity: (photos / 78).clamp(0, 1),
                                // At most nine files. Even a destination outside
                                // the current viewport needs a measured box.
                                child: SingleChildScrollView(
                                  controller: uploads,
                                  scrollDirection: Axis.horizontal,
                                  child: Row(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      for (final (i, file)
                                          in widget.files.indexed) ...[
                                        if (i > 0) const SizedBox(width: 7),
                                        _upload(file, i),
                                      ],
                                    ],
                                  ),
                                ),
                              ),
                            ),
                          if (entry.isEmpty)
                            Positioned(
                              top: photos + pos,
                              left: left + hintOffset,
                              right: right,
                              child: IgnorePointer(
                                child: Text(
                                  placeholder,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: font.copyWith(
                                    color: widget.listening
                                        ? context.tint
                                        : context.quiet,
                                  ),
                                ),
                              ),
                            ),
                          Positioned(
                            top: photos,
                            left: left,
                            right: right,
                            height: field + 18,
                            child: Listener(
                              behavior: HitTestBehavior.translucent,
                              onPointerDown: (event) {
                                dismissNativeMenus();
                                editMenu.down(event);
                              },
                              onPointerMove: editMenu.move,
                              onPointerUp: editMenu.up,
                              onPointerCancel: editMenu.cancel,
                              child: TextField(
                                key: fieldKey,
                                contextMenuBuilder: editMenu.build,
                                controller: widget.controller,
                                focusNode: widget.focus,
                                maxLines: null,
                                keyboardType: TextInputType.multiline,
                                textInputAction: TextInputAction.newline,
                                textCapitalization:
                                    TextCapitalization.sentences,
                                cursorWidth: 1.7,
                                style: font,
                                cursorRadius: const Radius.circular(1),
                                cursorColor: context.tint,
                                scrollPadding: EdgeInsets.zero,
                                decoration: InputDecoration(
                                  isCollapsed: true,
                                  border: InputBorder.none,
                                  contentPadding: EdgeInsets.only(
                                    left: hintOffset,
                                    top: pos,
                                    bottom: 1,
                                  ),
                                ),
                              ),
                            ),
                          ),
                          Positioned(
                            left: 0,
                            bottom: 0,
                            child: _attachmentButton(context, base),
                          ),
                          if (widget.onModel != null && t > .02)
                            Positioned(
                              left: base + 4,
                              right: showCall ? 2 * base + 2 : base + 4,
                              bottom: 0,
                              height: base,
                              child: Opacity(
                                opacity: const Interval(
                                  .32,
                                  1,
                                  curve: Curves.easeInOut,
                                ).transform(t),
                                child: IgnorePointer(
                                  ignoring: t <= .7,
                                  child: Tap(
                                    onTap: widget.onModel,
                                    scale: .96,
                                    child: Row(
                                      children: [
                                        Flexible(
                                          child: Text(
                                            widget.model,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: const TextStyle(
                                              fontSize: 15,
                                              fontWeight: FontWeight.w500,
                                            ),
                                          ),
                                        ),
                                        if (widget.effort.isNotEmpty) ...[
                                          const SizedBox(width: 4),
                                          Flexible(
                                            child: Text(
                                              widget.effort,
                                              style: TextStyle(
                                                fontSize: 14,
                                                color: context.secondary,
                                              ),
                                              maxLines: 1,
                                              overflow: TextOverflow.ellipsis,
                                            ),
                                          ),
                                        ],
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          AnimatedPositioned(
                            duration: context.motion(quick),
                            curve: settle,
                            bottom: 0,
                            right: showCall ? base : 1,
                            child: Tap(
                              label: widget.listening
                                  ? context.tr('结束听写', 'Stop dictation')
                                  : context.tr('听写', 'Dictate'),
                              size: base,
                              onTap: widget.onMic,
                              child: WebIcon(
                                widget.listening
                                    ? CupertinoIcons.waveform
                                    : CupertinoIcons.mic,
                                color: widget.listening
                                    ? context.tint
                                    : context.ink,
                                size: 22,
                              ),
                            ),
                          ),
                          Positioned(
                            right: 0,
                            bottom: 0,
                            child: IgnorePointer(
                              ignoring: !showCall,
                              child: AnimatedScale(
                                scale: showCall ? 1 : 0,
                                duration: context.motion(
                                  const Duration(milliseconds: 245),
                                ),
                                curve: Curves.easeOutBack,
                                child: Tap(
                                  key: const ValueKey('send-stop'),
                                  onTap: sendNow
                                      ? send
                                      : stopNow
                                      ? widget.onStop
                                      : null,
                                  size: base,
                                  busy: widget.busy,
                                  label: sendNow
                                      ? context.tr('发送', 'Send')
                                      : stopNow
                                      ? context.tr('停止生成', 'Stop')
                                      : context.tr('正在处理', 'Working'),
                                  child: Center(
                                    child: DecoratedBox(
                                      key: const ValueKey(
                                        'composer-action-disc',
                                      ),
                                      decoration: BoxDecoration(
                                        color: context.tint,
                                        shape: BoxShape.circle,
                                      ),
                                      child: SizedBox.square(
                                        dimension: 30,
                                        child: Center(
                                          child: softSwap(
                                            sendNow
                                                ? const WebIcon(
                                                    CupertinoIcons.arrow_up,
                                                    key: ValueKey('send'),
                                                    size: 21,
                                                    color: Colors.white,
                                                  )
                                                : stopNow
                                                ? Container(
                                                    key: const ValueKey('stop'),
                                                    width: 12,
                                                    height: 12,
                                                    decoration: BoxDecoration(
                                                      color: Colors.white,
                                                      borderRadius:
                                                          BorderRadius.circular(
                                                            2,
                                                          ),
                                                    ),
                                                  )
                                                : widget.busy
                                                ? const WaitPulse(
                                                    color: Colors.white,
                                                    radius: 8,
                                                  )
                                                : const SizedBox.shrink(),
                                            time: context.motion(quick),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
              );
            },
          ),
        );
      },
    );
  }
}

class _ComposerMaterial extends StatelessWidget {
  const _ComposerMaterial({
    required this.cover,
    required this.flight,
    required this.radius,
    required this.side,
    required this.child,
  });
  final AttachmentCover? cover;
  final AttachmentFlight? flight;
  final double radius, side;
  final Widget child;

  Widget _glass(bool covered) => Glass(
    key: cover?.glassKey,
    suspendNative: covered,
    radius: radius,
    // The fill opacity applies to the fallback. UIKit manages legibility.
    opacity: .86,
    keepGlassWhenStill: true,
    // A visible link behind the input must never receive a tap through it.
    child: Listener(behavior: HitTestBehavior.opaque, child: child),
  );

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.symmetric(horizontal: side),
    child: cover == null
        ? _glass(false)
        : ListenableBuilder(
            listenable: Listenable.merge([cover, flight?.animation]),
            builder: (_, _) =>
                _glass(cover!.value || flight?.keepComposerCovered == true),
          ),
  );
}

class _Upload extends StatelessWidget {
  const _Upload({required this.file, required this.remove, this.onPreview});
  final PickedFile file;
  final VoidCallback remove;
  final ValueChanged<PickedFile>? onPreview;
  @override
  Widget build(BuildContext context) => Stack(
    children: [
      Tap(
        onTap: () => onPreview?.call(file),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(14),
          child: SizedBox(
            height: uploadPhotoSize,
            width: file.image || file.video ? uploadPhotoSize : 146,
            child: ColoredBox(
              color: context.wash,
              child: file.video
                  ? VideoTile(poster: localCover(file.bytes, file.name))
                  : file.image
                  ? Image.memory(
                      file.bytes,
                      cacheWidth: 216,
                      fit: BoxFit.cover,
                      errorBuilder: (_, _, _) =>
                          const WebIcon(CupertinoIcons.photo),
                    )
                  : Padding(
                      padding: const EdgeInsets.fromLTRB(9, 8, 28, 8),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          const WebIcon(CupertinoIcons.doc, size: 20),
                          Text(
                            file.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontSize: 13),
                          ),
                        ],
                      ),
                    ),
            ),
          ),
        ),
      ),
      Positioned(
        top: 0,
        right: 0,
        child: Tap(
          onTap: remove,
          label: context.tr('移除', 'Remove'),
          size: 35,
          child: Align(
            alignment: const Alignment(.46, -.45),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: context.ink.withValues(alpha: .82),
                shape: BoxShape.circle,
              ),
              child: Padding(
                padding: const EdgeInsets.all(4),
                child: WebIcon(
                  CupertinoIcons.xmark,
                  color: context.paper,
                  size: 12,
                ),
              ),
            ),
          ),
        ),
      ),
    ],
  );
}
