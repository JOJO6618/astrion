part of 'home.dart';

extension _HomeViews on _HomeState {
  Widget filter(BuildContext context) => SizedBox(
    height: 44,
    child: Row(
      children: [
        const SizedBox.square(
          dimension: 44,
          child: WebIcon(CupertinoIcons.search),
        ),
        Expanded(
          child: TextField(
            controller: query,
            focusNode: searching,
            decoration: InputDecoration.collapsed(
              hintText: context.tr('搜索', 'Search'),
            ),
            textAlign: searching.hasFocus ? TextAlign.start : TextAlign.center,
          ),
        ),
        Tap(
          size: 44,
          onTap: query.text.isEmpty ? dictate : query.clear,
          label: context.tr('听写或清除', 'Dictate or clear'),
          child: WebIcon(
            query.text.isEmpty ? CupertinoIcons.mic : CupertinoIcons.xmark,
          ),
        ),
      ],
    ),
  );

  bool get hideChatHeader =>
      defaultTargetPlatform == TargetPlatform.android &&
      c.lane == Lane.chat &&
      !more;

  Widget iosHeader(BuildContext context, bool short) {
    final asta = c.lane == Lane.asta && !more;
    final item = currentThread;
    final display = more || asta
        ? ''
        : c.lane == Lane.agent
        ? workspace
        : c.conversationId == null && c.messages.isEmpty
        ? ''
        : context.tr('聊天', 'Chat');
    final interactions = optionItems(item);
    final modesList = [
      if (c.showChat)
        MenuChoice(
          'chat',
          CupertinoIcons.chat_bubble,
          'Chat',
          selected: c.lane == Lane.chat,
        ),
      MenuChoice(
        'agent',
        Icons.terminal_rounded,
        'Agent',
        selected: c.lane == Lane.agent,
      ),
      MenuChoice(
        'workspace',
        CupertinoIcons.folder,
        context.tr('工作区', 'Workspaces'),
      ),
      MenuChoice(
        'asta',
        CupertinoIcons.burst,
        'Asta',
        selected: c.lane == Lane.asta,
      ),
    ];
    return IosSurface(
      key: menu,
      kind: SurfaceKind.top,
      dark: context.dark,
      tint: context.topTint,
      control: {
        'scope': scope,
        'display': display,
        'title': c.title,
        'short': short,
        'listening': listening,
        'running': c.running,
        'asta': asta,
        'more': more,
        'sidebar': context.tr('侧边栏', 'Sidebar'),
        'voice': context.tr('语音输入', 'Voice input'),
        'options': context.tr('更多操作', 'Options'),
        'settings': context.tr('设置', 'Settings'),
        'modes': context.tr('对话模式', 'Conversation mode'),
        'actions': [for (final item in interactions) item.native],
        'lanes': [for (final item in modesList) item.native],
      },
      onAction: (key) {
        if (!mounted || !sidebar.isDismissed) return;
        switch (key) {
          case 'sidebar':
            showHistory();
          case 'voice':
            dictate();
          case 'options':
            options();
          case 'modes':
            modes();
          case 'chat':
            selectLane(Lane.chat);
          case 'agent':
            choose(TabPage.agent);
          case 'asta':
            choose(TabPage.asta);
          case 'workspace':
            pickWorkspace(fromToolbarMenu: true);
          default:
            if (interactions.any((entry) => entry.id == key)) {
              runOption(key, item, fromToolbarMenu: true);
            }
        }
      },
      transitionBackdrop: (strength) =>
          Mist(transition: true, strength: strength),
      fallback: Stack(
        fit: StackFit.expand,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(18, 0, 18, 18),
            child: Align(
              alignment: Alignment.bottomCenter,
              child: SizedBox(height: 44, child: header(context)),
            ),
          ),
        ],
      ),
    );
  }

  Widget header(BuildContext context, {bool centerOnly = false}) {
    final topBlur = defaultTargetPlatform == TargetPlatform.android
        ? 0.0
        : 19.0;
    final asta = c.lane == Lane.asta && !more;
    final display = more
        ? ''
        : asta
        ? 'Asta'
        : c.lane == Lane.agent
        ? workspace
        : c.conversationId == null && c.messages.isEmpty
        ? ''
        : context.tr('聊天', 'Chat');
    return Stack(
      alignment: Alignment.center,
      clipBehavior: Clip.none,
      children: [
        if (asta && (!IosSurface.available || centerOnly))
          Positioned(
            top: -1,
            child: Tap(
              onTap: settings,
              child: Column(
                children: [
                  Image.asset('assets/lilac.png', width: 55, height: 54),
                  Glass(
                    blur: topBlur,
                    child: const Padding(
                      padding: EdgeInsets.symmetric(
                        vertical: 4,
                        horizontal: 10,
                      ),
                      child: Text(
                        'Asta',
                        style: TextStyle(
                          fontSize: 14,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          )
        else if (!asta && !more && !hideChatHeader)
          Center(
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 101),
              child: Tap(
                label: context.tr('对话模式', 'Conversation mode'),
                onTap: modes,
                child: SizedBox(
                  height: 44,
                  child: Center(
                    child: softSwap(
                      Text(
                        display,
                        key: ValueKey(display),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: const TextStyle(
                          fontSize: 16,
                          fontWeight: FontWeight.w500,
                        ),
                      ),
                      time: context.motion(glide),
                    ),
                  ),
                ),
              ),
            ),
          ),
        if (!centerOnly)
          Align(
            alignment: Alignment.centerLeft,
            child: Tap(
              key: const ValueKey('history'),
              size: 44,
              label: context.tr('侧边栏', 'Sidebar'),
              onTap: showHistory,
              child: Center(
                child: Glass(
                  blur: topBlur,
                  child: SizedBox.square(
                    dimension: 42,
                    child: const Center(
                      child: WebIcon.named('align-left', size: 22),
                    ),
                  ),
                ),
              ),
            ),
          ),
        if (!centerOnly)
          Align(
            alignment: Alignment.centerRight,
            child: menuOpen
                ? const SizedBox.shrink()
                : Glass(
                    key: IosSurface.available ? null : menu,
                    blur: topBlur,
                    child: SizedBox(
                      height: 42,
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (more)
                            Tap(
                              size: 42,
                              label: context.tr('设置', 'Settings'),
                              onTap: settings,
                              child: const WebIcon(
                                CupertinoIcons.gear_alt,
                                size: 22,
                              ),
                            )
                          else ...[
                            Tap(
                              size: 44,
                              label: context.tr('语音输入', 'Voice input'),
                              onTap: dictate,
                              child: WebIcon(
                                CupertinoIcons.waveform,
                                color: listening
                                    ? context.tint
                                    : c.running
                                    ? context.secondary
                                    : context.ink,
                                size: 20,
                              ),
                            ),
                            if (!asta)
                              Tap(
                                label: context.tr('更多操作', 'Options'),
                                size: 47,
                                onTap: options,
                                child: const WebIcon(
                                  CupertinoIcons.ellipsis,
                                  size: 22,
                                ),
                              ),
                          ],
                        ],
                      ),
                    ),
                  ),
          ),
      ],
    );
  }

  void modes() {
    panel<void>(
      context,
      context.tr('对话模式', 'Conversation mode'),
      (ctx) => Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (c.showChat)
            MenuRow(CupertinoIcons.chat_bubble, 'Chat', () {
              Navigator.pop(ctx);
              selectLane(Lane.chat);
            }, selected: c.lane == Lane.chat),
          MenuRow(Icons.terminal_rounded, 'Agent', () {
            Navigator.pop(ctx);
            choose(TabPage.agent);
          }, selected: c.lane == Lane.agent),
          MenuRow(
            CupertinoIcons.folder,
            context.tr('工作区', 'Workspaces'),
            () {
              Navigator.pop(ctx);
              pickWorkspace();
            },
            value: workspace,
            arrow: true,
          ),
          MenuRow(CupertinoIcons.burst, 'Asta', () {
            Navigator.pop(ctx);
            choose(TabPage.asta);
          }, selected: c.lane == Lane.asta),
        ],
      ),
    );
  }

  Widget _taskGlass({required Widget child}) {
    final cover = attachmentCover;
    if (cover == null) {
      return Glass(radius: 19, opacity: 1, blur: 0, child: child);
    }
    final flight = attachmentFlight;
    // Keep the moving rear cards out of the native glass backdrop.
    return DecoratedBox(
      decoration: BoxDecoration(
        color: context.cell,
        borderRadius: BorderRadius.circular(19),
      ),
      child: ListenableBuilder(
        listenable: Listenable.merge([cover.taskCovered, flight?.animation]),
        builder: (_, content) => Glass(
          key: cover.taskKey,
          radius: 19,
          opacity: 1,
          suspendNative:
              cover.taskCovered.value || flight?.keepTaskCovered == true,
          child: content!,
        ),
        child: child,
      ),
    );
  }

  Widget welcome(BuildContext context, bool short, double keyboardLift) {
    if (c.error != null) {
      return Center(
        child: SingleChildScrollView(
          child: Padding(
            padding: const EdgeInsets.all(32),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  c.error!,
                  textAlign: TextAlign.center,
                  maxLines: 4,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: context.secondary),
                ),
                TextButton(
                  onPressed: c.refresh,
                  child: Text(context.tr('重试', 'Retry')),
                ),
              ],
            ),
          ),
        ),
      );
    }
    if (c.lane == Lane.asta && !c.astaEnabled) {
      return Center(
        child: FilledButton(
          onPressed: () async {
            if (await confirm(
                  context,
                  context.tr('开启 Asta？', 'Enable Asta?'),
                  context.tr(
                    '将在连接的电脑上启用 Asta。',
                    'This enables Asta on the connected computer.',
                  ),
                  context.tr('开启', 'Enable'),
                ) &&
                mounted) {
              await c.setAstaEnabled(true);
            }
          },
          child: Text(context.tr('开启 Asta', 'Enable Asta')),
        ),
      );
    }
    final agent = c.lane == Lane.agent;
    final selected = agent && c.workspaceId != null
        ? c.workspaces.where((w) => w.id == c.workspaceId).firstOrNull
        : null;
    final tasks = _welcomeActivity(c.visibleTasks);
    final wheel = !short && tasks.length > 3;
    final heading = Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (c.lane == Lane.asta) ...[
          if (!short) const Text('Asta', style: WelcomeMessage.headingStyle),
          Text(
            DateTime.now().hour < 5
                ? context.tr('是什么让您难以入眠？', 'What’s on your mind?')
                : context.tr('今天想聊聊什么？', 'What’s on your mind?'),
            style: WelcomeMessage.questionStyle(context),
          ),
        ] else
          WelcomeMessage(
            choice: welcomePicker.forPage(c.welcomeOwner, agent: agent),
            name: c.welcomeName,
            short: short,
            workspace: selected?.name,
            chat: !agent,
            onPickWorkspace: agent || c.showChat
                ? () {
                    dismiss();
                    workspacesSheet(
                      context,
                      c,
                      showMain,
                      fromWelcome: c.conversationId == null,
                    );
                  }
                : null,
          ),
      ],
    );
    final deck = _WelcomeTasks(
      key: ObjectKey(c.welcomeOwner),
      tasks: tasks,
      editing: editing,
      short: short,
      lift: keyboardLift,
      dock: dock.value,
      open: open,
      glass: _taskGlass,
    );
    // Keep the same deck state when the live count crosses three.
    return LayoutBuilder(
      builder: (context, bounds) {
        return Center(
          child: SingleChildScrollView(
            physics: const ClampingScrollPhysics(),
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: wheel ? bounds.maxHeight : double.infinity,
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  heading,
                  Flexible(child: deck),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}
