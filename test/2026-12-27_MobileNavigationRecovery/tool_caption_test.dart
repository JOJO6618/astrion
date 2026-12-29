import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/messages.dart';
import 'package:astrion_mobile/ui/summary_motion.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart' show Harness;

List<ChatItem> _update(String status, {String? intent}) => liveItems(
  {
    'messages': [
      {
        'actions': [
          {
            'type': 'tool',
            'tool': {
              'name': 'write_file',
              'preparingId': 'op',
              'status': status,
              'arguments': <String, dynamic>{},
              if (intent != null) 'intent_full': intent,
            },
          },
        ],
      },
    ],
  },
  Lane.agent,
  'one',
);

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  tearDown(() => setConversationLocale(null));
  for (final en in [false, true]) {
    testWidgets(
      'write progress uses the desktop caption until intent arrives, en=$en',
      (t) async {
        setConversationLocale(en ? 'en' : 'zh');
        final h = Harness(t);
        h.scene
          ..id = 'example'
          ..current = Lane.agent
          ..active = true
          ..items = _update('preparing');
        await h.mount(en: en);
        final preparing = en ? 'Preparing to write file' : '准备写入文件';
        final running = en ? 'Writing file...' : '正在写入文件';
        final intent = en ? 'Save the itinerary' : '保存旅行安排';
        final motion = find.byType(SummaryMotion);
        final owner = t.element(motion);
        expect(find.text(preparing), findsOneWidget);
        expect(find.text(en ? 'Write' : '写入'), findsNothing);
        h.scene.change(_update('running'));
        await h.settle();
        // The outgoing label is removed when the 690 ms reel has finished.
        await t.pump(const Duration(milliseconds: 200));
        expect(t.element(motion), same(owner));
        expect(find.text(running), findsOneWidget);
        expect(find.text(preparing), findsNothing);
        h.scene.change(_update('running', intent: intent));
        await h.settle();
        // The outgoing label is removed when the 690 ms reel has finished.
        await t.pump(const Duration(milliseconds: 200));
        expect(t.element(motion), same(owner));
        expect(find.text(intent), findsOneWidget);
        expect(find.text(running), findsNothing);
      },
    );
  }
}
