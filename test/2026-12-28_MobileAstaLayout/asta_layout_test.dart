import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/ui/asta_message_row.dart';
import 'package:astrion_mobile/ui/sync_notice.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;
import '../2026-12-27_MobileFrontend/scene.dart';

class SyncScene extends Scene {
  @override
  bool cached = false;
  @override
  bool offline = false;

  void status({bool syncing = false, bool disconnected = false}) {
    cached = syncing;
    offline = disconnected;
    notifyListeners();
  }
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('local calendar, exact desktop gap boundary and missing time', () {
    final now = DateTime(2026, 12, 28, 15, 10);
    expect(startsAstaGroup(null, now), isTrue);
    expect(startsAstaGroup(now, null), isFalse);
    expect(startsAstaGroup(now, now.add(const Duration(minutes: 30))), isFalse);
    expect(
      startsAstaGroup(now, now.add(const Duration(seconds: 1801))),
      isTrue,
    );
    expect(
      startsAstaGroup(DateTime(2026, 12, 27, 23, 59), DateTime(2026, 12, 28)),
      isTrue,
    );
    String stamp(DateTime d) => astaTimestamp(d.toUtc(), now, zh: true);
    expect(stamp(DateTime(2026, 12, 28)), '上午12:00');
    expect(stamp(DateTime(2026, 12, 28, 12)), '下午12:00');
    expect(stamp(DateTime(2026, 12, 27, 18, 16)), '昨天 下午6:16');
    expect(stamp(DateTime(2026, 12, 26, 18, 16)), '星期六 下午6:16');
    expect(stamp(DateTime(2026, 12, 21, 10, 2)), '12月21日 上午10:02');
    expect(stamp(DateTime(2025, 12, 21, 10, 2)), '2025年12月21日 上午10:02');
    expect(
      astaTimestamp(DateTime(2026, 12, 27, 18, 16), now, zh: false),
      'Yesterday 6:16 PM',
    );
  });

  for (final width in [320.0, 430.0]) {
    testWidgets(
      'Asta text, Markdown, send bubble and centered time at $width',
      (t) async {
        final now = DateTime.now();
        final yesterday = DateTime(now.year, now.month, now.day - 1, 18, 16);
        final scene = Scene()..current = Lane.asta;
        final long = '流星雨的无线电信号' * 5;
        scene.items = astaItems(
          [
            for (final (i, text) in ['**标注** $long', '好', long].indexed)
              {
                'id': '$i',
                'role': i == 2 ? 'user' : 'assistant',
                'text': text,
                'created_at':
                    yesterday
                        .add(Duration(minutes: i * 2))
                        .millisecondsSinceEpoch /
                    1000,
              },
          ],
          [],
          null,
        );
        final h = Harness(t, source: scene);
        await h.mount(screen: Size(width, 900), dark: width < 400);
        final stamp = find.text('昨天 下午6:16');
        expect(stamp, findsOneWidget);
        expect(t.getCenter(stamp).dx, closeTo(width / 2, .1));
        final backgrounds = find.ancestor(
          of: find.byType(RichReply),
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is DecoratedBox &&
                widget.decoration is BoxDecoration &&
                (widget.decoration as BoxDecoration).borderRadius ==
                    BorderRadius.circular(24),
          ),
        );
        expect(backgrounds, findsNWidgets(2));
        final replies = [
          for (final e in backgrounds.evaluate())
            t.getRect(find.byWidget(e.widget)),
        ]..sort((a, b) => a.top.compareTo(b.top));
        expect(replies.first.left, closeTo(24, .1));
        expect(replies.first.width, lessThanOrEqualTo(width * .75));
        expect(replies.first.width, greaterThan(width * .65));
        expect(replies.last.width, lessThan(90));
        final user = t.getRect(find.byType(Bubble));
        expect(user.right, closeTo(width - 24, .1));
        expect(user.width, lessThanOrEqualTo(width * .75));
        expect(user.width, greaterThan(width * .65));
        expect(t.takeException(), isNull);
        scene.change([
          scene.items.first,
          ChatItem(
            id: 'asta:1',
            role: 'assistant',
            text: '好',
            time: yesterday.add(const Duration(minutes: 31)),
          ),
        ]);
        await h.settle();
        expect(find.text('昨天 下午6:47'), findsOneWidget);
        scene.current = Lane.chat;
        scene.change([...scene.items]);
        await h.settle();
        expect(find.byType(AstaMessageRow), findsNothing);
        expect(find.text('昨天 下午6:16'), findsNothing);
      },
    );
  }

  testWidgets(
    'sync notice slides down and up without moving content, reverses in place',
    (t) async {
      final scene = SyncScene()
        ..items = [const ChatItem(id: 'one', role: 'user', text: '原消息')];
      final h = Harness(t, source: scene);
      await h.mount();
      final sync = find.text('正在同步本地记录');
      final offline = find.text('离线，轻点重连');
      final origin = t.getRect(find.text('原消息'));
      scene.status(syncing: true);
      await t.pump();
      final start = t.getCenter(sync).dy;
      await t.pump(const Duration(milliseconds: 75));
      final entering = t.getCenter(sync).dy;
      await t.pump(const Duration(milliseconds: 200));
      final rest = t.getCenter(sync).dy;
      expect(start, lessThan(entering));
      expect(entering, lessThan(rest));
      expect(t.getRect(find.text('原消息')), origin);
      scene.status();
      await t.pump();
      await t.pump(const Duration(milliseconds: 110));
      final leaving = t.getCenter(sync).dy;
      expect(leaving, lessThan(rest));
      expect(leaving, greaterThan(start));
      expect(sync.hitTestable(), findsNothing);
      scene.status(syncing: true);
      await t.pump();
      expect(t.getCenter(sync).dy, closeTo(leaving, .01));
      await h.settle();
      expect(t.getCenter(sync).dy, rest);
      scene.status(disconnected: true);
      await t.pump();
      expect(t.getCenter(offline).dy, rest);
      scene.status();
      await t.pump();
      await t.pump(const Duration(milliseconds: 100));
      expect(offline, findsOneWidget);
      expect(sync, findsNothing);
      await t.pump(const Duration(milliseconds: 100));
      expect(offline, findsNothing);
      expect(t.getRect(find.text('原消息')), origin);
    },
  );

  testWidgets('reduced motion applies sync state immediately', (t) async {
    final scene = SyncScene();
    final h = Harness(t, source: scene);
    await h.mount(reduce: true, en: true);
    scene.status(syncing: true);
    await t.pump();
    expect(find.text('Syncing saved chats').hitTestable(), findsOneWidget);
    scene.status();
    await t.pump();
    expect(
      find.descendant(of: find.byType(SyncNotice), matching: find.byType(Text)),
      findsNothing,
    );
  });
}
