part of 'home.dart';

extension _HomeActions on _HomeState {
  Future<void> initializeAlerts() async {
    try {
      final enabled = await alerts.start(widget.remote, (thread) {
        if (!mounted) return;
        Navigator.of(context).popUntil((route) => route.isFirst);
        open(thread);
      });
      change(() => ready = enabled);
    } on PlatformException {
      change(() => ready = false);
    }
  }

  void checkTasks() {
    if (!testing) alerts.update(c.tasks);
    final previous = states;
    states = {
      for (final task in c.tasks)
        task.id: task.waiting ? 'waiting' : task.status,
    };
    if (previous == null || c.tasks.isEmpty) return;
    for (final next in c.tasks) {
      if (next.conversationId == c.conversationId &&
          next.lane == c.lane &&
          !more &&
          sidebar.isDismissed) {
        continue;
      }
      final prior = previous[next.id];
      if (prior == states![next.id]) continue;
      if (!next.waiting &&
          (next.running ||
              prior == null ||
              !{
                'pending',
                'running',
                'cancel_requested',
                'waiting',
              }.contains(prior))) {
        continue;
      }
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted ||
            states?[next.id] != (next.waiting ? 'waiting' : next.status)) {
          return;
        }
        final failed = next.status == 'failed';
        hint(
          context,
          next.waiting
              ? context.tr('需要你确认', 'Needs your input')
              : failed
              ? context.tr('任务失败', 'Task failed')
              : context.tr('任务已结束', 'Task ended'),
          symbol: next.waiting
              ? 'message-circle-question-mark'
              : failed
              ? 'circle-alert'
              : 'check',
          detail: next.title,
          warning: failed,
          onOpen: () {
            if (!mounted) return;
            Navigator.of(context).popUntil((route) => route.isFirst);
            open(next.thread);
          },
        );
      });
      break;
    }
  }

  Future<void> manageConnection() async {
    dismiss();
    if (c.remote.deviceId == 'host') {
      final ok = await confirm(
        context,
        context.tr('退出登录？', 'Sign out?'),
        context.tr(
          '本机保存的登录信息、对话缓存和草稿都将清除。电脑上的记录会保留。',
          'This clears saved sessions, drafts and chats on this phone. Chats remain on your computer.',
        ),
        context.tr('退出登录', 'Sign out'),
        danger: true,
      );
      if (!ok || !mounted) return;
    }
    widget.disconnect();
  }

  void settings({bool fromToolbarMenu = false}) {
    dismiss(keepMenu: fromToolbarMenu);
    settingsSheet(context, c, widget.preferences, manageConnection, ready, (
      value,
    ) async {
      final allowed = await alerts.enable(value);
      if (!mounted) return false;
      change(() => ready = allowed);
      if (value && !allowed) {
        hint(
          context,
          context.tr('请在系统设置中允许通知', 'Allow notifications in system settings.'),
        );
      }
      return allowed;
    });
  }

  void dismiss({bool keepMenu = false}) {
    // The toolbar already dismissed its menu before dispatching this action.
    if (!keepMenu) dismissNativeMenus();
    focus.unfocus();
    searching.unfocus();
    answering.unfocus();
  }

  void showHistory() {
    cancelDictation();
    dismiss();
    sidebar.animateTo(
      1,
      duration: context.motion(const Duration(milliseconds: 345)),
      curve: drift,
    );
    unawaited(c.refreshSidebar(query: c.sidebarQuery));
  }

  void closeSidebar() {
    if (!sidebar.isDismissed) {
      sidebar.animateBack(
        0,
        duration: context.motion(const Duration(milliseconds: 335)),
        curve: Curves.easeOutCubic,
      );
    }
  }

  void showMain({int direction = 0}) {
    pageDirection = direction;
    dismiss();
    closeSidebar();
    cancelDictation();
    if (more) query.clear();
    change(() {
      more = false;
      flightId = null;
    });
    if (!context.still) page.forward(from: 0);
  }

  void choose(TabPage tab) {
    final direction = (pages.indexOf(tab) - pages.indexOf(active)).sign;
    if (tab == TabPage.more) {
      pageDirection = direction;
      dismiss();
      closeSidebar();
      cancelDictation();
      query.clear();
      change(() {
        more = true;
        flightId = null;
      });
      if (!context.still) page.forward(from: 0);
      return;
    }
    final dest = switch (tab) {
      TabPage.asta => Lane.asta,
      TabPage.agent => Lane.agent,
      TabPage.home when !agentTab => c.homeLane,
      _ => Lane.chat,
    };
    selectLane(dest, direction: direction);
  }

  void selectLane(Lane dest, {int direction = 0}) {
    if (dest == c.lane && !more && sidebar.isDismissed) {
      viewport.currentState?.reveal();
      return;
    }
    showMain(direction: direction);
    if (dest != c.lane) unawaited(c.switchLane(dest));
  }

  Future<void> pin(Rect? source) async {
    final value = !widget.preferences.pinned;
    final action = value
        ? context.tr('固定到标签栏', 'Pin to tab bar')
        : context.tr('取消固定', 'Unpin');
    final items = [MenuChoice('pin', CupertinoIcons.pin, action)];
    final chosen = await (IosSurface.available
        ? nativeMenu(context, source, items, title: 'Agent')
        : panel<String>(context, 'Agent', (ctx) => menuChoices(ctx, items)));
    if (chosen == 'pin' && mounted) await widget.preferences.change(pin: value);
  }

  void tasks({bool fromToolbarMenu = false}) {
    dismiss(keepMenu: fromToolbarMenu);
    activitySheet(context, c, open);
  }

  void pickWorkspace({bool fromToolbarMenu = false}) {
    dismiss(keepMenu: fromToolbarMenu);
    workspacesSheet(context, c, showMain);
  }

  void open(ThreadInfo item) {
    showMain();
    unawaited(c.open(item));
  }

  Future<void> newThread() async {
    final exitAsta = c.lane == Lane.asta;
    showMain();
    if (exitAsta) await c.switchLane(c.showChat ? Lane.chat : Lane.agent);
    if (!mounted) return;
    final future = c.newThread();
    if (mounted) focus.requestFocus();
    await future;
  }

  void send(Rect? from) {
    if (!c.canSend) return;
    final message = text.text;
    final files = photos;
    if (message.trim().isEmpty && files.isEmpty) return;
    cancelDictation();
    unawaited(c.send(message, files: files));
    if (!c.sending) return;
    final last = c.messages.lastOrNull;
    replace('');
    dismiss();
    viewport.currentState?.reveal(animated: false);
    if (context.vibrates) HapticFeedback.lightImpact();
    change(() {
      attachments.remove(scope);
      if (from != null &&
          message.trim().isNotEmpty &&
          last?.optimistic == true &&
          !context.still) {
        flightText = message;
        flightId = last!.id;
        origin = from;
      }
    });
  }

  void recover() {
    final files = c.failedFiles;
    if (exceedsAttachmentLimit(c.lane, [...photos, ...files]) ||
        text.text.isNotEmpty) {
      hint(
        context,
        context.tr(
          '请先保存当前草稿，再撤回消息',
          'Save the current draft before restoring this message',
        ),
      );
      return;
    }
    if (files.isNotEmpty) {
      change(() => attachments[scope] = [...photos, ...files]);
    }
    c.discardFailed();
    replace(c.draft);
    focus.requestFocus();
  }

  Future<void> previewPickedFile(PickedFile file) async {
    if (file.video) return playVideo(context, c, file.pending);
    final id = epoch;
    try {
      final bytes = await file.original();
      if (mounted && id == epoch) {
        openFile(context, bytes, file.name, file.mime);
      }
    } catch (_) {
      if (mounted && id == epoch) {
        hint(
          context,
          context.tr('无法读取，请重新选择', 'Couldn’t open this item. Try again.'),
        );
      }
    }
  }

  Future<void> pick(Rect anchor, Rect? Function() currentAnchor) async {
    final id = epoch;
    final remain = c.lane == Lane.chat ? 9 - photos.length : null;
    if (remain != null && remain <= 0) {
      hint(context, context.tr('最多九个附件', 'Up to nine attachments'));
      return;
    }
    cancelDictation();
    AttachmentFlight? incoming;
    final selected = await pickAttachments(
      context,
      anchor: anchor,
      source: widget.attachmentSource,
      nativePicker: nativePicker,
      cover: attachmentCover,
      onFlight: (flight) => incoming = flight,
      currentAnchor: currentAnchor,
      existing: photos,
      remaining: remain,
      mediaOnly: c.lane == Lane.chat,
    );
    if (!mounted || id != epoch || selected.isEmpty) return;
    final flight = incoming;
    change(() {
      attachmentFlight = flight;
      attachments[scope] = [...photos, ...selected];
    });
    focus.requestFocus();
    if (flight == null) return;
    await flight.finished;
    if (mounted && attachmentFlight == flight) {
      change(() => attachmentFlight = null);
    }
  }

  void cancelDictation() {
    speechRequest++;
    if (listening || dictating) {
      unawaited(speech.cancel());
      change(() {
        listening = false;
        dictating = false;
      });
    }
  }

  Future<void> dictate() async {
    if (listening) {
      await speech.stop();
      change(() => listening = false);
      return;
    }
    if (dictating) return;
    dictating = true;
    final id = ++speechRequest;
    final target = more ? query : text;
    final selection = target.selection;
    final initial = target.text;
    final lead = selection.isValid ? selection.textBefore(initial) : initial;
    final trail = selection.isValid ? selection.textAfter(initial) : '';
    final language = context.zh ? 'zh_CN' : 'en_US';
    try {
      final available = await speech.initialize(
        onStatus: (status) {
          if (status == 'done' || status == 'notListening') {
            change(() => listening = false);
          }
        },
        onError: (error) {
          if (!mounted || !listening) return;
          change(() => listening = false);
          hint(
            context,
            context.tr(
              '听写已停止，请检查麦克风权限',
              'Dictation stopped. Check microphone access.',
            ),
          );
        },
      );
      if (!mounted || id != speechRequest) return;
      if (!available) throw StateError('Unavailable');
      change(() => listening = true);
      await speech.listen(
        onResult: (result) {
          if (!mounted || speechRequest != id) return;
          final words = lead + result.recognizedWords;
          target.value = TextEditingValue(
            text: words + trail,
            selection: TextSelection.collapsed(offset: words.length),
          );
          if (result.finalResult) change(() => listening = false);
        },
        listenOptions: SpeechListenOptions(
          localeId: language,
          listenMode: ListenMode.dictation,
          partialResults: true,
        ),
      );
    } catch (_) {
      if (mounted && id == speechRequest) {
        change(() => listening = false);
        hint(
          context,
          context.tr(
            '无法听写，请检查系统语音和麦克风权限',
            'Check speech recognition and microphone access.',
          ),
        );
      }
    } finally {
      if (id == speechRequest) dictating = false;
    }
  }

  ThreadInfo? get currentThread {
    final id = c.conversationId;
    if (id == null) return null;
    final current = c.history.where((t) => t.id == id).firstOrNull;
    if (current != null || c.lane == Lane.asta) return current;
    final item = ThreadInfo(
      id: id,
      title: c.title,
      lane: c.lane,
      workspaceId: c.lane == Lane.agent ? c.workspaceId : null,
      running: c.running,
    );
    return c.isPinned(item) ? item : null;
  }

  List<MenuChoice> optionItems(ThreadInfo? item) => [
    MenuChoice(
      'new',
      CupertinoIcons.square_pencil,
      context.tr('新聊天', 'New chat'),
    ),
    if (hideChatHeader)
      MenuChoice(
        'modes',
        CupertinoIcons.chat_bubble,
        context.tr('对话模式', 'Conversation mode'),
      ),
    if (c.messages.isNotEmpty) ...[
      MenuChoice(
        'share',
        CupertinoIcons.share,
        context.tr('分享', 'Share'),
        divider: true,
      ),
      MenuChoice(
        'find',
        CupertinoIcons.search,
        context.tr('在聊天中查找', 'Find in chat'),
      ),
    ],
    if (c.lane != Lane.asta)
      MenuChoice(
        'model',
        CupertinoIcons.slider_horizontal_3,
        context.tr('模型与推理', 'Model'),
      ),
    if (c.lane == Lane.agent)
      MenuChoice(
        'controls',
        CupertinoIcons.shield,
        context.tr('权限与执行环境', 'Permissions & execution'),
        systemIcon: 'shield',
      ),
    if (c.lane != Lane.asta)
      MenuChoice(
        'context',
        CupertinoIcons.chart_pie,
        contextMenuTitle(context, c),
        systemIcon: 'chart.pie',
      ),
    if (c.lane == Lane.agent)
      MenuChoice(
        'workspace',
        CupertinoIcons.folder,
        context.tr('切换工作区', 'Workspaces'),
      ),
    if (c.lane == Lane.chat && !c.running)
      MenuChoice(
        'network',
        CupertinoIcons.globe,
        context.tr('联网搜索', 'Search the web'),
        selected: c.network,
      ),
    if (item != null && c.lane == Lane.chat)
      MenuChoice('rename', CupertinoIcons.pencil, context.tr('重命名', 'Rename')),
    MenuChoice('tasks', CupertinoIcons.clock, context.tr('任务动态', 'Activity')),
    MenuChoice(
      'settings',
      CupertinoIcons.gear_alt,
      context.tr('设置', 'Settings'),
    ),
    if (item != null && !c.running)
      MenuChoice(
        'delete',
        CupertinoIcons.trash,
        context.tr('删除', 'Delete'),
        danger: true,
      ),
  ];

  Future<void> options() async {
    final source = bounds(menu);
    if (source == null || menuOpen) return;
    final item = currentThread;
    final owner = c.modelOwner;
    final items = optionItems(item);
    if (!IosSurface.available) change(() => menuOpen = true);
    final choice = await (IosSurface.available
        ? nativeMenu(
            context,
            Rect.fromLTWH(source.right - 65, source.bottom - 60, 44, 44),
            items,
            title: c.title,
          )
        : cornerMenu<String>(
            context,
            c.title,
            source,
            (ctx) => menuChoices(ctx, items),
          ).whenComplete(() => change(() => menuOpen = false)));
    if (mounted && identical(c.modelOwner, owner)) {
      await runOption(choice, item);
    }
  }

  Future<void> runOption(
    String? choice,
    ThreadInfo? item, {
    bool fromToolbarMenu = false,
  }) async {
    switch (choice) {
      case 'new':
        await newThread();
      case 'modes':
        modes();
      case 'share':
        shareText(
          context,
          c.messages
              .where(
                (m) =>
                    m.text.isNotEmpty && {'user', 'assistant'}.contains(m.role),
              )
              .map((m) => m.text)
              .join('\n\n'),
        );
      case 'find':
        find();
      case 'model':
        await _openModel();
      case 'controls':
        await conversationControls(context, c);
      case 'context':
        await contextDetails(context, c);
      case 'workspace':
        pickWorkspace(fromToolbarMenu: fromToolbarMenu);
      case 'network':
        await c.setNetwork(!c.network);
      case 'tasks':
        tasks(fromToolbarMenu: fromToolbarMenu);
      case 'settings':
        settings(fromToolbarMenu: fromToolbarMenu);
      case 'rename':
        if (item != null) {
          final name = await inputText(
            context,
            context.tr('重命名', 'Rename'),
            item.title,
            short: true,
          );
          if (mounted && name != null) await c.rename(item, name);
        }
      case 'delete':
        if (item != null &&
            await confirm(
              context,
              context.tr('删除对话？', 'Delete chat?'),
              item.title,
              context.tr('删除', 'Delete'),
              danger: true,
            ) &&
            mounted) {
          await c.delete(item);
        }
    }
  }

  void find() {
    var q = '';
    panel<void>(
      context,
      context.tr('在聊天中查找', 'Find in chat'),
      (ctx) => StatefulBuilder(
        builder: (ctx, update) {
          final hits = c.messages
              .where((m) => q.isNotEmpty && m.text.toLowerCase().contains(q))
              .toList();
          return Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                CupertinoSearchTextField(
                  autofocus: true,
                  placeholder: context.tr('搜索', 'Search'),
                  onChanged: (s) => update(() => q = s.toLowerCase().trim()),
                ),
                if (q.isNotEmpty && hits.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(28),
                    child: Text(context.tr('没有找到相关消息', 'No matches')),
                  ),
                Flexible(
                  child: ListView.builder(
                    shrinkWrap: true,
                    itemCount: hits.length,
                    itemBuilder: (ctx, i) {
                      final t = hits[i].text;
                      final offset = t.toLowerCase().indexOf(q);
                      return ListTile(
                        title: Text(
                          t.substring(math.max(0, offset - 22)),
                          maxLines: 3,
                          overflow: TextOverflow.ellipsis,
                        ),
                        onTap: () => panel<void>(
                          ctx,
                          context.tr('消息', 'Message'),
                          (p) => SingleChildScrollView(
                            padding: const EdgeInsets.all(20),
                            child: SelectableText(t),
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}
