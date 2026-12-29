import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/navigation.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileConversationDisplay/sidebar_test.dart'
    show SidebarHost, section;
import '../2026-12-27_MobileConversations/controller_test.dart' as fixtures;
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;

Finder key(String value) => find.byKey(ValueKey(value));

class HistoryData extends Conversations {
  HistoryData(String scope) : super(fixtures.Host(scope));
  int added = 0;
  int count = 10;
  String query = '';

  @override
  void setSidebarQuery(String value) {
    query = value;
    notifyListeners();
  }

  @override
  List<HistorySection> get sections => [
    for (var i = 0; i < count; i++)
      HistorySection(
        key: 's$i',
        title: 'Folder $i',
        lane: Lane.agent,
        workspaceId: '$i',
        threads: [
          for (var n = -added; n < 20; n++)
            if (query.isEmpty || query == 'row$n')
              ThreadInfo(
                lane: Lane.agent,
                workspaceId: '$i',
                id: 'row$n',
                title: 'Message $i/$n',
              ),
        ],
      ),
  ];

  void publishRows() => notifyListeners();
}

class DrawerFixture {
  DrawerFixture(this.t);
  final WidgetTester t;
  late final progress = AnimationController(vsync: t);
  final data = HistoryData('A');
  final other = HistoryData('B');
  late final current = ValueNotifier(data);

  Future<void> mount() async {
    addTearDown(progress.dispose);
    addTearDown(data.dispose);
    addTearDown(other.dispose);
    addTearDown(current.dispose);
    await t.pumpWidget(
      MaterialApp(
        theme: phoneTheme(Brightness.light),
        home: Scaffold(
          body: ValueListenableBuilder<HistoryData>(
            valueListenable: current,
            builder: (_, c, _) => ListenableBuilder(
              listenable: c,
              builder: (_, _) => HistoryGlass(
                key: ObjectKey(c),
                data: c,
                controller: progress,
                choose: (_) {},
                pages: const [TabPage.home, TabPage.asta],
                settings: () {},
                open: (_) => progress.value = 0,
                create: () {},
                close: () => progress.value = 0,
              ),
            ),
          ),
        ),
      ),
    );
    await open();
  }

  ScrollPosition get position => t
      .state<ScrollableState>(
        find
            .descendant(
              of: key('workspace-history'),
              matching: find.byType(Scrollable),
            )
            .first,
      )
      .position;
  double top(String name) => t.getTopLeft(key(name)).dy;
  Future<void> move(double pixels) async {
    position.jumpTo(pixels);
    await t.pump();
  }

  Future<void> close() async {
    progress.value = 0;
    await t.pump();
    expect(key('workspace-history'), findsNothing);
  }

  Future<void> open() async {
    progress.value = 1;
    await t.pump();
  }
}

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));

  for (final testCase in [
    ('single legacy', '\n\n  first\n\n', false),
    ('two legacy', '\r\n \r\n  first\r\n\r\nsecond\n  line\n', true),
    ('two fresh', '  first\n\nsecond\n  line', true),
  ]) {
    withSurface('thinking paragraphs ${testCase.$1}', (t) async {
      final h = Harness(t);
      h.scene
        ..current = Lane.agent
        ..id = 'conv_a'
        ..active = true
        ..items = [
          const ChatItem(id: 'q', role: 'user', text: 'Question'),
          ChatItem(
            id: 'r',
            role: 'thinking',
            text: testCase.$2,
            label: 'Heading',
          ),
        ];
      await h.mount();
      final header = key('disclose:r');
      await t.tap(header);
      await h.settle();
      final first = t.getRect(find.text('  first'));
      expect(first.top - t.getRect(header).bottom, closeTo(5, .01));
      final second = find.text('second\n  line');
      if (testCase.$3) {
        expect(t.getRect(second).top - first.bottom, closeTo(10, .01));
      } else {
        expect(second, findsNothing);
        expect(
          t.getRect(key('detail-body:r')).bottom,
          closeTo(first.bottom, .01),
        );
      }
    });
  }

  testWidgets('restore on the first frame after close or thread selection', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    await f.move(810.5);
    const row = 'thread:s3:row1';
    final top = f.top(row);
    await f.close();
    await f.open();
    expect(f.position.pixels, 810.5);
    expect(f.top(row), top);
    await t.tap(key(row));
    await t.pump();
    expect(key('workspace-history'), findsNothing);
    await f.open();
    expect(f.top(row), top);
  });

  testWidgets('pin the same row on insertion, both closed and after refresh', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    const row = 'thread:s3:row0';
    await f.move(f.top('thread:s1:row0') + 430);
    await f.move(f.position.pixels + f.top(row) - 16);
    final top = f.top(row);
    await f.close();
    f.data.added = 1;
    await f.open();
    expect(f.top(row), closeTo(top, .01));
    f.data.added = 2;
    f.data.publishRows();
    await t.pump();
    expect(f.top(row), closeTo(top, .01));
  });

  testWidgets('search and changing computers do not replace normal history', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    await t.tap(key('more:s0'));
    await t.pump();
    await f.move(350);
    const row = 'thread:s0:row6';
    final oldTop = f.top(row);
    await t.tap(find.byIcon(CupertinoIcons.search));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField), 'row1');
    await t.pump();
    await t.drag(key('history-search'), const Offset(0, -160));
    await t.pumpAndSettle();
    await t.tap(find.byIcon(CupertinoIcons.xmark));
    await t.pumpAndSettle();
    expect(f.top(row), closeTo(oldTop, .01));
    f.current.value = f.other;
    await t.pump();
    expect(f.position.pixels, 0);
    expect(key(row), findsNothing);
    f.current.value = f.data;
    await t.pump();
    expect(f.top(row), closeTo(oldTop, .01));
  });

  testWidgets('drag reopen preserves folds and survives pending refresh', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    await t.tap(key('heading:s0'));
    await t.pumpAndSettle();
    expect(key('thread:s0:row0'), findsNothing);
    await f.move(450);
    const row = 'thread:s2:row0';
    await f.move(f.position.pixels + f.top(row) - 15);
    final top = f.top(row);
    f.progress.value = .4;
    await t.pump();
    await f.close();
    f.progress.value = .55;
    await t.pump();
    expect(f.top(row), closeTo(top, .01));
    f.data.added = 1;
    f.data.publishRows();
    await t.pump();
    expect(f.top(row), closeTo(top, .01));
    await f.open();
    expect(f.top(row), closeTo(top, .01));
    await f.move(0);
    expect(key('thread:s0:row0'), findsNothing);
  });

  testWidgets('closing search directly returns to the ordinary list', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    await f.move(497);
    await t.tap(find.byIcon(CupertinoIcons.search));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField), 'row2');
    await t.pump();
    await f.close();
    await f.open();
    expect(f.data.query, isEmpty);
    expect(f.position.pixels, 497);
  });

  testWidgets('a shorter list clamps the restored offset on first layout', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    await f.move(1450);
    await f.close();
    f.data.count = 3;
    await f.open();
    expect(f.position.pixels, f.position.maxScrollExtent);
    expect(f.position.pixels, greaterThan(0));
    await f.close();
    // A single remaining section automatically expands to eight rows.
    f.data.count = 1;
    await f.open();
    expect(f.position.pixels, f.position.maxScrollExtent);
    await f.close();
    f.data.count = 0;
    await f.open();
    expect(f.position.pixels, 0);
  });

  testWidgets('dismiss during a fling retains the last painted position', (
    t,
  ) async {
    final f = DrawerFixture(t);
    await f.mount();
    await f.move(370);
    await t.fling(key('workspace-history'), const Offset(0, -165), 1350);
    await t.pump(const Duration(milliseconds: 40));
    final before = f.position.pixels;
    expect(before, greaterThan(370));
    await f.close();
    await f.open();
    expect(f.position.pixels, closeTo(before, .01));
  });

  test('search retains the previously loaded normal pages', () async {
    final c = fixtures.controller(SidebarHost()..count = 75);
    await c.start();
    await c.refreshSidebar();
    await c.loadMoreHistory('one');
    expect(section(c, 'one').threads, hasLength(60));
    await c.refreshSidebar(query: 'alpha');
    c.setSidebarQuery('');
    expect(section(c, 'one').threads, hasLength(60));
  });
}
