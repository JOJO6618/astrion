// Opt-in paired offscreen timings, never interpreted as device frame rates.
// Run with flutter test from mobile/ and supply MOTION_FONT as for home_test.dart.
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Scene, Harness, withSurface;

class Probe extends Scene {
  int requests = 0;
  int builds = 0;
  @override
  Future<void> refreshSidebar({String query = ''}) async {
    requests++;
  }

  @override
  List<HistorySection> get sections {
    builds++;
    return List.generate(
      18,
      (int w) => HistorySection(
        key: 'w$w',
        title: '工作区 $w',
        workspaceId: 'w$w',
        lane: Lane.agent,
        threads: List.generate(
          15,
          (int i) => ThreadInfo(
            id: 't$i',
            title: '核对移动端侧栏的滚动与显示区域  $w · $i',
            lane: Lane.agent,
            workspaceId: 'w$w',
          ),
        ),
      ),
    );
  }
}

void main() {
  withSurface('paired drawer rendering', (t) async {
    FlutterSecureStorage.setMockInitialValues({});
    final s = Probe()
      ..items = [
        for (int i = 0; i < 6; i++) ...[
          ChatItem(id: 'q$i', role: 'user', text: '请看一下这个页面', startsWork: true),
          ChatItem(
            id: 'a$i',
            role: 'assistant',
            text: '**第 $i 轮**，核对这页的动画和显示。\n\n- 消息正文\n- 页面按钮和列表\n- 本地数据',
          ),
        ],
      ]
      ..id = 'abc';
    final h = Harness(t, source: s);
    await h.mount();
    await t.tap(find.byKey(const ValueKey('history')).last);
    await h.settle();
    await t.pump(const Duration(seconds: 2));
    final glass = find.byType(HistoryGlass);
    final controller = t
        .widget<SnapshotWidget>(find.byKey(const ValueKey('history-snapshot')))
        .controller;
    expect(controller.allowSnapshotting, isTrue);
    final pos = t
        .state<ScrollableState>(
          find.descendant(of: glass, matching: find.byType(Scrollable)).first,
        )
        .position;
    final root =
        h.captureKey.currentContext!.findRenderObject()
            as RenderRepaintBoundary;

    final initial = s.builds;
    const duration = Duration(microseconds: 8333);
    final values = <String, List<int>>{};
    // Alternate run order to limit warm-up and thermal bias.
    for (final round in [0, 1, 2, 3]) {
      const conditions = ['live', 'snapshot'];
      for (final condition in round.isEven ? conditions : conditions.reversed) {
        controller.allowSnapshotting = condition == 'snapshot';
        await t.pump(duration);
        for (int i = -2; i < 8; i++) {
          pos.jumpTo(100 + (i + 2) * 34.0);
          final ui = Stopwatch()..start();
          await t.pump(duration);
          ui.stop();
          expect(controller.allowSnapshotting, condition == 'snapshot');
          final raster = await t.runAsync(() async {
            final sw = Stopwatch()..start();
            final image = await root.toImage(pixelRatio: 3);
            sw.stop();
            image.dispose();
            return sw.elapsedMicroseconds;
          });
          if (i >= 0) {
            (values[condition] ??= []).add(raster!);
            (values['$condition-pump'] ??= []).add(ui.elapsedMicroseconds);
          }
        }
      }
    }
    for (final entry in values.entries) {
      final d = entry.value..sort();
      debugPrint(
        'PROBE ${entry.key} n=${d.length} p50=${d[d.length ~/ 2] / 1000} p90=${d[(d.length * .9).floor()] / 1000} ms',
      );
    }
    debugPrint(
      'PROBE requests=${s.requests} section reads while scrolling=${s.builds - initial}',
    );
    expect(t.takeException(), isNull);
  });
}
