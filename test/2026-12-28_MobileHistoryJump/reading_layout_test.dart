import 'package:astrion_mobile/ui/reading_layout.dart';
import 'package:astrion_mobile/ui/transcript.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const _target = ValueKey('reading-target');
const _media = ValueKey('above-viewport');
const _scroll = ValueKey('history');
const _step = Duration(milliseconds: 16);

class _Fixture {
  final controller = ReadingController()..follow = false;
  final sizes = ReadingSizes();
  final height = ValueNotifier(86.0);
  final second = ValueNotifier(86.0);
  final below = ValueNotifier(86.0);
  final pending = ValueNotifier(false);
  final bool sameReply;
  final bool image;
  _Fixture({this.sameReply = false, this.image = false});

  Widget part(ValueNotifier<double> value, {Key? key}) => ReadingBlock(
    key: key,
    child: ValueListenableBuilder<double>(
      valueListenable: value,
      builder: (_, h, _) => SizedBox(height: h),
    ),
  );

  Widget picture() => ReadingBlock(
    key: _media,
    child: ValueListenableBuilder<bool>(
      valueListenable: pending,
      builder: (_, waiting, _) => ImageExtent(
        source: 'photo',
        pending: waiting,
        child: SizedBox(height: waiting ? 0 : 315),
      ),
    ),
  );

  Widget view() {
    final first = <Widget>[
      const SizedBox(height: 2000),
      if (image) picture() else part(height, key: _media),
      part(second),
    ];
    final rest = <Widget>[
      const SizedBox(height: 594),
      const SizedBox(key: _target, height: 190),
      const SizedBox(height: 820),
      part(below),
    ];
    final rows = <Widget>[
      Column(children: [...first, if (sameReply) ...rest]),
      if (!sameReply) ...rest,
      for (int i = 0; i < 16; i++) SizedBox(height: 140 + i * 18.0),
    ];
    return MaterialApp(
      home: Scaffold(
        body: NotificationListener<ScrollNotification>(
          onNotification: (event) {
            controller.track(event);
            return false;
          },
          child: ReadingList(
            key: _scroll,
            controller: controller,
            preservePosition: controller.preservePosition,
            sizes: sizes,
            physics: const BouncingScrollPhysics(),
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            cacheExtent: 420,
            padding: const EdgeInsets.only(top: 110, bottom: 150),
            itemCount: rows.length,
            findChildIndexCallback: (_) => null,
            itemBuilder: (_, i) => ReadingBlock(child: rows[i]),
          ),
        ),
      ),
    );
  }

  Future<void> mount(WidgetTester t) async {
    t.view.devicePixelRatio = 1;
    t.view.physicalSize = const Size(430, 932);
    addTearDown(t.view.reset);
    addTearDown(controller.dispose);
    addTearDown(height.dispose);
    addTearDown(second.dispose);
    addTearDown(below.dispose);
    addTearDown(pending.dispose);
    await t.pumpWidget(view());
    await seek(t);
  }

  Future<void> seek(WidgetTester t) async {
    controller.jumpTo(110 + 2000 + (image ? 315 : 86) + 86 + 594 - 431);
    await t.pump();
    expect(y(t), closeTo(431, .01));
    expect(controller.follow, isFalse);
  }

  double y(WidgetTester t) => t.getTopLeft(find.byKey(_target)).dy;
}

void main() {
  test('size hints are bounded and cannot contain invalid heights', () {
    final sizes = ReadingSizes();
    for (var i = 0; i < 256; i++) {
      sizes.remember(i, i + 1.0);
    }
    expect(sizes.lookup(0), 1);
    sizes.remember(256, 398);
    expect(sizes.lookup(1), isNull);
    for (final h in [0.0, -1.0, double.nan, double.infinity]) {
      sizes.remember(0, h);
    }
    expect(sizes.lookup(0), 1);
    sizes.clear();
    expect(sizes.lookup(0), isNull);
  });

  for (final same in [false, true]) {
    testWidgets(
      'late sizes preserve the first painted frame, same reply $same',
      (t) async {
        final h = _Fixture(sameReply: same);
        await h.mount(t);
        final start = h.controller.offset;
        h.height.value = 484;
        h.second.value = 133;
        await t.pump(_step);
        expect(h.y(t), closeTo(431, .01));
        expect(h.controller.offset - start, closeTo(445, .01));
        // A much larger replacement may evict the previously visible row during
        // the first layout. The correction still has to happen before paint.
        h.height.value = 1800;
        await t.pump(_step);
        expect(h.y(t), closeTo(431, .01));
        h.height.value = 86;
        h.second.value = 86;
        await t.pump(_step);
        expect(h.y(t), closeTo(431, .01));
        expect(h.controller.offset, closeTo(start, .01));
        h.below.value = 1200;
        await t.pump(_step);
        expect(h.y(t), closeTo(431, .01));
        expect(h.controller.offset, closeTo(start, .01));
        expect(t.takeException(), isNull);
      },
    );
  }

  testWidgets('drag and momentum survive measurement without an extra step', (
    t,
  ) async {
    final h = _Fixture();
    await h.mount(t);
    final gesture = await t.startGesture(const Offset(250, 280));
    await gesture.moveBy(const Offset(0, 32));
    await t.pump(_step);
    final start = h.y(t);
    h.height.value = 484;
    await gesture.moveBy(const Offset(0, 19));
    await t.pump(_step);
    expect(h.y(t) - start, closeTo(19, .01));
    await gesture.moveBy(const Offset(0, 13));
    await t.pump(_step);
    expect(h.y(t) - start, closeTo(32, .01));
    await gesture.up();
    final p = h.controller.position as ScrollPositionWithSingleContext;
    p.goBallistic(-820);
    await t.pump();
    await t.pump(_step);
    final before = h.y(t);
    h.second.value = 350;
    await t.pump(_step);
    expect(h.y(t) - before, inInclusiveRange(1, 16));
    expect(p.isScrollingNotifier.value, isTrue);
    await t.pump(_step);
    expect(h.y(t) - before, inInclusiveRange(1, 32));
    expect(h.controller.follow, isFalse);
    await t.pumpAndSettle();
  });

  testWidgets(
    'image loading reserves its own width and resets across threads',
    (t) async {
      final h = _Fixture(image: true, sameReply: true);
      await h.mount(t);
      h.pending.value = true;
      await t.pump();
      expect(t.getSize(find.byKey(_media)).height, 315);
      h.controller.jumpTo(5500);
      await t.pump();
      expect(find.byKey(_media, skipOffstage: false), findsNothing);
      await h.seek(t);
      expect(t.getSize(find.byKey(_media)).height, 315);
      h.controller.jumpTo(5500);
      await t.pump();
      h.sizes.clear();
      h.controller.jumpTo(2100);
      await t.pump();
      expect(t.getSize(find.byKey(_media)).height, 104);
      h.pending.value = false;
      await t.pump();
      expect(t.getSize(find.byKey(_media)).height, 315);
      t.view.physicalSize = const Size(370, 932);
      h.pending.value = true;
      await t.pump();
      expect(t.getSize(find.byKey(_media)).height, 104);
    },
  );

  testWidgets('changes below the reader do not cancel compensation above', (
    t,
  ) async {
    final h = _Fixture(sameReply: true);
    await h.mount(t);
    final start = h.controller.offset;
    h.height.value = 269;
    h.second.value = 474;
    h.below.value = 607;
    await t.pump(_step);
    expect(h.y(t), closeTo(431, .01));
    expect(h.controller.offset - start, closeTo(571, .01));
    h.controller.jumpTo(0);
    await t.pump();
    expect(h.controller.offset, 0);
    expect(t.takeException(), isNull);
  });

  testWidgets(
    'a visible card grows downwards and an overscroll stays elastic',
    (t) async {
      final h = _Fixture(sameReply: true);
      await h.mount(t);
      h.controller.jumpTo(1790);
      await t.pump();
      final top = t.getTopLeft(find.byKey(_media)).dy;
      h.height.value = 470;
      await t.pump();
      expect(t.getTopLeft(find.byKey(_media)).dy, top);
      expect(h.controller.offset, 1790);
      h.controller.jumpTo(0);
      await t.pump();
      await t.drag(find.byKey(_scroll), const Offset(0, 110));
      await t.pumpAndSettle();
      expect(h.controller.offset, closeTo(0, .01));
    },
  );
}
