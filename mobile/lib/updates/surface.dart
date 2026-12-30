import 'dart:async';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import '../ui/style.dart';
import 'controller.dart';

class UpdateSurface extends StatefulWidget {
  const UpdateSurface({super.key, required this.child});
  final Widget child;
  @override
  State<UpdateSurface> createState() => _UpdateSurfaceState();
}

class _UpdateSurfaceState extends State<UpdateSurface> {
  @override
  void initState() {
    super.initState();
    unawaited(updates.start());
  }

  @override
  void dispose() {
    updates.stop();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!updates.supported) return widget.child;
    return Stack(
      fit: StackFit.expand,
      children: [
        widget.child,
        Positioned(
          top: MediaQuery.paddingOf(context).top + 52,
          left: 12,
          right: 12,
          child: ListenableBuilder(
            listenable: updates,
            builder: (context, _) {
              final current = updates.available;
              return AnimatedSwitcher(
                duration: context.motion(const Duration(milliseconds: 195)),
                transitionBuilder: (child, animation) => FadeTransition(
                  opacity: animation,
                  child: SlideTransition(
                    position: Tween(
                      begin: const Offset(0, -.18),
                      end: Offset.zero,
                    ).animate(animation),
                    child: child,
                  ),
                ),
                child: updates.banner && current != null
                    ? _Banner(current)
                    : const SizedBox.shrink(),
              );
            },
          ),
        ),
      ],
    );
  }
}

String updateStatus(BuildContext c, Release item) {
  final tr = c.tr;
  if (updates.operationError) return tr('操作未完成', 'Action failed');
  return switch (updates.phase) {
    'downloading' => '${tr('正在下载', 'Downloading')}  ${updates.percent}%',
    'paused' => '${tr('已暂停', 'Paused')}  ${updates.percent}%',
    'checking' || 'installing' => tr('正在校验安装包', 'Verifying update'),
    'ready' => tr('更新已就绪', 'Update ready'),
    'failed' => tr('下载或校验失败', 'Download or verification failed'),
    _ => '${tr('发现新版本', 'Update available')} ${item.version}',
  };
}

String updateAction(BuildContext c) => switch (updates.phase) {
  'downloading' => c.tr('暂停', 'Pause'),
  'paused' => c.tr('继续', 'Resume'),
  'ready' => c.tr('打开安装', 'Install'),
  'checking' || 'installing' => '',
  'failed' => c.tr('重试', 'Retry'),
  _ => c.tr('查看', 'View'),
};

Future<void> runUpdateAction(BuildContext context, Release item) async {
  if (updates.available?.code != item.code || updates.busy) return;
  if (updates.phase == 'available') {
    updates.showDetails(true);
    try {
      final answer = await panel<String>(
        context,
        'Astrion Remote ${item.version}',
        (ctx) => ReleaseDetails(
          item,
          onAnswer: (action) => Navigator.pop(ctx, action),
        ),
      );
      if (answer != null) await updates.action(answer, target: item.code);
    } finally {
      updates.showDetails(false);
    }
    return;
  }
  final command = switch (updates.phase) {
    'downloading' => 'pause',
    'paused' || 'failed' => 'start',
    'ready' => 'install',
    _ => null,
  };
  if (command != null) await updates.action(command, target: item.code);
}

class _Banner extends StatelessWidget {
  const _Banner(this.item);
  final Release item;
  @override
  Widget build(BuildContext context) {
    final action = updateAction(context);
    return Material(
      color: context.cell,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(18),
        side: BorderSide(color: context.wash),
      ),
      elevation: 3,
      shadowColor: context.ink.withValues(alpha: .16),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 5, 4, 5),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    updateStatus(context, item),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 15,
                      fontWeight: FontWeight.w500,
                      color: context.ink,
                    ),
                  ),
                ),
                if (action.isNotEmpty)
                  Tap(
                    onTap: () => runUpdateAction(context, item),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 12,
                      ),
                      child: Text(
                        action,
                        style: TextStyle(
                          color: context.tint,
                          fontSize: 15,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                  ),
                Tap(
                  label: context.tr('关闭', 'Close'),
                  onTap: updates.dismiss,
                  child: SizedBox.square(
                    dimension: 42,
                    child: Center(
                      child: Icon(
                        CupertinoIcons.xmark,
                        size: 17,
                        color: context.secondary,
                      ),
                    ),
                  ),
                ),
              ],
            ),
            if (updates.phase == 'downloading' || updates.phase == 'paused')
              Padding(
                padding: const EdgeInsets.only(bottom: 7, right: 12),
                child: LinearProgressIndicator(
                  value: updates.percent / 100,
                  color: updates.phase == 'paused'
                      ? context.secondary
                      : context.tint,
                  backgroundColor: context.wash,
                  minHeight: 4,
                  borderRadius: BorderRadius.circular(2),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class ReleaseDetails extends StatelessWidget {
  const ReleaseDetails(this.item, {super.key, required this.onAnswer});
  final Release item;
  final ValueChanged<String> onAnswer;
  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    padding: const EdgeInsets.symmetric(horizontal: 22),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          '${item.date}  ·  ${(item.size / 1000000).toStringAsFixed(1)} MB',
          style: TextStyle(color: context.secondary, fontSize: 13),
        ),
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 22),
          child: Text(
            context.zh ? item.zh : item.en,
            style: TextStyle(fontSize: 16, height: 1.6, color: context.ink),
          ),
        ),
        Tap(
          onTap: () => onAnswer('start'),
          child: Container(
            height: 48,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: context.tint,
              borderRadius: BorderRadius.circular(24),
            ),
            child: Text(
              context.tr('立即更新', 'Update now'),
              style: const TextStyle(
                color: Colors.white,
                fontSize: 16,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
        ),
        Tap(
          onTap: () => onAnswer('ignore'),
          child: SizedBox(
            height: 48,
            child: Center(
              child: Text(
                context.tr('稍后再说', 'Later'),
                style: TextStyle(color: context.secondary, fontSize: 15),
              ),
            ),
          ),
        ),
      ],
    ),
  );
}
