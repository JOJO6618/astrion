import 'dart:convert';
import 'dart:io' show File, FileSystemException;
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show SynchronousFuture, mapEquals;
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:flutter_math_fork/flutter_math.dart' as tex;
import 'package:flutter_tts/flutter_tts.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:video_player/video_player.dart';
import 'package:video_thumbnail/video_thumbnail.dart';
import 'media_preview.dart';
import 'media_progress.dart';
import '../network/media_stream.dart';
import '../data/reply_media.dart';
import 'sidebar_swipe.dart';
import 'package:markdown/markdown.dart' as md;
import 'package:mime/mime.dart';
import 'package:share_plus/share_plus.dart';
import 'package:url_launcher/url_launcher.dart';
import '../data/conversations.dart';
import '../data/reply_markup.dart';
import '../data/tool_parts.dart';
import 'asta_message_row.dart';
import 'reading_layout.dart';
import 'reply_canvas.dart';
import 'style.dart';
import 'editor.dart';
import 'floating_menu.dart';
import 'ios_surface.dart';
import 'summary_motion.dart';
import 'stream_reveal.dart';
import 'delivery_status.dart';
import 'video_attachment.dart';
import 'new_thread_pull.dart';
import '../attachments/video_cover.dart';

part 'work_detail.dart';
part 'tool_output.dart';
part 'transcript_rows.dart';
part 'reply_code.dart';
part 'reply_files.dart';
part 'reply_media.dart';
part 'reply_player.dart';
part 'reply_sources.dart';

/// Follow layout changes (including keyboard and late media measurements) until
/// a reader scrolls away. Never fight a drag or ballistic scroll.
class ReadingController extends ScrollController {
  bool follow = true;
  bool prepend = false;
  bool _reachedTail = false;
  int _gesture = 0;
  bool get returning => hasClients && (position as _ReadingPosition).returning;
  bool preservePosition() => !follow && !_reachedTail && !prepend && !returning;

  void resetFollow() {
    ++_gesture;
    _reachedTail = false;
    if (returning) (position as _ReadingPosition).goIdle();
    follow = true;
    prepend = false;
  }

  // The tail may advance by many lines during an iOS bounce. Remember that
  // the reader reached it until they actually drag back towards history.
  void track(ScrollNotification event) {
    if (event.depth != 0 || event.metrics.axis != Axis.vertical) return;
    final near = event.metrics.extentAfter < 34;
    if (event is ScrollStartNotification) {
      ++_gesture;
      _reachedTail = false;
      if (event.dragDetails != null) follow = false;
    } else if (event is ScrollUpdateNotification) {
      final delta = event.scrollDelta ?? 0;
      if (event.dragDetails != null && delta < 0) {
        follow = false;
        _reachedTail = false;
      } else if (delta > 0 && near) {
        _reachedTail = true;
      }
    } else if (event is ScrollEndNotification) {
      follow = _reachedTail || near;
      _reachedTail = false;
      if (!follow || !hasClients || event.metrics.extentAfter == 0) return;
      final epoch = _gesture;
      final current = position;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (epoch == _gesture &&
            follow &&
            hasClients &&
            position == current &&
            !current.isScrollingNotifier.value &&
            current.extentAfter > 0) {
          current.jumpTo(current.maxScrollExtent);
        }
      });
    }
  }

  @override
  ScrollPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) => _ReadingPosition(
    physics: physics,
    context: context,
    oldPosition: oldPosition,
    owner: this,
  );
}

class _ReadingPosition extends ScrollPositionWithSingleContext {
  _ReadingPosition({
    required super.physics,
    required super.context,
    super.oldPosition,
    required this.owner,
  });
  final ReadingController owner;
  bool get returning => activity is _ReturnToLatest;

  void reveal(bool animate) {
    final distance = extentAfter;
    if (!animate || distance < 1 || !distance.isFinite) {
      jumpTo(maxScrollExtent);
    } else {
      beginActivity(
        _ReturnToLatest(this, math.min(distance, viewportDimension * .85)),
      );
    }
    owner.follow = true;
  }

  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    var corrected = false;
    if (returning && hasPixels && pixels > maxScrollExtent) {
      // A lazily built sliver may replace its estimate in this very layout.
      correctPixels(maxScrollExtent);
      corrected = true;
    } else if (owner._reachedTail &&
        activity is BallisticScrollActivity &&
        hasContentDimensions &&
        maxScrollExtent > this.maxScrollExtent &&
        pixels < maxScrollExtent) {
      // New text has overtaken the spring's old endpoint. Do not let the
      // old simulation restart against each successive line of output.
      final epoch = owner._gesture;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (epoch == owner._gesture &&
            owner._reachedTail &&
            owner.hasClients &&
            owner.position == this &&
            activity is BallisticScrollActivity) {
          jumpTo(this.maxScrollExtent);
        }
      });
      correctPixels(maxScrollExtent);
      corrected = true;
    } else if (hasPixels && !isScrollingNotifier.value) {
      if (owner.follow &&
          pixels != maxScrollExtent &&
          maxScrollExtent.isFinite) {
        correctPixels(maxScrollExtent);
        corrected = true;
      } else if (owner.prepend &&
          hasContentDimensions &&
          maxScrollExtent > this.maxScrollExtent) {
        correctPixels(pixels + maxScrollExtent - this.maxScrollExtent);
        corrected = true;
        owner.prepend = false;
      }
    }
    // Returning true after correcting pixels would paint the stale first
    // layout at the new offset for one frame, particularly on a long thread.
    return super.applyContentDimensions(minScrollExtent, maxScrollExtent) &&
        !corrected;
  }
}

// Scrollable cancels this activity on touch, detach or replacement. Animate
// only the last screen and resolve the current bottom on every frame.
class _ReturnToLatest extends ScrollActivity {
  _ReturnToLatest(_ReadingPosition super.position, this.distance)
    : _clock = AnimationController(
        vsync: position.context.vsync,
        duration: const Duration(milliseconds: 240),
      ) {
    _clock.addListener(_advance);
    _clock.forward();
  }
  final AnimationController _clock;
  final double distance;
  @override
  bool get isScrolling => true;
  @override
  bool get shouldIgnorePointer => false;
  @override
  double get velocity => 0;

  void _advance() {
    final p = delegate as _ReadingPosition;
    final remaining =
        distance * (1 - Curves.easeOutCubic.transform(_clock.value));
    final target = math.max(p.pixels, p.maxScrollExtent - remaining);
    p.setPixels(target.clamp(p.minScrollExtent, p.maxScrollExtent));
    if (_clock.isCompleted) p.goIdle();
  }

  @override
  void dispose() {
    _clock.dispose();
    super.dispose();
  }
}

class Transcript extends StatefulWidget {
  const Transcript({
    super.key,
    required this.data,
    required this.top,
    required this.bottom,
    required this.landing,
    required this.flyingId,
    required this.empty,
    required this.onTap,
    required this.onRestore,
    this.onCreate,
    this.foldWork = true,
  });
  final Conversations data;
  final double top, bottom;
  final GlobalKey landing;
  final String? flyingId;
  final Widget empty;
  final VoidCallback onTap, onRestore;
  final VoidCallback? onCreate;
  final bool foldWork;
  @override
  State<Transcript> createState() => TranscriptState();
}

class TranscriptState extends State<Transcript> {
  final reading = ReadingController();
  final _sizes = ReadingSizes();
  final _expanded = <String>{};
  Set<String> _renderedWork = {};
  bool _live = false;
  bool away = false;
  final Map<String, Future<Uint8List>> media = {};
  Conversations get c => widget.data;
  String? speaking;
  FlutterTts? tts;
  _TranscriptRows? _currentRows;

  void updateContent() {
    final current = _currentRows;
    if (current != null &&
        _live &&
        c.running &&
        c.activity == null &&
        !c.stopping &&
        !c.failedSubmission) {
      final next = c.transcript(foldWork: widget.foldWork);
      if (current.update(
        next.rows,
        next.replies,
        next.liveSummary,
        next.liveSummary == null && c.waitingForFirstContent,
        groupByTime: c.lane == Lane.asta,
      )) {
        return;
      }
    }
    setState(() {});
  }

  void reveal({bool animated = true}) {
    reading.follow = true;
    if (reading.hasClients) {
      (reading.position as _ReadingPosition).reveal(animated && !context.still);
    }
    if (away) setState(() => away = false);
  }

  Future<void> speak(ChatItem item, String? reply) async {
    final stop = item.id == speaking;
    final engine = tts ??= FlutterTts();
    try {
      await engine.stop();
      if (!mounted) return;
      setState(() => speaking = stop ? null : item.id);
      if (stop) return;
      engine.setCompletionHandler(() {
        if (mounted && speaking == item.id) setState(() => speaking = null);
      });
      await engine.setLanguage(context.zh ? 'zh-CN' : 'en-US');
      await engine.speak(reply ?? item.text);
    } catch (_) {
      if (mounted) {
        setState(() => speaking = null);
        hint(context, context.tr('系统朗读不可用', 'Speech is unavailable'));
      }
    }
  }

  void reset() {
    _currentRows = null;
    _expanded.clear();
    _live = false;
    _renderedWork = {};
    reading.resetFollow();
    away = false;
    _sizes.clear();
    media.clear();
    tts?.stop();
    speaking = null;
  }

  @override
  void dispose() {
    tts?.stop();
    reading.dispose();
    super.dispose();
  }

  Future<Uint8List> load(ChatFile file) {
    if (file.loadOriginal != null) return file.loadOriginal!();
    if (file.bytes != null) return SynchronousFuture(file.bytes!);
    if (c.cached || c.offline || file.url == null) {
      return Future.error(
        FormatException(
          context.tr(
            file.url == null ? '附件不可用' : '连接电脑后可下载附件',
            file.url == null
                ? 'Attachment unavailable'
                : 'Reconnect to download attachments',
          ),
        ),
      );
    }
    // Re-read mutable documents and videos on demand. Cache only thumbnails'
    // backing images, scoped to the visible conversation and snapshot.
    if (!file.image) return c.download(file);
    if (media.length >= 16) media.remove(media.keys.first);
    final key = '${c.conversationId}/${file.workspaceId}/${file.url}';
    return media.putIfAbsent(
      key,
      () => c.download(file).onError((error, stack) {
        media.remove(key);
        Error.throwWithStackTrace(error!, stack);
      }),
    );
  }

  bool observe(ScrollNotification n) {
    if (n.depth != 0) return false;
    reading.track(n);
    if (n is ScrollEndNotification || n is ScrollUpdateNotification) {
      final next =
          !reading.returning && !reading.follow && n.metrics.extentAfter > 130;
      if (away != next) setState(() => away = next);
    }
    return false;
  }

  @override
  Widget build(BuildContext context) {
    final projection = c.transcript(foldWork: widget.foldWork);
    final rows = projection.rows;
    final active = c.running && !c.loading && !c.cached;
    // Animate the transition of a run seen live, never replay the entire
    // transcript on entry, reconnect or pagination.
    String? finishing;
    final workIds = {
      for (final item in rows)
        if (item.role == 'work') item.id,
    };
    if (_live && !active && !context.still && !c.loading && !c.cached) {
      finishing = workIds.difference(_renderedWork).lastOrNull;
    }
    _renderedWork = workIds;
    _live = active;
    _currentRows = null;
    if (rows.isEmpty && !c.running && !c.sending) {
      return GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: widget.onTap,
        child: Padding(
          padding: EdgeInsets.only(top: widget.top, bottom: widget.bottom),
          child: c.loading ? const Center(child: WaitPulse()) : widget.empty,
        ),
      );
    }
    final earlier = c.hasOlderMessages ? 1 : 0;
    final tailBusy = active && projection.liveSummary != null;
    final activity = c.stopping ? context.tr('正在停止', 'Stopping') : c.activity;
    final showActivity =
        activity != null &&
        activity.isNotEmpty &&
        activity != '正在处理' &&
        activity != 'Working' &&
        widget.flyingId == null &&
        !tailBusy &&
        (c.running || c.sending) &&
        !rows.any(
          (item) =>
              item.streaming &&
              const {
                'assistant',
                'thinking',
                'tool',
                'toolGroup',
              }.contains(item.role),
        );
    final missingAcknowledgement =
        c.failedSubmission && !rows.any((item) => item.failed);
    final waitForReply = !showActivity && !tailBusy && c.waitingForFirstContent;
    final current = _TranscriptRows(
      rows,
      projection.replies,
      projection.liveSummary,
      waitForReply,
    );
    if (active && !showActivity && !missingAcknowledgement) {
      _currentRows = current;
    }
    final indices = <String, int>{
      for (final (i, item) in rows.indexed) item.id: i + earlier,
    };
    return Stack(
      children: [
        Positioned.fill(
          child: NewThreadPull(
            owner: c.modelOwner,
            bottom: widget.bottom,
            controller: reading,
            onCreate:
                c.lane != Lane.asta &&
                    c.conversationId != null &&
                    !c.sending &&
                    !c.loading
                ? widget.onCreate
                : null,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: widget.onTap,
              child: NotificationListener<ScrollNotification>(
                onNotification: observe,
                child: PullRefresh(
                  onRefresh: c.refresh,
                  edgeOffset: widget.top,
                  child: ReadingList(
                    key: const ValueKey('transcript'),
                    controller: reading,
                    sizes: _sizes,
                    preservePosition: reading.preservePosition,
                    keyboardDismissBehavior:
                        ScrollViewKeyboardDismissBehavior.onDrag,
                    physics: const BouncingScrollPhysics(
                      parent: AlwaysScrollableScrollPhysics(),
                    ),
                    cacheExtent: 420,
                    padding: EdgeInsets.fromLTRB(
                      12,
                      widget.top,
                      22,
                      // The dock already reserves 11 points on either side of
                      // this extra line. Keep the jump button at the same height.
                      widget.bottom +
                          MediaQuery.textScalerOf(context).scale(16.5) * 1.5,
                    ),
                    itemCount:
                        earlier +
                        rows.length +
                        (showActivity || missingAcknowledgement || waitForReply
                            ? 1
                            : 0),
                    findChildIndexCallback: (key) =>
                        key is ValueKey<String> ? indices[key.value] : null,
                    itemBuilder: (context, i) {
                      if (i < earlier) {
                        return Center(
                          child: TextButton(
                            onPressed: c.loadingOlderMessages
                                ? null
                                : () async {
                                    reading.prepend = true;
                                    await c.loadOlderMessages();
                                    WidgetsBinding.instance
                                        .addPostFrameCallback(
                                          (_) => reading.prepend = false,
                                        );
                                  },
                            child: c.loadingOlderMessages
                                ? const WaitPulse()
                                : Text(
                                    context.tr(
                                      '载入更早的消息',
                                      'Load earlier messages',
                                    ),
                                  ),
                          ),
                        );
                      }
                      if (i - earlier >= rows.length &&
                          missingAcknowledgement) {
                        return Wrap(
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: [
                            Text(
                              context.tr('操作未确认', 'Unconfirmed'),
                              style: TextStyle(color: context.secondary),
                            ),
                            TextButton(
                              onPressed: c.retry,
                              child: Text(
                                c.canRetry
                                    ? context.tr('重试', 'Retry')
                                    : context.tr('检查进度', 'Check status'),
                              ),
                            ),
                            TextButton(
                              onPressed: c.discardFailed,
                              child: Text(context.tr('取消', 'Cancel')),
                            ),
                          ],
                        );
                      }
                      if (i - earlier >= rows.length && showActivity) {
                        return Activity(text: activity);
                      }
                      if (i - earlier >= rows.length && waitForReply) {
                        return ResponseWait(sending: c.sending && !c.running);
                      }
                      final item = rows[i - earlier];
                      final user = item.role == 'user';
                      final reply = projection.replies[item.id];
                      final flying = widget.flyingId == item.id && user;
                      final line = ValueListenableBuilder<ChatItem>(
                        valueListenable: current.at(i - earlier),
                        builder: (context, value, _) => _Line(
                          item: value,
                          tailBusy: tailBusy && value.id == current.summary,
                          finishing: value.id == finishing,
                          opened: _expanded,
                          data: c,
                          onLoad: load,
                          reply: reply,
                          speaking: speaking == item.id,
                          target: flying ? widget.landing : null,
                          onRestore: widget.onRestore,
                          onSpeak: (m) => speak(m, current.replies[m.id]),
                          onRetry: () {
                            setState(() => media.clear());
                          },
                        ),
                      );
                      final prior = i == earlier ? null : rows[i - earlier - 1];
                      if (c.lane == Lane.asta) {
                        // ReadingList already has 12pt left and 22pt right.
                        return Padding(
                          key: ValueKey(item.id),
                          padding: const EdgeInsets.only(left: 12, right: 2),
                          child: ReadingBlock(
                            child: AstaMessageRow(
                              first: prior == null,
                              user: user,
                              activity: item.source == 'astaActivity',
                              groupTime: startsAstaGroup(prior?.time, item.time)
                                  ? item.time
                                  : null,
                              child: line,
                            ),
                          ),
                        );
                      }
                      final previous = prior?.role;
                      return Padding(
                        key: ValueKey(item.id),
                        padding: EdgeInsets.only(
                          // The first 37pt control centres a 17pt glyph in the gutter.
                          left: reply != null ? 0 : 10,
                          top: previous == null
                              ? 0
                              : user
                              ? 25
                              : previous == 'work'
                              ? 14
                              : previous == 'user' && item.role == 'work'
                              ? 21
                              : previous == 'user'
                              ? 23
                              : _processGap(previous, item.role),
                        ),
                        child: ReadingBlock(child: line),
                      );
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
        Positioned(
          bottom: widget.bottom + 3,
          left: 0,
          right: 0,
          child: Center(
            child: IgnorePointer(
              ignoring: !away,
              child: AnimatedScale(
                scale: away ? 1 : 0,
                duration: context.motion(quick),
                curve: settle,
                child: Glass(
                  child: Tap(
                    label: context.tr('回到最新', 'Jump to latest'),
                    size: 39,
                    onTap: reveal,
                    child: const WebIcon(CupertinoIcons.arrow_down, size: 19),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class Activity extends StatefulWidget {
  const Activity({super.key, required this.text});
  final String text;
  @override
  State<Activity> createState() => _ActivityState();
}

class _ActivityState extends State<Activity>
    with SingleTickerProviderStateMixin {
  late final pulse = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 1120),
  );
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (context.still) {
      pulse.stop();
      pulse.value = 1;
    } else if (!pulse.isAnimating) {
      pulse.repeat(reverse: true);
    }
  }

  @override
  void dispose() {
    pulse.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 29),
    child: FadeTransition(
      opacity: Tween(begin: .72, end: 1.0).animate(pulse),
      child: Text(
        widget.text,
        maxLines: 2,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(color: context.secondary, fontSize: 15.7),
      ),
    ),
  );
}

class _Line extends StatelessWidget {
  const _Line({
    super.key,
    this.finishing = false,
    this.tailBusy = false,
    this.nested = false,
    required this.item,
    required this.opened,
    required this.data,
    required this.onLoad,
    required this.onRetry,
    this.reply,
    required this.speaking,
    required this.onSpeak,
    required this.onRestore,
    this.target,
  });
  final GlobalKey? target;
  final ChatItem item;
  final Set<String> opened;
  final Conversations data;
  final Future<Uint8List> Function(ChatFile) onLoad;
  final VoidCallback onRetry, onRestore;
  final ValueChanged<ChatItem> onSpeak;
  final String? reply;
  final bool speaking;
  final bool finishing, tailBusy, nested;
  @override
  Widget build(BuildContext context) {
    if (const {
      'work',
      'toolGroup',
      'tool',
      'thinking',
      'notice',
    }.contains(item.role)) {
      return _Detail(
        item,
        nested: nested,
        tailBusy: tailBusy,
        finishing: finishing,
        opened: opened,
        fileTile: (file) => FileTile(
          data: data,
          file: file,
          load: () => onLoad(file),
          retry: onRetry,
          preview: !data.cached && !data.offline,
        ),
        row: (child) => _Line(
          key: ValueKey(child.id),
          item: child,
          nested: true,
          opened: opened,
          data: data,
          onLoad: onLoad,
          onRetry: onRetry,
          speaking: false,
          onSpeak: onSpeak,
          onRestore: onRestore,
        ),
      );
    }
    if (item.role == 'handoff') {
      final pending = item.category == 'preparing';
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (item.text.isNotEmpty) Text(item.text),
          if (item.category == 'failed' && item.label?.isNotEmpty == true)
            Text(item.label!, style: TextStyle(color: context.secondary)),
          if (item.streaming)
            const WaitPulse()
          else
            Wrap(
              spacing: 18,
              children: [
                TextButton(
                  onPressed: () => data.chooseHandoff(item, accept: true),
                  child: Text(
                    pending
                        ? context.tr('查看交接进度', 'Check handoff')
                        : context.tr('切换到 Agent', 'Switch to Agent'),
                  ),
                ),
                if (!pending)
                  TextButton(
                    onPressed: () => data.chooseHandoff(item, accept: false),
                    child: Text(context.tr('继续聊天', 'Continue in Chat')),
                  ),
              ],
            ),
        ],
      );
    }
    final user = item.role == 'user';
    final asta = data.lane == Lane.asta;
    final actions = reply != null && !asta;
    final activity = asta && item.source == 'astaActivity';
    return GestureDetector(
      onLongPressStart: activity || item.text.isEmpty
          ? null
          : (details) => messageOptions(
              context,
              data,
              item,
              () => onSpeak(item),
              source: IosSurface.available
                  ? Rect.fromCenter(
                      center: details.globalPosition,
                      width: 40,
                      height: 40,
                    )
                  : null,
            ),
      child: Column(
        crossAxisAlignment: user
            ? CrossAxisAlignment.end
            : CrossAxisAlignment.start,
        children: [
          if (item.files.isNotEmpty)
            Wrap(
              spacing: 6,
              runSpacing: 6,
              alignment: user ? WrapAlignment.end : WrapAlignment.start,
              children: [
                for (final file in item.files)
                  FileTile(
                    data: data,
                    file: file,
                    load: () => onLoad(file),
                    retry: onRetry,
                    sentPreview: user ? data.sentPreview(item.id, file) : null,
                    preview: !data.cached && !data.offline,
                  ),
              ],
            ),
          if (item.files.isNotEmpty && item.text.isNotEmpty)
            const SizedBox(height: 7),
          if (user && item.text.isNotEmpty)
            Opacity(
              opacity: target == null ? 1 : 0,
              child: Bubble(key: target, text: item.text),
            )
          else if (item.role == 'system')
            Text(
              item.text,
              style: TextStyle(color: context.secondary, fontSize: 14),
            )
          else if (item.text.isNotEmpty)
            DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(24),
                color: asta ? context.wash : null,
              ),
              child: Padding(
                padding: asta
                    ? const EdgeInsets.symmetric(horizontal: 16, vertical: 13)
                    : EdgeInsets.only(left: actions ? 10 : 0),
                child: activity
                    ? Text(
                        item.text,
                        style: TextStyle(
                          fontSize: 16.5,
                          height: 1.24,
                          letterSpacing: -.12,
                          color: context.ink,
                        ),
                      )
                    : RichReply._bound(
                        item.text,
                        streaming: item.streaming,
                        assets: _ReplyAssets(data, item, onLoad),
                      ),
              ),
            ),
          if (user) SendingStatus(visible: item.optimistic && !item.failed),
          if (item.failed)
            Wrap(
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(
                  context.tr('发送未确认', 'Unconfirmed'),
                  style: TextStyle(fontSize: 13, color: context.secondary),
                ),
                TextButton(
                  onPressed: data.retry,
                  child: Text(
                    data.canRetry
                        ? context.tr('重试', 'Retry')
                        : context.tr('检查进度', 'Check status'),
                  ),
                ),
                if (user)
                  TextButton(
                    onPressed: onRestore,
                    child: Text(context.tr('撤回草稿', 'Restore draft')),
                  ),
              ],
            ),
          if (actions || item.versions.length > 1)
            Padding(
              padding: EdgeInsets.only(left: actions ? 0 : 10),
              child: SingleChildScrollView(
                scrollDirection: Axis.horizontal,
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (actions)
                      IconTheme(
                        data: IconThemeData(color: context.quiet, size: 17),
                        child: Row(
                          children: [
                            Tap(
                              label: context.tr('复制', 'Copy'),
                              size: 37,
                              onTap: () => copyText(context, reply!),
                              child: const WebIcon(CupertinoIcons.doc_on_doc),
                            ),
                            Tap(
                              label: context.tr('朗读', 'Read aloud'),
                              size: 37,
                              onTap: () => onSpeak(item),
                              child: WebIcon(
                                speaking
                                    ? CupertinoIcons.stop_fill
                                    : CupertinoIcons.speaker_2,
                              ),
                            ),
                            Tap(
                              label: context.tr('分享', 'Share'),
                              size: 37,
                              onTap: () => shareText(context, reply!),
                              child: const WebIcon(CupertinoIcons.share),
                            ),
                            _MessageMenu(
                              data: data,
                              item: item,
                              speak: () => onSpeak(item),
                            ),
                          ],
                        ),
                      ),
                    if (item.versions.length > 1) ...[
                      Tap(
                        size: 30,
                        onTap: item.version > 0
                            ? () => data.browse(item.versions[item.version - 1])
                            : null,
                        label: context.tr('上一版本', 'Previous version'),
                        child: const WebIcon(
                          CupertinoIcons.chevron_left,
                          size: 14,
                        ),
                      ),
                      Text(
                        '${item.version + 1}/${item.versions.length}',
                        style: TextStyle(
                          fontSize: 12,
                          color: context.secondary,
                        ),
                      ),
                      Tap(
                        size: 30,
                        onTap: item.version < item.versions.length - 1
                            ? () => data.browse(item.versions[item.version + 1])
                            : null,
                        label: context.tr('下一版本', 'Next version'),
                        child: const WebIcon(
                          CupertinoIcons.chevron_right,
                          size: 14,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _MessageMenu extends StatefulWidget {
  const _MessageMenu({
    required this.data,
    required this.item,
    required this.speak,
  });
  final Conversations data;
  final ChatItem item;
  final VoidCallback speak;

  @override
  State<_MessageMenu> createState() => _MessageMenuState();
}

class _MessageMenuState extends State<_MessageMenu> {
  bool open = false;

  void show() {
    final box = context.findRenderObject();
    if (open || box is! RenderBox || !box.hasSize) return;
    final source = box.localToGlobal(Offset.zero) & box.size;
    if (!IosSurface.available) setState(() => open = true);
    messageOptions(
      context,
      widget.data,
      widget.item,
      widget.speak,
      source: source,
      menuClosed: () {
        if (mounted && open) setState(() => open = false);
      },
    );
  }

  @override
  Widget build(BuildContext context) => open
      ? const SizedBox.square(dimension: 37)
      : Tap(
          key: ValueKey('reply-options:${widget.item.id}'),
          label: context.tr('消息操作', 'Message options'),
          size: 37,
          onTap: show,
          child: const WebIcon(CupertinoIcons.ellipsis),
        );
}

class Bubble extends StatelessWidget {
  const Bubble({super.key, required this.text});
  final String text;
  @override
  Widget build(BuildContext context) => Container(
    constraints: BoxConstraints(
      maxWidth: MediaQuery.sizeOf(context).width * .815,
    ),
    decoration: BoxDecoration(
      color: context.bubble,
      borderRadius: BorderRadius.circular(23),
    ),
    padding: const EdgeInsets.symmetric(horizontal: 15, vertical: 10),
    child: Text(
      text,
      style: TextStyle(
        fontSize: 16,
        letterSpacing: -.17,
        height: 1.42,
        color: context.bubbleInk,
      ),
    ),
  );
}

/// Fade in just the freshly delivered suffix. The displayed string always
/// equals the current server snapshot, even if it is shortened or replaced.
class _IncomingText extends StatefulWidget {
  const _IncomingText(this.text, this.font);
  final String text;
  final TextStyle font;
  @override
  State<_IncomingText> createState() => _IncomingTextState();
}

class _IncomingTextState extends State<_IncomingText>
    with SingleTickerProviderStateMixin {
  late final reveal = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 170),
  );
  int prefix = 0;
  @override
  void initState() {
    super.initState();
    if (widget.text.length < 192) {
      reveal.forward();
    } else {
      reveal.value = 1;
    }
  }

  @override
  void didUpdateWidget(_IncomingText oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.text == oldWidget.text) return;
    if (widget.text.startsWith(oldWidget.text)) {
      prefix = oldWidget.text.length;
      reveal.forward(from: 0);
    } else {
      prefix = 0;
      reveal.value = 1;
    }
  }

  @override
  void dispose() {
    reveal.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: reveal,
    builder: (context, _) {
      if (reveal.isCompleted) return Text(widget.text, style: widget.font);
      final opacity = .25 + .75 * Curves.easeOut.transform(reveal.value);
      return Text.rich(
        TextSpan(
          text: widget.text.substring(0, prefix),
          children: [
            TextSpan(
              text: widget.text.substring(prefix),
              style: TextStyle(color: context.ink.withValues(alpha: opacity)),
            ),
          ],
        ),
        style: widget.font,
      );
    },
  );
}

class _MathBuilder extends MarkdownElementBuilder {
  @override
  Widget visitElementAfterWithContext(
    BuildContext context,
    md.Element element,
    TextStyle? preferredStyle,
    TextStyle? parentStyle,
  ) {
    final raw = element.attributes['raw']!;
    final block = raw.startsWith(r'$$');
    final trim = block ? 2 : 1;
    final math = tex.Math.tex(
      raw.substring(trim, raw.length - trim),
      mathStyle: block ? tex.MathStyle.display : tex.MathStyle.text,
      textStyle: TextStyle(fontSize: 16, color: context.ink),
      onErrorFallback: (_) => Text(raw),
    );
    return Text.rich(
      TextSpan(
        children: [
          WidgetSpan(
            alignment: PlaceholderAlignment.middle,
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: math,
            ),
          ),
        ],
      ),
    );
  }
}

class _RuleSpacing extends MarkdownPaddingBuilder {
  @override
  EdgeInsets getPadding() => const EdgeInsets.symmetric(vertical: 8);
}

class RichReply extends StatelessWidget {
  const RichReply(this.text, {super.key, this.streaming = false})
    : _assets = null,
      _summary = false;
  const RichReply._bound(
    this.text, {
    required this.streaming,
    required _ReplyAssets assets,
  }) : _assets = assets,
       _summary = false;
  const RichReply.markdown(this.text, {super.key, this.streaming = false})
    : _assets = null,
      _summary = true;
  final String text;
  final bool streaming, _summary;
  final _ReplyAssets? _assets;
  @override
  Widget build(BuildContext context) {
    // A summary can quote earlier tool markup. It is a Markdown document,
    // never a request to run a card or load an attachment from the Host.
    if (_summary) return _markdown(context, text);
    final assets = _assets;
    final parts = replyParts(text, streaming: streaming);
    if (parts.length == 1 && parts.single.kind == 'markdown') {
      return _markdown(context, parts.single.body);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final (i, part) in parts.indexed)
          Padding(
            key: ValueKey((i, part.kind)),
            padding: EdgeInsets.only(top: i == 0 ? 0 : 10),
            child: switch (part.kind) {
              'html' ||
              'ui' => ReplyCanvas(part: part, slot: (assets?.item.id, i)),
              'media' => _MediaGroup(
                key: ValueKey((assets?.owner, assets?.item.id, part.body)),
                source: part.body,
                assets: assets,
              ),
              'image' =>
                assets?.image(
                      context,
                      part.attrs['src'] ?? '',
                      part.attrs['alt'],
                    ) ??
                    Text(part.attrs['alt'] ?? ''),
              'file' =>
                assets?.card(context, part.attrs['path'] ?? '') ??
                    Text(part.attrs['path'] ?? ''),
              _ => _markdown(context, part.body),
            },
          ),
      ],
    );
  }

  Widget _markdown(BuildContext context, String text) {
    final assets = _assets;
    final asta = assets?.lane == Lane.asta;
    final font = TextStyle(
      fontSize: _summary ? 14.5 : 16.5,
      height: _summary ? 1.55 : (asta ? 1.24 : 1.5),
      letterSpacing: -.12,
      color: _summary ? context.secondary : context.ink,
    );
    final live = streaming && !context.still;
    if (!_summary &&
        !text.contains(RegExp(r'[*_`#\[>~|\n【$]')) &&
        !RegExp(r'^ {0,3}(?:-[ \t]*){3,}$').hasMatch(text) &&
        !RegExp(r'^(?: {4}|\t| {0,3}(?:[-+] |\d+[.)] ))').hasMatch(text)) {
      return live ? _IncomingText(text, font) : Text(text, style: font);
    }
    final markdown = MarkdownBody(
      data: text,
      softLineBreak: _summary,
      inlineSyntaxes: [if (!_summary) ReplyInlineSyntax()],
      paddingBuilders: {'hr': _RuleSpacing()},
      builders: {
        'pre': _CodeBuilder(live),
        'astrion-math': _MathBuilder(),
        if (assets != null) 'astrion-ref': _SourceBuilder(assets),
      },
      fitContent: true,
      shrinkWrap: true,
      styleSheet: MarkdownStyleSheet.fromTheme(Theme.of(context)).copyWith(
        p: font,
        blockSpacing: 12,
        horizontalRuleDecoration: BoxDecoration(
          border: Border(
            top: BorderSide(
              width: .5,
              color: context.ink.withValues(alpha: .16),
            ),
          ),
        ),
        tableBorder: TableBorder(
          horizontalInside: BorderSide(color: context.wash, width: .8),
        ),
        tableCellsPadding: const EdgeInsets.fromLTRB(0, 11, 10, 11),
        tableHeadAlign: TextAlign.left,
        tableBody: font.copyWith(fontSize: 15, height: 1.43),
        tableHead: font.copyWith(fontSize: 15, fontWeight: FontWeight.w600),
        h1: font.copyWith(
          fontSize: _summary ? 19 : 23,
          fontWeight: FontWeight.w600,
        ),
        h2: font.copyWith(
          fontSize: _summary ? 17 : 20,
          fontWeight: FontWeight.w600,
        ),
        h3: font.copyWith(
          fontSize: _summary ? 15.5 : 18,
          fontWeight: FontWeight.w600,
        ),
        a: font.copyWith(
          color: asta ? context.ink : context.tint,
          decoration: TextDecoration.underline,
        ),
        code: TextStyle(
          fontSize: 14,
          height: 1.45,
          fontFamily: 'monospace',
          color: context.ink,
        ),
        codeblockDecoration: BoxDecoration(
          color: context.wash,
          borderRadius: BorderRadius.circular(15),
        ),
        blockquoteDecoration: BoxDecoration(
          border: Border(left: BorderSide(color: context.quiet, width: 2)),
        ),
      ),
      onTapLink: (label, url, _) async {
        if (assets != null) return assets.link(context, url ?? '');
        final uri = Uri.tryParse(url ?? '');
        if (uri != null) await _openWeb(context, uri);
      },
      imageBuilder: (uri, title, alt) =>
          assets?.markdownImage(context, uri, alt) ??
          Text(alt ?? context.tr('图片', 'Image')),
    );
    if (!live) return markdown;
    return StreamReveal(
      source: text,
      paper: assets?.lane == Lane.asta
          ? Color.alphaBlend(context.wash, context.paper)
          : context.paper,
      child: markdown,
    );
  }
}

class FileTile extends StatelessWidget {
  const FileTile({
    super.key,
    required this.data,
    required this.file,
    required this.load,
    required this.retry,
    this.preview = true,
    this.sentPreview,
  });
  final Uint8List? sentPreview;
  final Conversations data;
  final ChatFile file;
  final Future<Uint8List> Function() load;
  final VoidCallback retry;
  final bool preview;

  @override
  Widget build(BuildContext context) {
    final local = file.bytes ?? sentPreview;
    return Tap(
      onTap: () async {
        final owner = data.modelOwner;
        if (file.video) {
          await playVideo(context, data, file);
          return;
        }
        try {
          if (!file.image && file.bytes == null) {
            await data.withAttachmentFile(file, (saved) async {
              if (context.mounted) {
                await _shareDownload(context, saved, file.mime);
              }
            });
            return;
          }
          final bytes = await load();
          if (context.mounted && identical(owner, data.modelOwner)) {
            openFile(context, bytes, file.name, file.mime);
          }
        } catch (e) {
          if (!context.mounted || !identical(owner, data.modelOwner)) return;
          retry();
          hint(
            context,
            e is FileSystemException
                ? context.tr(
                    '无法保存附件，请检查可用空间',
                    'Could not save attachment. Check available space.',
                  )
                : e.toString(),
          );
        }
      },
      label: file.name,
      child: ClipRRect(
        borderRadius: BorderRadius.circular(18),
        child: ColoredBox(
          color: context.wash,
          child: file.image || file.video
              ? SizedBox.square(
                  key: const ValueKey('attachment-square'),
                  dimension: math.min(
                    170,
                    MediaQuery.sizeOf(context).width * .39,
                  ),
                  child: file.video
                      ? VideoTile(
                          poster: local != null
                              ? localCover(local, file.name)
                              : preview && file.url != null
                              ? remoteCover(data, file)
                              : null,
                        )
                      : local == null && (!preview || file.url == null)
                      ? const Center(child: WebIcon(CupertinoIcons.photo))
                      : FutureBuilder<Uint8List>(
                          future: local != null
                              ? SynchronousFuture(local)
                              : load(),
                          builder: (context, snapshot) {
                            if (snapshot.hasError) {
                              return const WebIcon(CupertinoIcons.refresh);
                            }
                            if (!snapshot.hasData) {
                              return const Center(child: WaitPulse());
                            }
                            return Image.memory(
                              snapshot.requireData,
                              cacheWidth: 530,
                              fit: BoxFit.cover,
                              frameBuilder: (context, child, frame, sync) =>
                                  sync || context.still
                                  ? child
                                  : AnimatedOpacity(
                                      opacity: frame == null ? 0 : 1,
                                      duration: const Duration(
                                        milliseconds: 150,
                                      ),
                                      child: child,
                                    ),
                              errorBuilder: (_, _, _) =>
                                  const WebIcon(CupertinoIcons.photo),
                            );
                          },
                        ),
                )
              : Padding(
                  padding: const EdgeInsets.all(12),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const WebIcon(CupertinoIcons.doc),
                      const SizedBox(width: 8),
                      Flexible(
                        child: Text(
                          file.name,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                  ),
                ),
        ),
      ),
    );
  }
}

void openFile(BuildContext context, Uint8List bytes, String name, String mime) {
  void share() {
    final size = MediaQuery.sizeOf(context);
    SharePlus.instance.share(
      ShareParams(
        files: [XFile.fromData(bytes, mimeType: mime, name: name)],
        fileNameOverrides: [
          name.split(RegExp(r'[/\\]')).last.replaceAll('..', '_'),
        ],
        sharePositionOrigin: Rect.fromCenter(
          center: size.center(Offset.zero),
          width: 1,
          height: 1,
        ),
      ),
    );
  }

  if (!mime.startsWith('image/')) {
    share();
    return;
  }
  Navigator.push(
    context,
    CupertinoPageRoute<void>(
      fullscreenDialog: true,
      builder: (context) => Scaffold(
        backgroundColor: Colors.black,
        body: SafeArea(
          child: Column(
            children: [
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Tap(
                    size: 52,
                    onTap: () => Navigator.pop(context),
                    label: context.tr('关闭', 'Close'),
                    child: const WebIcon(
                      CupertinoIcons.xmark,
                      color: Colors.white,
                    ),
                  ),
                  Tap(
                    size: 52,
                    onTap: share,
                    label: context.tr('分享', 'Share'),
                    child: const WebIcon(
                      CupertinoIcons.share,
                      color: Colors.white,
                    ),
                  ),
                ],
              ),
              Expanded(
                child: InteractiveViewer(
                  minScale: 1,
                  maxScale: 6,
                  child: Center(
                    child: Image.memory(
                      bytes,
                      fit: BoxFit.contain,
                      errorBuilder: (_, _, _) => Text(
                        name,
                        style: const TextStyle(color: Colors.white),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
