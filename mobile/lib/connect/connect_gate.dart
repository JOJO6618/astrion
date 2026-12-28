import 'dart:async';
import 'dart:convert';

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../network/remote.dart';
import '../ui/style.dart';
import 'session_store.dart';

part 'credentials.dart';
part 'devices.dart';

typedef ConnectedBuilder =
    Widget Function(
      BuildContext context,
      Remote remote,
      VoidCallback disconnect,
    );

/// Restore the encrypted local view first. Remote verifies the exact device
/// before allowing any call, and detaches this tree if access was revoked.
class ConnectGate extends StatefulWidget {
  const ConnectGate({super.key, required this.builder});
  final ConnectedBuilder builder;

  @override
  State<ConnectGate> createState() => _ConnectGateState();
}

class _ConnectGateState extends State<ConnectGate> with WidgetsBindingObserver {
  late RemoteSession session;
  final address = TextEditingController();
  bool busy = false;
  bool refreshing = false;
  bool resumed = true;
  bool restored = false;
  bool signingOut = false;
  Timer? refreshTimer;

  @override
  void initState() {
    super.initState();
    session = foregroundSession(_expired);
    final binding = WidgetsBinding.instance;
    binding.addObserver(this);
    resumed =
        binding.lifecycleState == AppLifecycleState.resumed ||
        binding.lifecycleState == null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _restoreIfVisible();
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    refreshTimer?.cancel();
    session.dispose();
    address.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    resumed = state == AppLifecycleState.resumed;
    _restoreIfVisible();
    if (resumed && session.step == ConnectStep.devices) _checkDevices();
  }

  void _restoreIfVisible() {
    // iOS may launch the process solely to run a background refresh.
    // Only the headless, read-only client should touch the Host in that case.
    if (!mounted || !resumed || restored) return;
    restored = true;
    _run(_restore);
  }

  Future<void> _restore() async {
    final owner = session;
    final saved = await readSession();
    if (!mounted || owner != session || saved == null) return;
    final server = jsonDecode(saved)['origin'];
    if (server is! String) return;
    address.text = Uri.parse(serverOrigin(server)).authority;
    if (session.restoreCached(saved) != null) return;
    await session.connect(address.text, resume: saved);
  }

  void _note(String message) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) hint(context, message);
    });
  }

  void _expired() {
    if (!mounted) return;
    Navigator.of(context).popUntil((route) => route.isFirst);
    setState(() {});
    _note(context.tr('登录已过期，请重新连接', 'Your session expired. Please reconnect.'));
    if (session.relay) _checkDevices();
  }

  void _storageWarning(Object error) {
    // Show actionable system status, never the native exception string. The
    // latter may contain a secure storage key or another implementation detail.
    final status = error is PlatformException && error.details is int
        ? error.details as int
        : null;
    final message = switch (status) {
      -34018 => context.tr(
        '此安装包没有钥匙串权限，无法读取或保存登录状态',
        'This build lacks Keychain access and cannot restore or save sign-in.',
      ),
      -25308 => context.tr(
        '钥匙串已锁定，请解锁设备后重试',
        'Keychain is locked. Unlock your device and try again.',
      ),
      _ => context.tr(
        '系统安全存储不可用，无法读取或保存登录状态',
        'Secure storage unavailable. Sign-in may not be restored or saved.',
      ),
    };
    _note(status == null ? message : '$message ($status)');
  }

  Future<void> _run(Future<void> Function() action) async {
    if (busy || !mounted) return;
    final owner = session;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => busy = true);
    try {
      await action();
      await owner.saved;
      if (mounted && owner == session && owner.storageError != null) {
        _storageWarning(owner.storageError!);
      }
    } on PlatformException catch (error) {
      if (mounted && owner == session) _storageWarning(error);
    } on MissingPluginException catch (error) {
      if (mounted && owner == session) _storageWarning(error);
    } on RemoteError catch (error) {
      if (!mounted || owner != session) return;
      final message = switch (error.status) {
        401 || 403 when session.step == ConnectStep.hostPassword => context.tr(
          '电脑密码错误或登录已失效',
          'Check the computer password or reconnect.',
        ),
        400 ||
        401 ||
        403 when session.step == ConnectStep.account => context.tr(
          '请检查账号、密码和邀请码',
          'Check the account, password and invitation.',
        ),
        404 when session.step == ConnectStep.server => context.tr(
          '此地址未提供 Astrion Remote 服务',
          'No Astrion Remote service at this address.',
        ),
        429 => context.tr(
          '请求过于频繁，请稍后再试',
          'Too many requests. Try again later.',
        ),
        _ => error.message,
      };
      _note(message);
    } catch (_) {
      if (mounted && owner == session) {
        _note(
          context.tr(
            '无法恢复连接，请重新登录',
            'Could not restore the connection. Please sign in again.',
          ),
        );
      }
    } finally {
      if (mounted && owner == session) {
        setState(() {
          busy = false;
        });
        _refreshLater();
      }
    }
  }

  void _refreshLater() {
    refreshTimer?.cancel();
    if (session.step == ConnectStep.devices) {
      final awaiting =
          session.devices.isEmpty ||
          session.devices.any((d) => !d.online || !d.approved);
      refreshTimer = Timer(Duration(seconds: awaiting ? 4 : 14), _checkDevices);
    }
  }

  Future<void> _checkDevices() async {
    if (!mounted ||
        session.step != ConnectStep.devices ||
        busy ||
        refreshing ||
        !resumed) {
      return;
    }
    refreshing = true;
    try {
      await session.refresh();
    } catch (_) {
      // Passive refresh keeps the previous list. User-initiated refresh
      // presents the actual error, and /open independently verifies liveness.
    } finally {
      refreshing = false;
      if (mounted) {
        setState(() {});
        _refreshLater();
      }
    }
  }

  void _disconnect() {
    if (!mounted) return;
    if (!session.relay) {
      _signOut();
      return;
    }
    session.disconnect();
    setState(() {});
    _checkDevices();
  }

  void _signOut() {
    _run(() async {
      signingOut = true;
      try {
        await session.logout();
      } finally {
        try {
          await clearSavedSessions();
        } catch (_) {
          throw RemoteError(
            0,
            mounted
                ? context.tr(
                    '未能清除本地登录数据，请检查系统安全存储',
                    'Could not clear local sign-in data. Check secure storage.',
                  )
                : 'Secure storage unavailable',
          );
        } finally {
          signingOut = false;
        }
      }
    });
  }

  void _back() {
    if (signingOut) return;
    if (busy) {
      // Retire this attempt before a retry against the same address.
      refreshTimer?.cancel();
      session.dispose();
      setState(() {
        session = foregroundSession(_expired);
        busy = false;
      });
      return;
    }
    if (session.step == ConnectStep.hostPassword && session.relay) {
      session.disconnect();
      setState(() {});
      _checkDevices();
    } else {
      _run(session.logout);
    }
  }

  Future<void> _submit(String name, String secret, String? invite) async {
    switch (session.step) {
      case ConnectStep.server:
        final owner = session;
        String? record;
        try {
          record = await readSession();
        } catch (error) {
          if (mounted && owner == session) _storageWarning(error);
        }
        if (mounted && session == owner) {
          await owner.connect(address.text, resume: record);
        }
      case ConnectStep.account:
        await session.signIn(name, secret, invite: invite);
      case ConnectStep.hostPassword:
        await session.hostLogin(secret);
      case ConnectStep.ready:
      case ConnectStep.devices:
        break;
    }
  }

  @override
  Widget build(BuildContext context) {
    final remote = session.current;
    if (remote != null) {
      return KeyedSubtree(
        key: ObjectKey(remote),
        child: widget.builder(context, remote, _disconnect),
      );
    }
    final step = session.step;
    final page = step == ConnectStep.devices
        ? _Devices(
            session: session,
            run: _run,
            busy: busy,
            cancel: _back,
            signOut: _signOut,
          )
        : _Credentials(
            key: ValueKey(step),
            step: step,
            address: address,
            location: step == ConnectStep.hostPassword
                ? session.hostLabel
                : Uri.tryParse(session.origin)?.authority ?? '',
            busy: busy,
            submit: (name, password, invite) =>
                _run(() => _submit(name, password, invite)),
            back: _back,
          );
    return PopScope(
      canPop:
          !busy && (step == ConnectStep.server || step == ConnectStep.devices),
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _back();
      },
      child: Scaffold(
        body: SafeArea(
          child: AnimatedSwitcher(
            duration: context.motion(glide),
            reverseDuration: context.motion(quick),
            switchInCurve: settle,
            switchOutCurve: vanish,
            transitionBuilder: (child, animation) => FadeTransition(
              opacity: animation,
              child: SlideTransition(
                position: Tween(
                  begin: const Offset(0, .034),
                  end: Offset.zero,
                ).animate(animation),
                child: child,
              ),
            ),
            layoutBuilder: (current, previous) => Stack(
              fit: StackFit.expand,
              children: [
                for (final old in previous) IgnorePointer(child: old),
                ?current,
              ],
            ),
            child: page,
          ),
        ),
      ),
    );
  }
}

class _Mark extends StatelessWidget {
  const _Mark();
  @override
  Widget build(BuildContext context) => ClipRRect(
    borderRadius: BorderRadius.circular(16),
    child: Image.asset(
      'assets/icon.png',
      height: 64,
      width: 64,
      filterQuality: FilterQuality.medium,
    ),
  );
}

class _Primary extends StatelessWidget {
  const _Primary(this.label, this.action, {this.busy = false});
  final String label;
  final VoidCallback? action;
  final bool busy;

  @override
  Widget build(BuildContext context) => Tap(
    onTap: busy ? null : action,
    scale: .977,
    haptic: true,
    child: Container(
      height: 54,
      alignment: Alignment.center,
      decoration: BoxDecoration(
        color: context.ink,
        borderRadius: BorderRadius.circular(28),
      ),
      child: AnimatedSwitcher(
        duration: context.motion(quick),
        child: busy
            ? WaitPulse(color: context.paper)
            : Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontWeight: FontWeight.w600,
                  fontSize: 17,
                  color: context.paper,
                  letterSpacing: -.15,
                ),
              ),
      ),
    ),
  );
}
