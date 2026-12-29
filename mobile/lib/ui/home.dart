import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:speech_to_text/speech_to_text.dart';
import '../alerts/alerts.dart';
import '../attachments/cover.dart';
import '../attachments/flight.dart';
import '../attachments/media.dart' show AttachmentSource;
import '../attachments/native_picker.dart';
import '../attachments/picker.dart';
import '../data/conversations.dart';
import '../network/remote.dart';
import 'composer.dart';
import 'composer_edge.dart';
import 'video_attachment.dart';
import 'decision_card.dart';
import 'editor.dart';
import 'flight.dart';
import 'floating_menu.dart';
import 'history_backdrop.dart';
import 'ios_surface.dart';
import 'keyboard_viewport.dart';
import 'library.dart';
import 'navigation.dart';
import 'sidebar_swipe.dart';
import 'style.dart';
import 'sync_notice.dart';
import 'transcript.dart';
import 'welcome_copy.dart';
import 'welcome_message.dart';

part 'home_actions.dart';
part 'home_views.dart';
part 'welcome_tasks.dart';
part 'welcome_task_wheel.dart';

class PhoneHome extends StatefulWidget {
  const PhoneHome({
    super.key,
    required this.remote,
    required this.disconnect,
    required this.preferences,
    this.conversations,
    this.attachmentSource = const AttachmentSource(),
  });
  final AttachmentSource attachmentSource;
  final Remote remote;
  final VoidCallback disconnect;
  final Appearance preferences;
  final Conversations? conversations;
  @override
  State<PhoneHome> createState() => _HomeState();
}

class _HomeState extends State<PhoneHome>
    with TickerProviderStateMixin, WidgetsBindingObserver {
  late final Conversations c =
      widget.conversations ?? Conversations(widget.remote);
  final welcomePicker = WelcomePicker();
  final text = TextEditingController(), query = TextEditingController();
  final focus = FocusNode(), searching = FocusNode(), answering = FocusNode();
  final landing = GlobalKey(), menu = GlobalKey();
  final viewport = GlobalKey<TranscriptState>();
  late final decisionHeight = AnimationController.unbounded(vsync: this);
  late final composerReveal = AnimationController(
    vsync: this,
    duration: quick,
    value: 1,
  );
  late final bottomMotion = Listenable.merge([
    dock,
    decisionHeight,
    composerReveal,
  ]);
  final composerGeometry = ValueNotifier<(double, double)>((44, 22));
  final menuTouches = MenuTouchGuard();
  late final sidebar = AnimationController(vsync: this, duration: glide);
  late final dock = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 280),
    value: 1,
  );
  late final page = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 310),
    value: 1,
  );
  late final alerts = Alerts();
  final speech = SpeechToText();
  bool dictating = false, listening = false, ready = false;
  bool menuOpen = false;
  bool _modelOverKeyboard = false;
  bool more = false, skipDraft = false;
  int pageDirection = 0;
  double composerHeight = 44;
  String? former, route, flightId, issue;
  String flightText = '';
  Rect? origin;
  Map<String, String>? states;
  int epoch = 0;
  int speechRequest = 0;
  final attachments = <String, List<PickedFile>>{};
  final attachmentCover = IosSurface.available ? AttachmentCover() : null;
  final nativePicker = IosSurface.available ? NativeAttachmentPicker() : null;
  AttachmentFlight? attachmentFlight;
  List<PickedFile> get photos => attachments[scope] ?? const [];
  String get scope => '${c.lane.name}/${c.workspaceId}/${c.conversationId}';
  String get branch => '${c.lane.name}/${c.workspaceId}';
  String get workspace =>
      c.workspaces.where((w) => w.id == c.workspaceId).firstOrNull?.name ??
      'Agent';
  bool get agentTab => widget.preferences.showChat && widget.preferences.pinned;
  List<TabPage> get pages => [
    TabPage.home,
    TabPage.asta,
    if (agentTab) TabPage.agent,
    TabPage.more,
  ];
  TabPage get active => more
      ? TabPage.more
      : c.lane == Lane.asta
      ? TabPage.asta
      : c.lane == Lane.agent && agentTab
      ? TabPage.agent
      : TabPage.home;
  bool get editing =>
      focus.hasFocus || searching.hasFocus || answering.hasFocus;
  bool get testing => widget.conversations != null;
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    focus.addListener(keyboard);
    searching.addListener(keyboard);
    answering.addListener(keyboard);
    query.addListener(redraw);
    text.addListener(draft);
    c.setShowChat(widget.preferences.showChat, initial: true);
    widget.preferences.addListener(_syncAppearance);
    c.addListener(sync);
    route = branch;
    former = scope;
    sidebar.addStatusListener(chrome);
    unawaited(c.start());
    if (!testing) initializeAlerts();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (IosSurface.available) menuTouches.attach(View.of(context).viewId);
  }

  void _syncAppearance() {
    if (!mounted) return;
    c.setShowChat(widget.preferences.showChat);
    redraw();
  }

  void redraw() {
    if (mounted) setState(() {});
  }

  void change(VoidCallback fn) {
    if (mounted) setState(fn);
  }

  void chrome(AnimationStatus status) {
    if (mounted) setState(() {});
  }

  void keyboard() {
    composerReveal.animateTo(answering.hasFocus ? 0 : 1, curve: drift);
    if (defaultTargetPlatform == TargetPlatform.iOS) {
      // The software keyboard can start much later than focus, or never appear.
      redraw();
      return;
    }
    if (_modelOverKeyboard && !editing) {
      dock.value = 1;
    } else if (editing) {
      dock.animateBack(
        0,
        curve: const Interval(.128, .96, curve: Cubic(.40, .62, .31, 1)),
      );
    } else {
      dock.animateTo(
        1,
        curve: const Interval(.10, 1, curve: Cubic(.24, .58, .63, .73)),
      );
    }
    redraw();
  }

  void draft() {
    if (!skipDraft) c.setDraft(text.text);
  }

  void replace(String value) {
    if (text.text == value) return;
    skipDraft = true;
    text.value = TextEditingValue(
      text: value,
      selection: TextSelection.collapsed(offset: value.length),
    );
    skipDraft = false;
  }

  void sync() {
    if (!mounted) return;
    final arriving = scope != former;
    if (!arriving &&
        c.transcriptOnly &&
        !more &&
        viewport.currentState != null) {
      viewport.currentState!.updateContent();
      return;
    }
    if (arriving) {
      answering.unfocus();
      final didBind =
          route == branch &&
          former == '$branch/null' &&
          !c.loading &&
          c.conversationId != null;
      if (!didBind) {
        dismissNativeMenus();
        nativePicker?.cancel();
        ++epoch;
        replace(c.draft);
        flightId = null;
        attachmentFlight = null;
        viewport.currentState?.reset();
      } else if (attachments.containsKey(former)) {
        attachments[scope] = attachments.remove(former)!;
      }
      former = scope;
      route = branch;
    }
    if (!c.sending &&
        !c.loading &&
        (arriving || !focus.hasFocus || text.text.isEmpty)) {
      replace(c.draft);
    }
    if (c.error != null && c.error != issue) {
      issue = c.error;
      final problem = issue;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && c.error == problem && problem != null && !c.offline) {
          hint(context, problem);
        }
      });
    } else if (c.error == null) {
      issue = null;
    }
    checkTasks();
    setState(() {});
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      c.setActive(true);
    } else if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.hidden) {
      dismissNativeMenus();
      cancelDictation();
      c.setActive(false);
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    widget.preferences.removeListener(_syncAppearance);
    dismissNativeMenus();
    menuTouches.dispose();
    composerGeometry.dispose();
    nativePicker?.cancel();
    attachmentCover?.dispose();
    c.removeListener(sync);
    if (!testing) {
      alerts.dispose();
      c.dispose();
    }
    if (listening) unawaited(speech.cancel());
    ++speechRequest;
    sidebar.removeStatusListener(chrome);
    sidebar.dispose();
    dock.dispose();
    decisionHeight.dispose();
    composerReveal.dispose();
    answering.dispose();
    page.dispose();
    focus.dispose();
    searching.dispose();
    text.dispose();
    query.dispose();
    super.dispose();
  }

  Future<void> _openModel() async {
    if (_modelOverKeyboard) return;
    if (!focus.hasFocus) return chooseModel(context, c);
    setState(() => _modelOverKeyboard = true);
    try {
      await chooseModel(context, c);
    } finally {
      if (mounted) setState(() => _modelOverKeyboard = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final receipt = c.completionReceipt;
    if (receipt != null) {
      bool visible() =>
          mounted &&
          !more &&
          sidebar.isDismissed &&
          ModalRoute.isCurrentOf(context) != false;
      if (visible()) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (visible()) receipt();
        });
      }
    }
    return KeyboardViewport(
      covered: _modelOverKeyboard,
      child: Builder(builder: _page),
    );
  }

  Widget _page(BuildContext context) {
    final safe = MediaQuery.viewPaddingOf(context);
    final screen = MediaQuery.sizeOf(context);
    final inset = MediaQuery.viewInsetsOf(context).bottom;
    final short = screen.height - inset < 400;
    final top =
        safe.top +
        (c.lane == Lane.asta && !more
            ? 91.0
            : short
            ? 50.0
            : 62.5);
    return PopScope(
      canPop: sidebar.isDismissed && !editing && !more,
      onPopInvokedWithResult: (popped, _) {
        if (popped) return;
        if (!sidebar.isDismissed) {
          closeSidebar();
        } else if (editing) {
          dismiss();
        } else if (more) {
          showMain();
        }
      },
      child: Scaffold(
        resizeToAvoidBottomInset: false,
        body: SafeArea(
          top: false,
          bottom: false,
          child: SidebarSwipe(
            progress: sidebar,
            enabled: !editing && !more,
            onStart: dismissNativeMenus,
            open: showHistory,
            close: closeSidebar,
            child: AnimatedBuilder(
              animation: bottomMotion,
              builder: (context, _) {
                final ios = defaultTargetPlatform == TargetPlatform.iOS;
                final dockGap = ios ? 16.0 : 0.0;
                final dockExtent = Dock.layoutHeight + dockGap;
                final pad = math.max(12.0, safe.bottom - (ios ? 22.0 : 16.0));
                // On iOS use one reversible trajectory. For every two points
                // the keyboard moves, surrender at most one point of dock space.
                // A delayed first frame or an interrupted dismissal cannot pull
                // the composer back down while the keyboard is rising.
                final spacing = ios || editing ? 12.5 : 9.0;
                final travel = 2 * (dockExtent + pad - spacing);
                double dockAt(double height) =>
                    (1 - height / travel).clamp(0.0, 1.0);
                final amount = ios
                    ? dockAt(inset)
                    : context.still
                    ? (editing ? 0.0 : 1.0)
                    : dock.value;
                final dockHeight = dockExtent * amount;
                const indicatorTop = 13.0; // Estimated from the screen bottom.
                final lift = ios && safe.bottom > 0
                    ? ((dockGap + indicatorTop - pad) / 2).clamp(0.0, dockGap)
                    : 0.0;
                final foot = spacing + (pad - spacing) * amount;
                final reveal = context.still
                    ? (answering.hasFocus ? 0.0 : 1.0)
                    : composerReveal.value;
                final panelHeight = (more ? 44.0 : composerHeight) * reveal;
                final composerBottom = inset + foot + dockHeight;
                // Only the flying thumbnails look ahead. The rest of the page
                // stays attached to the keyboard's actual presentation frame.
                final incoming = attachmentFlight;
                if (incoming != null) {
                  final target = KeyboardViewport.targetOf(context) ?? inset;
                  final finalDock = ios ? dockAt(target) : 0.0;
                  final destination =
                      target +
                      spacing +
                      (pad + dockExtent - spacing) * finalDock;
                  incoming.keyboardLift = destination - composerBottom;
                  incoming.keyboardTop = inset > 0
                      ? screen.height - inset
                      : double.infinity;
                  incoming.hasKeyboard = target > 0;
                }
                final keyboardLift = math.max(
                  0.0,
                  composerBottom - (dockExtent + pad),
                );
                final lower = composerBottom + panelHeight;
                final room = math.max(56.0, screen.height - top - lower - 6);
                final reserved = more
                    ? 0.0
                    : math.min(room, decisionHeight.value);
                final review = more || c.pending.isNotEmpty || reserved > 0
                    ? null
                    : c.automatedReview;
                final blocked = review == null ? reserved : 32.0;
                final readingBottom = lower + 22 + blocked;
                return Stack(
                  fit: StackFit.expand,
                  children: [
                    HistoryBackdrop(
                      progress: sidebar,
                      body: ClipPath(
                        clipper: ComposerEdge(
                          composerGeometry,
                          composerBottom,
                          blocked,
                          reveal: reveal,
                        ),
                        child: AnimatedBuilder(
                          animation: page,
                          builder: (context, child) {
                            final t = context.still
                                ? 1.0
                                : settle.transform(page.value);
                            return Opacity(
                              opacity: t,
                              child: ImageFiltered(
                                enabled: !IosSurface.available && t < .98,
                                imageFilter: ui.ImageFilter.blur(
                                  sigmaX: (1 - t) * 7,
                                  sigmaY: (1 - t) * 7,
                                ),
                                child: Transform.translate(
                                  offset: pageDirection == 0
                                      ? Offset(0, 9 * (1 - t))
                                      : Offset(pageDirection * 34 * (1 - t), 0),
                                  child: child,
                                ),
                              ),
                            );
                          },
                          child: more
                              ? Explore(
                                  query: query.text,
                                  top: top,
                                  bottom: readingBottom,
                                  c: c,
                                  select: choose,
                                  pin: pin,
                                  workspaces: pickWorkspace,
                                  tasks: tasks,
                                  settings: settings,
                                  history: showHistory,
                                  connect: manageConnection,
                                )
                              : Transcript(
                                  key: viewport,
                                  data: c,
                                  foldWork: widget.preferences.foldWork,
                                  top: top,
                                  bottom: readingBottom,
                                  landing: landing,
                                  flyingId: flightId,
                                  empty: Builder(
                                    builder: (ctx) =>
                                        welcome(ctx, short, keyboardLift),
                                  ),
                                  onTap: dismiss,
                                  onRestore: recover,
                                  // A touch that dismisses the keyboard belongs
                                  // to reading, even if focus changes mid-drag.
                                  onCreate:
                                      sidebar.isDismissed &&
                                          !editing &&
                                          inset <= 0
                                      ? newThread
                                      : null,
                                ),
                        ),
                      ),
                      chrome: [
                        if (IosSurface.available)
                          Positioned(
                            top: 0,
                            left: 0,
                            right: 0,
                            height: safe.top + (short ? 57 : 64),
                            child: iosHeader(context, short),
                          )
                        else if (!hideChatHeader)
                          Positioned(
                            top: 0,
                            left: 0,
                            right: 0,
                            height: safe.top + (short ? 57 : 64),
                            child: const Mist(),
                          ),

                        if (!IosSurface.available ||
                            (c.lane == Lane.asta && !more))
                          Positioned(
                            top: safe.top - 2,
                            left: 18,
                            right: 18,
                            height: short ? 43 : 48,
                            child: header(
                              context,
                              centerOnly: IosSurface.available,
                            ),
                          ),
                        Positioned(
                          key: const ValueKey('sync-notice'),
                          top: top - 6,
                          left: 12,
                          right: 12,
                          child: SyncNotice(
                            visible:
                                !more &&
                                (c.offline || c.cached || c.syncingProgress),
                            offline: c.offline && !c.syncingProgress,
                            progress: c.syncingProgress,
                            onRefresh: c.refresh,
                          ),
                        ),
                        Positioned(
                          key: const ValueKey('persistent-bottom'),
                          bottom: inset + foot,
                          left: 0,
                          right: 0,
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              DecisionCard(
                                data: c,
                                scope: scope,
                                extent: decisionHeight,
                                focus: answering,
                                available: room,
                                hidden: more,
                              ),
                              if (review != null)
                                SizedBox(
                                  height: 32,
                                  child: Center(
                                    child: Text(
                                      review,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        color: context.secondary,
                                        fontSize: 14,
                                      ),
                                    ),
                                  ),
                                ),
                              ClipRect(
                                key: const ValueKey('composer-reveal'),
                                clipBehavior: reveal == 1
                                    ? Clip.none
                                    : Clip.hardEdge,
                                child: Align(
                                  heightFactor: reveal,
                                  alignment: Alignment.bottomCenter,
                                  child: IgnorePointer(
                                    ignoring: reveal < 1,
                                    child: Opacity(
                                      opacity: reveal,
                                      child: Composer(
                                        key: const ValueKey(
                                          'persistent-composer',
                                        ),
                                        searchField: more
                                            ? filter(context)
                                            : null,
                                        onGeometry: (height, radius) =>
                                            composerGeometry.value = (
                                              height,
                                              radius,
                                            ),
                                        controller: text,
                                        focus: focus,
                                        lane: c.lane,
                                        files: photos,
                                        flight: attachmentFlight,
                                        attachmentCover: attachmentCover,
                                        model: displayModel(c, context),
                                        effort: c.model == null
                                            ? ''
                                            : effortLabel(
                                                context,
                                                c.thinking ? c.effort : 'none',
                                              ),
                                        running: c.running,
                                        busy: c.sending || c.stopping,
                                        enabled: c.canSend,
                                        listening: listening,
                                        hasConversation:
                                            c.messages.isNotEmpty ||
                                            c.conversationId != null,
                                        onSubmit: send,
                                        onPick: pick,
                                        onRemove: (index) => setState(() {
                                          attachments[scope] = List.of(photos)
                                            ..removeAt(index);
                                        }),
                                        onPreview: (f) {
                                          if (f.video) {
                                            playVideo(
                                              context,
                                              c,
                                              ChatFile(
                                                name: f.name,
                                                mime: f.mime,
                                                bytes: f.bytes,
                                              ),
                                            );
                                          } else {
                                            openFile(
                                              context,
                                              f.bytes,
                                              f.name,
                                              f.mime,
                                            );
                                          }
                                        },
                                        onModel: c.lane == Lane.asta
                                            ? null
                                            : _openModel,
                                        settleLayout: _modelOverKeyboard,
                                        onStop: c.canStop ? c.stop : null,
                                        onMic: dictate,
                                        onSize: (height) {
                                          if (mounted &&
                                              (composerHeight - height).abs() >
                                                  .1) {
                                            setState(
                                              () => composerHeight = height,
                                            );
                                          }
                                        },
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                              if (ios)
                                SizedBox(height: (dockGap - lift) * amount),
                              ClipRect(
                                key: const ValueKey('persistent-dock'),
                                clipBehavior: amount == 1
                                    ? Clip.none
                                    : Clip.hardEdge,
                                child: Align(
                                  alignment: Alignment.topCenter,
                                  heightFactor: amount,
                                  child: Opacity(
                                    opacity: amount,
                                    child: Dock(
                                      pages: pages,
                                      active: active,
                                      choose: choose,
                                      pin: pin,
                                      waiting: c.tasks.any((t) => t.waiting),
                                    ),
                                  ),
                                ),
                              ),
                              if (ios) SizedBox(height: lift * amount),
                            ],
                          ),
                        ),
                        if (flightId != null && origin != null)
                          MessageFlight(
                            key: ValueKey(flightId),
                            start: origin!,
                            end: landing,
                            text: flightText,
                            settled: () {
                              if (mounted) setState(() => flightId = null);
                            },
                          ),
                      ],
                    ),
                    HistoryGlass(
                      data: c,
                      controller: sidebar,
                      choose: choose,
                      pages: pages,
                      settings: settings,
                      open: open,
                      create: newThread,
                      close: closeSidebar,
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}
