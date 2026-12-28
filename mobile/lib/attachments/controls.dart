import 'package:flutter/cupertino.dart';
import '../ui/style.dart';
import 'media.dart';

extension TrayContext on BuildContext {
  String issue(Object error, AttachmentPolicy policy) {
    final count = policy.remaining;
    final mb = (policy.perFileLimit / (1024 * 1024)).ceil();
    return switch (error) {
      PickIssue.capture => tr('拍摄失败，请重试', 'Couldn’t take a photo. Try again.'),
      PickIssue.flash => tr('当前镜头不支持闪光灯', 'Flash unavailable for this lens'),
      PickIssue.count => tr('最多还能添加 $count 个附件', 'Choose up to $count more'),
      PickIssue.videoCount => tr('每次只能发送一个视频', 'Choose one video at a time'),
      PickIssue.mixedMedia => tr(
        '请分开发送图片和视频',
        'Send photos and videos separately',
      ),
      PickIssue.size => tr('每个附件须小于 $mb MB', 'Choose files under $mb MB each'),
      PickIssue.format =>
        policy.imagesOnly
            ? tr('请选取支持的图片', 'Choose a supported image')
            : tr('请选取支持的图片或视频', 'Choose a supported image or video'),
      _ => tr('无法读取，请重新选择', 'Couldn’t open this item. Try again.'),
    };
  }
}

/// High contrast even on a white photo or a flash-lit camera preview.
class LensButton extends StatelessWidget {
  const LensButton({
    super.key,
    this.icon,
    required this.label,
    required this.onTap,
    this.primary = false,
    this.loading = false,
  });

  final bool loading;
  final IconData? icon;
  final String label;
  final VoidCallback? onTap;
  final bool primary;

  @override
  Widget build(BuildContext context) => Tap(
    haptic: true,
    label: label,
    onTap: onTap,
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 46, minWidth: 46),
      child: Center(
        widthFactor: 1,
        heightFactor: 1,
        child: Glass(
          radius: 24,
          shadow: false,
          blur: 10,
          color: primary ? context.tint : CupertinoColors.black,
          opacity: primary ? 1 : .45,
          child: SizedBox(
            height: 41,
            width: icon == null ? null : 41,
            child: _progress(
              context,
              icon == null
                  ? Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 18.5),
                      child: Center(
                        widthFactor: 1,
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            color: CupertinoColors.white,
                            fontSize: 15.5,
                            fontWeight: FontWeight.w500,
                          ),
                        ),
                      ),
                    )
                  : WebIcon(
                      icon,
                      size: icon == CupertinoIcons.ellipsis ? 22 : 18,
                      color: CupertinoColors.white,
                    ),
            ),
          ),
        ),
      ),
    ),
  );

  Widget _progress(BuildContext context, Widget content) {
    if (!loading) return content;
    // Keep the label's footprint. Fast local files never show a spinner.
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: 0, end: 1),
      duration: context.motion(const Duration(milliseconds: 500)),
      curve: const Interval(.8, 1),
      child: content,
      builder: (_, value, child) => Stack(
        alignment: Alignment.center,
        children: [
          Opacity(opacity: 1 - value, child: child),
          if (value > 0)
            Positioned.fill(
              child: Center(
                child: Opacity(
                  opacity: value,
                  child: const WaitPulse(
                    radius: 8,
                    color: CupertinoColors.white,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class TrayFallback extends StatelessWidget {
  const TrayFallback({
    super.key,
    required this.icon,
    required this.caption,
    this.actions = const {},
  });

  final IconData icon;
  final String caption;
  final Map<String, VoidCallback> actions;

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.cell.withValues(alpha: .82),
    child: Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.symmetric(horizontal: 28, vertical: 72),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            WebIcon(icon, size: 36, color: context.ink),
            const SizedBox(height: 14),
            Text(
              caption,
              textAlign: TextAlign.center,
              style: TextStyle(fontSize: 16, color: context.ink),
            ),
            const SizedBox(height: 10),
            for (final action in actions.entries)
              Tap(
                haptic: true,
                label: action.key,
                onTap: action.value,
                child: SizedBox(
                  height: 44,
                  child: Center(
                    child: Text(
                      action.key,
                      style: TextStyle(color: context.tint, fontSize: 16),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    ),
  );
}
