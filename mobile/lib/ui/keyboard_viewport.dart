import 'dart:io' show Platform;
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

typedef KeyboardSample = ({double? shown, double target});

/// Only the conversation consumes the measured keyboard. A modal sheet above
/// it keeps its own MediaQuery and can have a separate focused search field.
class KeyboardViewport extends StatelessWidget {
  const KeyboardViewport({
    super.key,
    required this.covered,
    required this.child,
    this.samples,
  });

  final bool covered;
  final Widget child;
  final Stream<KeyboardSample>? samples;

  static final _native = const EventChannel('com.cyjai.astrion.mobile/keyboard')
      .receiveBroadcastStream()
      .map<KeyboardSample>((event) {
        final frame = event as Map;
        return (
          shown: (frame['shown'] as num?)?.toDouble(),
          target: (frame['target'] as num).toDouble(),
        );
      });

  static double? targetOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_KeyboardTarget>()?.height;

  @override
  Widget build(BuildContext context) {
    return StreamBuilder<KeyboardSample>(
      stream:
          samples ?? (Platform.isIOS || Platform.isAndroid ? _native : null),
      builder: (context, snapshot) {
        final media = MediaQuery.of(context);
        // iOS follows the guide's presentation frame. Android keeps Flutter's
        // animated insets. Never apply predicted geometry to the visible page.
        final shown = covered ? 0.0 : snapshot.data?.shown;
        final target = covered
            ? 0.0
            : snapshot.data?.target ?? targetOf(context);
        return _KeyboardTarget(
          height: target,
          child: MediaQuery(
            data: shown == null
                ? media
                : media.copyWith(
                    viewInsets: media.viewInsets.copyWith(bottom: shown),
                    padding: media.padding.copyWith(
                      bottom: math.max(0, media.viewPadding.bottom - shown),
                    ),
                  ),
            child: child,
          ),
        );
      },
    );
  }
}

class _KeyboardTarget extends InheritedWidget {
  const _KeyboardTarget({required this.height, required super.child});
  final double? height;

  @override
  bool updateShouldNotify(_KeyboardTarget oldWidget) =>
      oldWidget.height != height;
}
