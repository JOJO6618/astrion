part of 'connect_gate.dart';

class _Devices extends StatelessWidget {
  const _Devices({
    required this.session,
    required this.run,
    required this.busy,
    required this.cancel,
    required this.signOut,
  });
  final VoidCallback cancel;
  final VoidCallback signOut;
  final RemoteSession session;
  final Future<void> Function(Future<void> Function()) run;
  final bool busy;

  Future<void> _enroll(BuildContext context) async {
    String? code;
    await run(() async {
      code = await session.enroll();
    });
    if (!context.mounted || code == null) return;
    await panel(
      context,
      context.tr('配对新电脑', 'Pair a computer'),
      (_) => _Enrollment(code!, Uri.parse(session.origin).authority),
    );
    if (context.mounted && session.step == ConnectStep.devices) {
      await run(session.refresh);
    }
  }

  Future<void> _confirm(BuildContext context, RemoteDevice device) async {
    final result = await panel<bool>(
      context,
      context.tr('核对设备指纹', 'Verify fingerprint'),
      (context) => SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(24, 14, 24, 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              device.name,
              style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 22),
            ),
            const SizedBox(height: 10),
            Text(
              context.tr(
                '请逐字核对电脑上显示的指纹。只有两端完全一致时才能确认配对。',
                'Compare every character with the fingerprint on your computer. Only pair if they match exactly.',
              ),
              style: TextStyle(
                height: 1.45,
                color: context.secondary,
                fontSize: 16,
              ),
            ),
            const SizedBox(height: 20),
            SelectableText(
              device.fingerprint,
              style: const TextStyle(
                fontFamily: 'monospace',
                fontSize: 18,
                height: 1.45,
                letterSpacing: .15,
              ),
            ),
            const SizedBox(height: 26),
            _Primary(
              context.tr('指纹一致，确认配对', 'Fingerprints match. Pair'),
              () => Navigator.of(context).pop(true),
            ),
          ],
        ),
      ),
    );
    if (result == true &&
        context.mounted &&
        session.step == ConnectStep.devices) {
      await run(() => session.approve(device));
    }
  }

  Widget _row(BuildContext context, RemoteDevice device) {
    final pending = !device.approved;
    final canOpen = pending || device.available;
    final status = pending
        ? context.tr('核对指纹', 'Verify fingerprint')
        : device.kind != 'host'
        ? context.tr('独立设备', 'Runner')
        : device.online
        ? context.tr('在线', 'Online')
        : context.tr('离线', 'Offline');
    return Tap(
      scale: .977,
      onTap: busy
          ? null
          : !canOpen
          ? () => hint(
              context,
              device.kind != 'host'
                  ? context.tr(
                      '独立设备未运行对话服务',
                      'Runners do not host conversations.',
                    )
                  : context.tr(
                      '请在电脑上打开 Astrion',
                      'Open Astrion on your computer.',
                    ),
            )
          : pending
          ? () => _confirm(context, device)
          : () => run(() => session.open(device)),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 15),
        child: Row(
          children: [
            SizedBox.square(
              dimension: 43,
              child: Center(
                child: WebIcon(
                  device.kind == 'host'
                      ? CupertinoIcons.desktopcomputer
                      : CupertinoIcons.chevron_left_slash_chevron_right,
                  size: 28,
                  color: canOpen ? context.ink : context.quiet,
                ),
              ),
            ),
            const SizedBox(width: 13),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    device.name,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 17,
                      height: 1.24,
                      fontWeight: FontWeight.w500,
                      letterSpacing: -.25,
                    ),
                  ),
                  const SizedBox(height: 3),
                  Text(
                    status,
                    style: TextStyle(
                      fontSize: 14,
                      color: pending ? context.tint : context.secondary,
                    ),
                  ),
                ],
              ),
            ),
            if (canOpen)
              WebIcon(
                CupertinoIcons.chevron_right,
                size: 17,
                color: context.quiet,
              ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => Center(
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 540),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(24, 9, 14, 4),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    session.account,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 15, color: context.secondary),
                  ),
                ),
                Tap(
                  onTap: busy ? null : () => run(session.refresh),
                  size: 46,
                  label: context.tr('刷新设备', 'Refresh computers'),
                  child: Center(
                    child: busy
                        ? const WaitPulse()
                        : const WebIcon(CupertinoIcons.refresh, size: 22),
                  ),
                ),
                Tap(
                  onTap: busy ? cancel : () => _enroll(context),
                  size: 46,
                  haptic: true,
                  label: busy
                      ? context.tr('取消', 'Cancel')
                      : context.tr('配对新电脑', 'Pair a computer'),
                  child: Center(
                    child: Glass(
                      child: SizedBox.square(
                        dimension: 40,
                        child: WebIcon(
                          busy ? CupertinoIcons.xmark : CupertinoIcons.plus,
                          size: 21,
                        ),
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          Expanded(
            child: PullRefresh(
              onRefresh: () => run(session.refresh),
              child: ListView(
                padding: const EdgeInsets.fromLTRB(24, 19, 24, 20),
                physics: const AlwaysScrollableScrollPhysics(),
                children: [
                  Text(
                    context.tr('选择电脑', 'Your computers'),
                    style: const TextStyle(
                      fontSize: 30,
                      fontWeight: FontWeight.w600,
                      letterSpacing: -1,
                      height: 1.21,
                    ),
                  ),
                  const SizedBox(height: 8),
                  Text(
                    Uri.parse(session.origin).authority,
                    style: TextStyle(color: context.secondary, fontSize: 15),
                  ),
                  const SizedBox(height: 19),
                  if (session.devices.isEmpty) ...[
                    SizedBox(height: MediaQuery.sizeOf(context).height * .12),
                    const WebIcon(CupertinoIcons.desktopcomputer, size: 44),
                    const SizedBox(height: 18),
                    Text(
                      context.tr('还没有配对的电脑', 'No paired computers'),
                      textAlign: TextAlign.center,
                      style: const TextStyle(
                        fontSize: 19,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(height: 12),
                    Text(
                      context.tr(
                        '配对后，就能在手机上继续电脑里的对话。',
                        'Pair a computer to continue its conversations on your phone.',
                      ),
                      textAlign: TextAlign.center,
                      style: TextStyle(
                        color: context.secondary,
                        fontSize: 15,
                        height: 1.4,
                      ),
                    ),
                    const SizedBox(height: 24),
                    _Primary(
                      context.tr('配对新电脑', 'Pair a computer'),
                      busy ? null : () => _enroll(context),
                    ),
                  ] else
                    for (final device in session.devices)
                      KeyedSubtree(
                        key: ValueKey(device.id),
                        child: _row(context, device),
                      ),
                ],
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: Tap(
              scale: .98,
              onTap: busy ? null : signOut,
              child: SizedBox(
                height: 48,
                child: Center(
                  child: Text(
                    context.tr('退出登录', 'Sign out'),
                    style: TextStyle(fontSize: 15, color: context.secondary),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}

class _Enrollment extends StatefulWidget {
  const _Enrollment(this.code, this.server);
  final String code, server;

  @override
  State<_Enrollment> createState() => _EnrollmentState();
}

class _EnrollmentState extends State<_Enrollment> {
  final deadline = DateTime.now().add(const Duration(minutes: 5));
  late final Timer timer;
  bool copied = false;
  int seconds = 300;

  @override
  void initState() {
    super.initState();
    timer = Timer.periodic(const Duration(seconds: 1), (timer) {
      setState(
        () => seconds = deadline
            .difference(DateTime.now())
            .inSeconds
            .clamp(0, 300),
      );
      if (seconds == 0) timer.cancel();
    });
  }

  @override
  void dispose() {
    timer.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: widget.code));
    if (mounted) setState(() => copied = true);
  }

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.fromLTRB(24, 14, 24, 12),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          context.tr(
            '在电脑上打开 Astrion 的「设置 → 系统 → 远程控制」，选择「配对中转」。输入下方地址和配对码，再返回设备列表核对指纹。',
            'On your computer, open Astrion Settings → System → Remote control. Pair a Relay using the address and code below, then return here to verify the fingerprint.',
          ),
          style: TextStyle(height: 1.5, fontSize: 16, color: context.secondary),
        ),
        const SizedBox(height: 16),
        SelectableText(
          widget.server,
          style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 17),
        ),
        const SizedBox(height: 22),
        Text(
          seconds == 0
              ? context.tr(
                  '配对码已过期，请重新生成',
                  'Code expired. Request another code.',
                )
              : '${context.tr("配对码", "Pairing code")}    ${seconds ~/ 60}:${(seconds % 60).toString().padLeft(2, '0')}',
          style: TextStyle(
            color: context.secondary,
            fontSize: 14,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
        const SizedBox(height: 8),
        SelectableText(
          seconds == 0 ? '' : widget.code,
          style: const TextStyle(
            fontFamily: 'monospace',
            fontSize: 18,
            height: 1.45,
          ),
        ),
        const SizedBox(height: 24),
        _Primary(
          copied
              ? context.tr('已复制', 'Copied')
              : context.tr('复制配对码', 'Copy code'),
          seconds == 0 ? null : _copy,
        ),
      ],
    ),
  );
}
