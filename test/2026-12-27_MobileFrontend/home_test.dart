import 'dart:io';
import 'dart:ui' as ui;
import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'scene.dart';
export 'scene.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/flight.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:astrion_mobile/ui/transcript.dart';

const folder = String.fromEnvironment('MOTION_DIR');
const font = String.fromEnvironment('MOTION_FONT');
const frameTime = Duration(microseconds: 33333);
// The capture API rounds fractional pixels up. Stay just below 1280 at 592/402.
const size = Size(402, 869.18);

class Harness {
  final Scene scene;
  final captureKey = GlobalKey();
  final WidgetTester tester;
  Harness(this.tester, {Scene? source}) : scene = source ?? Scene();
  Future<void> mount({
    Size screen = size,
    bool dark = false,
    bool en = false,
    bool reduce = false,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = screen;
    tester.view.padding = const FakeViewPadding(top: 54, bottom: 34);
    tester.view.viewPadding = const FakeViewPadding(top: 54, bottom: 34);
    addTearDown(tester.view.reset);
    addTearDown(scene.dispose);
    var theme = phoneTheme(dark ? Brightness.dark : Brightness.light);
    if (font.isNotEmpty) {
      await tester.runAsync(() async {
        for (final pair in {
          'packages/cupertino_icons/CupertinoIcons':
              'packages/cupertino_icons/assets/CupertinoIcons.ttf',
          'MaterialIcons': 'fonts/MaterialIcons-Regular.otf',
        }.entries) {
          final loader = FontLoader(pair.key)
            ..addFont(rootBundle.load(pair.value));
          await loader.load();
        }
        final face = FontLoader('CJK')
          ..addFont(
            Future.value(ByteData.sublistView(File(font).readAsBytesSync())),
          );
        await face.load();
        final mono = FontLoader('monospace')
          ..addFont(
            Future.value(
              ByteData.sublistView(
                File('/System/Library/Fonts/SFNSMono.ttf').readAsBytesSync(),
              ),
            ),
          );
        mono.addFont(
          Future.value(ByteData.sublistView(File(font).readAsBytesSync())),
        );
        await mono.load();
      });
      theme = theme.copyWith(
        textTheme: theme.textTheme.apply(fontFamily: 'CJK'),
      );
    }
    await tester.pumpWidget(
      MaterialApp(
        theme: theme,
        locale: Locale(en ? 'en' : 'zh'),
        supportedLocales: const [Locale('zh'), Locale('en')],
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        builder: (ctx, child) => MediaQuery(
          data: MediaQuery.of(ctx).copyWith(disableAnimations: reduce),
          child: RepaintBoundary(key: captureKey, child: child),
        ),
        home: PhoneHome(
          remote: scene.remote,
          conversations: scene,
          preferences: Appearance(),
          disconnect: () {},
        ),
      ),
    );
    await settle();
  }

  Future<void> settle() async {
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 530));
    await tester.pump();
  }

  Future<void> capture(String name) async {
    expect(tester.takeException(), isNull, reason: name);
    if (folder.isEmpty) return;
    expect(folder, startsWith('/private/tmp/astrion-mobile-'));
    final boundary =
        captureKey.currentContext!.findRenderObject()! as RenderRepaintBoundary;
    await tester.runAsync(() async {
      final pic = await boundary.toImage(pixelRatio: 592 / 402);
      final bytes = await pic.toByteData(format: ui.ImageByteFormat.png);
      await File('$folder/$name.png').writeAsBytes(bytes!.buffer.asUint8List());
      pic.dispose();
    });
  }

  Future<void> frames(String tag, int count, {void Function(int)? step}) async {
    for (int i = 0; i < count; i++) {
      step?.call(i);
      await tester.pump(frameTime);
      await capture('${tag}_${i.toString().padLeft(2, '0')}');
    }
  }

  Finder get field => find.descendant(
    of: find.byType(Composer),
    matching: find.byType(TextField),
  );
  Finder get send => find.byKey(const ValueKey('send-stop'));
  void keyboard(double height) {
    tester.view.viewInsets = FakeViewPadding(bottom: height);
  }
}

void withSurface(String title, Future<void> Function(WidgetTester) body) {
  testWidgets(title, (tester) async {
    final old = debugDisableShadows;
    try {
      debugDisableShadows = false;
      await body(tester);
    } finally {
      debugDisableShadows = old;
    }
  });
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  withSurface(
    'single input expands in place, moves into one acknowledged bubble, streams and stops',
    (tester) async {
      final h = Harness(tester);
      await h.mount();
      await h.capture('home');
      final idle = tester.getRect(find.byType(Composer));
      expect(idle.height, closeTo(44, 1));
      await tester.tap(h.field);
      await tester.pump();
      await h.frames(
        'focus',
        12,
        step: (i) => h.keyboard(
          [
            13,
            117,
            219,
            298,
            323,
            340,
            357,
            363,
            364,
            366,
            367,
            367,
          ][i].toDouble(),
        ),
      );
      final focused = tester.getRect(find.byType(Composer));
      expect(focused.height, greaterThan(80));
      expect(focused.bottom, lessThan(500));
      await tester.enterText(h.field, '第一行');
      await tester.pump();
      await h.frames('line', 10);
      final oneLine = tester.getRect(find.byType(Composer));
      await tester.enterText(h.field, '第一行\n第二行');
      await tester.pump();
      final heights = <double>[];
      for (var i = 0; i < 8; i++) {
        await tester.pump(frameTime);
        final rect = tester.getRect(find.byType(Composer));
        expect(rect.bottom, closeTo(oneLine.bottom, .1));
        heights.add(rect.height);
        await h.capture('wrap_${i.toString().padLeft(2, '0')}');
      }
      expect(heights.first, greaterThan(oneLine.height));
      expect(heights, everyElement(closeTo(heights.first, .01)));
      expect(heights.last - oneLine.height, inInclusiveRange(17, 30));
      expect(heights.last, closeTo(heights[6], .1));
      await tester.enterText(h.field, '第一行\n第二行\n第三行');
      await tester.pump();
      await h.frames('morelines', 8);
      await h.settle();
      expect(
        tester.getSize(find.byType(Composer)).height,
        greaterThan(focused.height + 30),
      );
      await h.capture('multiline');
      h.keyboard(368.5);
      await tester.enterText(h.field, '你好');
      await tester.pump();
      await h.frames('shrink', 8);
      await h.settle();
      await h.capture('typed');
      await tester.tap(h.send);
      await tester.pump();
      await tester.pump();
      expect(h.scene.inFlight, isTrue);
      expect(find.byType(MessageFlight), findsOneWidget);
      await h.frames(
        'send',
        16,
        step: (i) {
          h.keyboard(
            [
              315,
              214,
              128,
              72,
              39,
              21,
              12,
              5,
              2,
              0,
              0,
              0,
              0,
              0,
              0,
              0,
            ][i].toDouble(),
          );
          if (i == 3) h.scene.accept();
        },
      );
      await h.settle();
      expect(find.byType(MessageFlight), findsNothing);
      expect(find.text('你好'), findsOneWidget);
      expect(h.scene.messages.length, 1);
      await h.capture('sent');
      h.scene.reply('你好呀！');
      await tester.pump();
      await h.frames(
        'stream',
        24,
        step: (i) {
          if (i == 7) h.scene.reply('你好呀！今天');
          if (i == 14) h.scene.reply('你好呀！今天想聊点什么？');
        },
      );
      await h.settle();
      expect(find.text('你好呀！今天想聊点什么？'), findsOneWidget);
      await tester.tap(h.send);
      await tester.pump();
      await h.frames('stop', 8);
      await h.settle();
      expect(h.scene.running, isFalse);
      await h.capture('reply');
      await tester.tap(find.byKey(const ValueKey('history')));
      await tester.pump();
      await h.frames('sidebar', 12);
      expect(find.text('查询任务运行时间'), findsWidgets);
      await tester.dragFrom(const Offset(355, 332), const Offset(-326, 0));
      await h.settle();
      expect(find.text('查询任务运行时间'), findsNothing);
      await tester.dragFrom(const Offset(15, 332), const Offset(310, 0));
      await h.settle();
      await tester.tap(find.text('工作区变更记录').first);
      await h.settle();
      expect(find.text('工作区变更记录'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('tab-more')));
      await tester.pump();
      await h.frames('explore', 12);
      await h.settle();
      await h.capture('explore');
      await tester.tap(find.byKey(const ValueKey('tab-home')));
      await h.settle();
      await tester.tap(find.byIcon(CupertinoIcons.ellipsis).last);
      await h.settle();
      await h.capture('menu');
    },
  );
  withSurface(
    'rapid interruptions do not clear the draft or leave a half-open panel',
    (tester) async {
      final h = Harness(tester);
      await h.mount();
      await tester.tap(h.field);
      await tester.pump(const Duration(milliseconds: 90));
      await tester.tapAt(const Offset(182, 260));
      await tester.pump(const Duration(milliseconds: 44));
      await tester.tap(h.field);
      await tester.enterText(h.field, '保留我的草稿');
      await h.settle();
      expect(tester.getSize(find.byType(Composer)).height, greaterThan(80));
      await tester.tap(find.byKey(const ValueKey('history')));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 85));
      await tester.dragFrom(const Offset(353, 336), const Offset(-331, 0));
      await h.settle();
      expect(h.scene.raw, '保留我的草稿');
      expect(find.text('保留我的草稿'), findsOneWidget);
      expect(find.text('查询任务运行时间'), findsNothing);
    },
  );
  withSurface(
    'new streamed text can be replaced or finished before its animation ends',
    (tester) async {
      final h = Harness(tester);
      h.scene.items = [
        const ChatItem(id: 'a', role: 'user', text: 'How are you?'),
      ];
      await h.mount();
      for (final answer in ['好', '好呀', '好呀 🧑‍🚀', '重新生成', '重新生成后']) {
        h.scene.reply(answer);
        await tester.pump(const Duration(milliseconds: 28));
        expect(find.text(answer), findsOneWidget);
      }
      h.scene.reply('结束', complete: true);
      await h.settle();
      expect(find.text('结束'), findsOneWidget);
      expect(find.text('重新生成后'), findsNothing);
    },
  );
  withSurface('a request needs an explicit decision on the visible device', (
    tester,
  ) async {
    final h = Harness(tester);
    h.scene.approvals = [
      const PendingAction(
        id: 'approval',
        kind: 'tool',
        title: '读取配置',
        detail: '查看项目中的配置文件',
      ),
    ];
    await h.mount();
    expect(find.text('操作批准'), findsOneWidget);
    expect(find.text('读取配置'), findsOneWidget);
    expect(find.text('Mac'), findsNothing);
    expect(h.scene.decision, isNull);
    await h.capture('approval');
    await tester.tap(find.text('拒绝'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    expect(find.text('操作批准'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 240));
    expect(h.scene.decision, 'rejected');
    expect(find.text('操作批准'), findsNothing);
  });
  withSurface(
    'local search filters before network debounce and Asta opens from dock',
    (tester) async {
      final h = Harness(tester);
      await h.mount();
      await tester.tap(find.byKey(const ValueKey('history')));
      await h.settle();
      await tester.tap(find.byIcon(CupertinoIcons.search).last);
      await h.settle();
      await tester.enterText(find.byType(TextField).last, '工作区');
      await tester.pump();
      expect(find.text('工作区变更记录'), findsWidgets);
      expect(find.text('准备一次旅行'), findsNothing);
      await h.settle();
      await h.capture('search');
      await tester.tap(find.text('工作区变更记录').first);
      await h.settle();
      expect(h.scene.id, 'chat-1');
      await tester.tap(find.byKey(const ValueKey('tab-asta')));
      await h.settle();
      expect(h.scene.current, Lane.asta);
      await h.capture('asta');
    },
  );
  withSurface('reading anchor survives a streamed append and long history', (
    tester,
  ) async {
    final h = Harness(tester);
    h.scene.items = List.generate(
      110,
      (i) => ChatItem(
        id: 'm$i',
        role: i.isEven ? 'user' : 'assistant',
        text: '第 $i 条测试消息。已经完成一些工作，检查结果如下。',
      ),
    );
    await h.mount();
    await h.settle();
    final scrollable = find
        .descendant(
          of: find.byKey(const ValueKey('transcript')),
          matching: find.byType(Scrollable),
        )
        .first;
    final position = tester.state<ScrollableState>(scrollable).position;
    expect(position.extentAfter, lessThan(3));
    await tester.drag(
      find.byKey(const ValueKey('transcript')),
      const Offset(0, 420),
    );
    await tester.pumpAndSettle();
    final where = position.pixels;
    expect(
      tester.state<TranscriptState>(find.byType(Transcript)).reading.follow,
      isFalse,
    );
    expect(position.extentAfter, greaterThan(180));
    h.scene.change([
      ...h.scene.items,
      const ChatItem(id: 'arrival', role: 'assistant', text: 'streamed'),
    ]);
    await tester.pumpAndSettle();
    expect(position.pixels, closeTo(where, 1));
    await tester.tap(find.byIcon(CupertinoIcons.arrow_down));
    await tester.pumpAndSettle();
    expect(position.extentAfter, lessThan(3));
    await h.capture('history');
  });
  for (final narrow in [true, false]) {
    withSurface('dark, accessible and compact, narrow = $narrow', (
      tester,
    ) async {
      final h = Harness(tester);
      await h.mount(
        screen: narrow ? const Size(320, 592) : size,
        dark: true,
        en: narrow,
        reduce: narrow,
      );
      await tester.tap(h.field);
      h.keyboard(narrow ? 280 : 329);
      await tester.enterText(h.field, 'Talk\nto me');
      await h.settle();
      await h.capture('compact_$narrow');
      await tester.tap(h.send);
      h.keyboard(0);
      await tester.pump();
      h.scene.accept();
      await h.settle();
      h.scene.reply(
        '### Title\n\n```dart\nprint(1);\n```\n\n - First\n - Second',
        complete: true,
      );
      await h.settle();
      await h.capture('dark_$narrow');
    });
  }
}
