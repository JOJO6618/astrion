import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/history_backdrop.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Harness, Scene, withSurface;

Finder key(String id) => find.byKey(ValueKey(id));

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  withSurface(
    'drawer raster stays fixed across updates and is released before closing',
    (t) async {
      final h = Harness(t);
      h.scene.id = 'demo';
      h.scene.items = [
        const ChatItem(id: 'a', role: 'assistant', text: 'before'),
      ];
      await h.mount();
      final snap = t.widget<SnapshotWidget>(key('history-snapshot')).controller;
      expect(snap.allowSnapshotting, isFalse);
      final input = t.state(h.field);
      await t.tap(key('history').last);
      await t.pump();
      await t.pump(const Duration(milliseconds: 110));
      expect(snap.allowSnapshotting, isFalse);
      await h.settle();
      expect(snap.allowSnapshotting, isTrue);
      expect(TickerMode.of(t.element(h.field)), isFalse);
      final background = t.renderObject<RenderRepaintBoundary>(
        find
            .descendant(
              of: find.byType(HistoryBackdrop),
              matching: find.byType(RepaintBoundary),
            )
            .first,
      );
      final before = background.debugLayer;
      expect(before!.depth, greaterThan(0));
      final capture = t.renderObject<RenderBox>(key('history-snapshot'));
      expect(
        capture.debugLayer?.toStringDeep(),
        isNot(contains('ImageFilterLayer')),
      );
      h.scene.change([
        const ChatItem(id: 'b', role: 'assistant', text: 'after'),
      ]);
      await t.pump();
      await t.drag(key('workspace-history'), const Offset(0, -180));
      await t.pump();
      expect(snap.allowSnapshotting, isTrue);
      expect(background.debugLayer, same(before));
      t.widget<HistoryGlass>(find.byType(HistoryGlass)).close();
      await t.pump();
      await t.pump(const Duration(milliseconds: 40));
      expect(snap.allowSnapshotting, isFalse);
      await h.settle();
      expect(t.state(h.field), same(input));
      expect(TickerMode.of(t.element(h.field)), isTrue);
      expect(find.text('after'), findsOneWidget);
    },
  );

  withSurface(
    'one stable hint, fixed outer edges and immediate line wrapping',
    (t) async {
      final h = Harness(t);
      h.scene.id = 'test';
      h.scene.items = [const ChatItem(id: 'q', role: 'user', text: 'hello')];
      await h.mount();
      final input = find.descendant(
        of: find.byType(Composer),
        matching: find.byType(Glass),
      );
      final hint = find.text('发送消息');
      final identity = t.element(hint);
      final idle = t.getRect(input);
      final left = t.getTopLeft(hint).dx;
      var lastX = left;
      await t.tap(h.field);
      await t.pump();
      for (int i = 0; i < 20; i++) {
        await t.pump(const Duration(milliseconds: 16));
        final box = t.getRect(input);
        expect(box.left, idle.left);
        expect(box.right, idle.right);
        expect(t.element(hint), same(identity));
        final x = t.getTopLeft(hint).dx;
        expect(x, lessThanOrEqualTo(lastX + .01));
        lastX = x;
        await h.capture('hint_${i.toString().padLeft(2, '0')}');
      }
      expect(lastX, lessThan(left - 50));
      FocusManager.instance.primaryFocus?.unfocus();
      for (int i = 0; i < 20; i++) {
        await t.pump(const Duration(milliseconds: 16));
        expect(t.getRect(input).width, idle.width);
        expect(t.element(hint), same(identity));
        final ancestors = find.ancestor(
          of: hint,
          matching: find.byType(Opacity),
        );
        for (final w in t.widgetList<Opacity>(ancestors)) {
          expect(w.opacity, 1);
        }
      }
      await t.tap(h.field);
      await h.settle();
      for (final n in [1, 2, 3, 5, 2, 1]) {
        await t.enterText(h.field, List.filled(n, '示例').join('\n'));
        await t.pump();
        final rect = t.getRect(input);
        await h.settle();
        expect(t.getRect(input), rect);
        expect(rect.width, idle.width);
      }
    },
  );

  withSurface('Android header and reply menu use the button bounds', (t) async {
    final scene = Scene()
      ..id = 'a'
      ..items = [
        for (int i = 0; i < 6; i++) ...[
          ChatItem(id: 'q$i', role: 'user', text: 'Question $i'),
          ChatItem(id: 'a$i', role: 'assistant', text: 'Answer $i'),
        ],
      ];
    final h = Harness(t, source: scene);
    await h.mount();
    expect(find.text('聊天'), findsNothing);
    expect(t.widgetList<Mist>(find.byType(Mist)).where((m) => m.top), isEmpty);
    final button = key('reply-options:a5');
    final rect = t.getRect(button);
    await t.tap(button);
    await t.pump();
    final menu = key('corner-menu');
    expect(t.getRect(menu), rect);
    expect(button, findsNothing);
    await h.settle();
    expect(t.getRect(menu).bottom, closeTo(rect.bottom, .1));
    expect(t.getRect(menu).top, lessThan(rect.top));
    await t.tapAt(const Offset(5, 5));
    await h.settle();
    expect(t.getRect(button), rect);
    scene.current = Lane.asta;
    scene.change([...scene.items]);
    await h.settle();
    expect(button, findsNothing);
    expect(
      find.byWidgetPredicate((w) => w is Tap && w.label == '朗读'),
      findsNothing,
    );
  });

  withSurface(
    'guidance stays below the live summary and becomes a boundary when consumed',
    (t) async {
      final scene = Scene()
        ..id = 'test'
        ..current = Lane.agent
        ..active = true;
      const step = ChatItem(
        role: 'tool',
        id: 'op',
        text: 'result',
        label: '读取文件',
      );
      const guide = ChatItem(
        role: 'user',
        id: 'g',
        source: 'guidance',
        text: '只看前两项',
      );
      scene.items = [step];
      final h = Harness(t, source: scene);
      await h.mount();
      final summary = t.element(key('summary:op'));
      scene.change([step, guide]);
      await t.pump();
      await h.settle();
      expect(t.element(key('summary:op')), same(summary));
      expect(key('summary-sweep'), findsOneWidget);
      expect(find.text('引导'), findsNothing);
      expect(find.text('正在处理'), findsNothing);
      expect(find.byType(Activity), findsNothing);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      final bubble = t.element(find.byType(Bubble));
      scene.change([
        step,
        const ChatItem(
          role: 'user',
          id: 'g',
          messageId: 'server',
          source: 'guidance',
          text: '只看前两项',
        ),
        const ChatItem(
          id: 'next',
          role: 'tool',
          text: 'result',
          label: '读取配置',
          streaming: true,
        ),
      ]);
      await h.settle();
      expect(t.element(find.byType(Bubble)), same(bubble));
      expect(
        t.getTopLeft(key('summary:op')).dy,
        lessThan(t.getTopLeft(find.byType(Bubble)).dy),
      );
      expect(
        t.getTopLeft(key('summary:next')).dy,
        greaterThan(t.getTopLeft(find.byType(Bubble)).dy),
      );
      expect(key('summary-sweep'), findsOneWidget);
      expect(t.takeException(), isNull);
    },
  );
}
