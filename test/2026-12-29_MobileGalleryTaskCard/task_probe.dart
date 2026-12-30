import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/widgets.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;
import '../2026-12-28_MobileGalleryEdge/gallery_probe.dart' show probeGallery;
import '../2026-12-28_MobileSettingsSheet/composite_probe.dart' show elements;

class _TaskScene extends MenuScene {
  @override
  List<TaskInfo> get tasks => const [
    TaskInfo(
      id: 'task',
      conversationId: 'sample',
      title: 'Gallery probe task',
      lane: Lane.agent,
      status: 'running',
    ),
  ];
}

Future<void> main() => probeGallery(
  () => _TaskScene()..current = Lane.agent,
  target: (root) {
    final card = elements(root).singleWhere(
      (e) => e.widget.key == const ValueKey('welcome-task-surface'),
    );
    if (card.widget is! DecoratedBox ||
        elements(card).any((e) => e.widget is Glass)) {
      throw StateError('Unexpected material on the task card');
    }
    // The composer remains the only glass that needs a coverage control.
    final input = elements(root).firstWhere((e) => e.widget is Composer);
    return elements(input).firstWhere((e) => e.widget is Glass);
  },
);
