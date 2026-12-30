import 'package:flutter/material.dart';
import 'ios_caption_light.dart';
import 'ios_surface.dart';
import 'style.dart';
import 'summary_motion.dart';

/// The flight measures its destination in the first layout. Include the full
/// caption from that frame, even while the actual bubble is in the overlay.
/// On receipt every intermediate height participates in scroll layout.
class SendingStatus extends StatelessWidget {
  const SendingStatus({super.key, required this.visible});
  final bool visible;

  @override
  Widget build(BuildContext context) {
    final height = visible ? 1.0 : 0.0;
    return TweenAnimationBuilder<double>(
      tween: Tween(begin: height, end: height),
      duration: context.motion(const Duration(milliseconds: 240)),
      curve: Curves.easeInOutCubic,
      builder: (context, amount, _) {
        if (amount == 0) return const SizedBox.shrink();
        return ClipRect(
          child: Align(
            alignment: Alignment.topRight,
            heightFactor: amount,
            child: Opacity(
              opacity: amount,
              child: TweenAnimationBuilder<double>(
                tween: Tween(begin: .12, end: 1),
                duration: context.motion(const Duration(milliseconds: 160)),
                builder: (context, opacity, child) =>
                    Opacity(opacity: opacity, child: child),
                child: Padding(
                  padding: const EdgeInsets.only(top: 4),
                  child: Text(
                    context.tr('正在发送', 'Sending'),
                    style: TextStyle(fontSize: 12, color: context.secondary),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// Keep the first response line in layout through acknowledgement. Uploading
/// a file is still delivery, so only start the shimmer once it is accepted.
class ResponseWait extends StatefulWidget {
  const ResponseWait({super.key, required this.sending});
  final bool sending;

  @override
  State<ResponseWait> createState() => _ResponseWaitState();
}

class _ResponseWaitState extends State<ResponseWait>
    with SingleTickerProviderStateMixin {
  static const cadence = Duration(milliseconds: 2400);
  late final sweep = AnimationController(vsync: this, duration: cadence);
  bool still = false;

  void updateMotion() {
    if (still || widget.sending || IosSurface.available) {
      sweep.stop();
    } else if (!sweep.isAnimating) {
      sweep.repeat();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    still = context.still;
    updateMotion();
  }

  @override
  void didUpdateWidget(ResponseWait oldWidget) {
    super.didUpdateWidget(oldWidget);
    updateMotion();
  }

  @override
  void dispose() {
    sweep.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ink = context.secondary;
    final label = Text(
      context.tr('等待响应', 'Waiting for response'),
      style: TextStyle(fontSize: 15.5, height: 1.38, color: ink),
    );
    return Padding(
      padding: const EdgeInsets.only(left: 10, top: 23),
      child: Align(
        alignment: Alignment.centerLeft,
        // Use the actual glyph metrics for both states, including fractional
        // text scaling. A calculated line height can differ by a pixel.
        child: ExcludeSemantics(
          excluding: widget.sending,
          child: TweenAnimationBuilder<double>(
            tween: Tween(begin: 0, end: widget.sending ? 0 : 1),
            duration: context.motion(quick),
            builder: (context, value, child) =>
                Opacity(opacity: value, child: child),
            child: still || widget.sending
                ? label
                : IosSurface.available
                ? IosCaptionLight(
                    label: label,
                    highlight: context.ink,
                    duration: cadence,
                  )
                : AnimatedBuilder(
                    animation: sweep,
                    child: label,
                    builder: (context, child) => CaptionSweep(
                      position: sweep.value,
                      ink: ink,
                      highlight: context.ink,
                      child: child!,
                    ),
                  ),
          ),
        ),
      ),
    );
  }
}
