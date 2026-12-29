import 'dart:async';
import 'dart:io';

import 'package:astrion_mobile/connect/connect_gate.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/session.dart';
import 'package:astrion_mobile/ui/composer.dart';
import 'package:astrion_mobile/ui/home.dart';
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileRemote/fixture.dart' as fixture;

const _prompt = 'Mobile round trip';
const _reply =
    'Mobile web fixture reply: the task survived the disconnected client.';

/// Flutter normally replaces all HttpClients with a fixed 400 response. This
/// test instead uses the isolated loopback Relay, locally generated test CA
/// and the production client with certificate verification left enabled.
class _Binding extends AutomatedTestWidgetsFlutterBinding {
  @override
  bool get overrideHttpClient => false;
}

/// Used only after the first online session has been completely unmounted.
/// New HttpClients have no working socket, including the registration probe.
class _Offline extends HttpOverrides {
  int attempts = 0;
  @override
  HttpClient createHttpClient(SecurityContext? context) =>
      super.createHttpClient(context)
        ..connectionFactory = (url, proxyHost, proxyPort) async {
          attempts++;
          throw const SocketException('offline test');
        };
}

Widget _app(Widget home) => MaterialApp(
  theme: phoneTheme(Brightness.light),
  locale: const Locale('en'),
  supportedLocales: const [Locale('zh'), Locale('en')],
  localizationsDelegates: GlobalMaterialLocalizations.delegates,
  home: home,
);

Future<void> _frames(
  WidgetTester tester,
  String phase,
  bool Function() ready, {
  int limit = 1000,
}) async {
  // The display clock is virtual, while the TLS sockets are real. Yield to
  // the Dart event loop between frames so both can make forward progress.
  for (int i = 0; i < limit; i++) {
    await tester.pump(const Duration(milliseconds: 48));
    if (ready()) return;
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 40)),
    );
  }
  fail('Timed out in $phase');
}

void main() {
  _Binding();
  testWidgets(
    'PhoneHome enters a message over TLS, then cold-opens paired history with no sockets',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(402, 874);
      tester.view.padding = const FakeViewPadding(top: 54, bottom: 34);
      tester.view.viewPadding = const FakeViewPadding(top: 54, bottom: 34);
      addTearDown(tester.view.reset);
      FlutterSecureStorage.setMockInitialValues({});
      final preferences = Appearance();
      final phone = (await tester.runAsync(fixture.connectFixture))!;
      final online = Conversations(phone);
      Conversations? offline;
      final previous = HttpOverrides.current;
      var retired = false;
      try {
        await tester.pumpWidget(
          _app(
            PhoneHome(
              remote: phone,
              conversations: online,
              preferences: preferences,
              disconnect: () {},
            ),
          ),
        );
        await _frames(
          tester,
          'online startup',
          () => online.canSend && online.models.isNotEmpty,
        );
        expect(online.error, isNull);
        final field = find.descendant(
          of: find.byType(Composer),
          matching: find.byType(TextField),
        );
        await tester.tap(field);
        tester.view.viewInsets = const FakeViewPadding(bottom: 344);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 500));
        await tester.enterText(field, _prompt);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 500));
        await tester.pump();
        expect(tester.widget<TextField>(field).controller!.text, _prompt);
        final send = find.byKey(const ValueKey('send-stop')).hitTestable();
        expect(send, findsOneWidget);
        await tester.tap(send);
        tester.view.viewInsets = const FakeViewPadding();
        await tester.pump();
        expect(online.sending, isTrue);
        final optimistic = online.messages.single;
        expect(optimistic.optimistic, isTrue);
        expect(optimistic.text, _prompt);
        await _frames(
          tester,
          'acknowledged user message',
          () => !online.sending && online.conversationId != null,
        );
        expect(online.messages.first.id, optimistic.id);
        await _frames(
          tester,
          'final streamed text',
          () =>
              !online.running &&
              online.messages.last.text == _reply &&
              online.history.isNotEmpty,
        );
        await tester.pump(const Duration(milliseconds: 520));
        expect(find.text(_prompt), findsOneWidget);
        expect(find.text(_reply), findsOneWidget);
        final conversation = online.conversationId;
        expect(online.history.any((t) => t.id == conversation), isTrue);
        final saved = fixture.saved!;
        await tester.pumpWidget(const SizedBox.shrink());
        online.dispose();
        retired = true;
        await tester.pump();
        await deviceStorage.write(
          key: 'astrion.mobile.session.v1',
          value: saved,
        );

        // A newly built production connection gate must recover the same scope
        // before its first network request can succeed. No Remote is injected.
        final blocked = _Offline();
        HttpOverrides.global = blocked;
        await tester.pumpWidget(
          _app(
            ConnectGate(
              builder: (context, remote, disconnect) {
                offline ??= Conversations(remote);
                return PhoneHome(
                  remote: remote,
                  preferences: preferences,
                  disconnect: disconnect,
                  conversations: offline,
                );
              },
            ),
          ),
        );
        await _frames(
          tester,
          'cold paired app with disabled sockets',
          () =>
              blocked.attempts > 0 &&
              offline?.cached == true &&
              offline?.historyCached == true &&
              offline?.offline == true,
          limit: 90,
        );
        expect(find.byType(PhoneHome), findsOneWidget);
        expect(offline!.remote.scope, phone.scope);
        expect(offline!.conversationId, conversation);
        expect(offline!.canSend, isFalse);
        expect(offline!.pending, isEmpty);
        expect(offline!.running, isFalse);
        expect(offline!.history.any((t) => t.id == conversation), isTrue);
        await tester.pump(const Duration(milliseconds: 500));
        expect(find.text(_prompt), findsOneWidget);
        expect(find.text(_reply), findsOneWidget);
        final attempts = blocked.attempts;
        await tester.tap(find.byKey(const ValueKey('history')));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 540));
        final cached = offline!.sections.singleWhere(
          (s) =>
              s.lane == offline!.lane &&
              s.threads.any((t) => t.id == conversation),
        );
        expect(cached.cached, isTrue);
        expect(cached.error, isNull);
        final section = find.byKey(ValueKey('section:${cached.key}'));
        expect(section, findsOneWidget);
        expect(
          find.descendant(of: section, matching: find.text('Cached')),
          findsOneWidget,
        );
        final row = find.descendant(
          of: section,
          matching: find.byKey(ValueKey('thread:${cached.key}:$conversation')),
        );
        expect(row, findsOneWidget);
        expect(
          blocked.attempts,
          attempts,
          reason: 'The offline drawer should read local history only',
        );
        await tester.tap(row);
        await tester.pump();
        expect(offline!.conversationId, conversation);
        expect(offline!.cached, isTrue);
        expect(
          blocked.attempts,
          attempts,
          reason: 'Reopening the cached thread must not refetch it',
        );
      } finally {
        HttpOverrides.global = previous;
        await tester.pumpWidget(const SizedBox.shrink());
        if (!retired) online.dispose();
        offline?.dispose();
        preferences.dispose();
        // The live Host has pooled connections owned by the widget clock.
        // Keep pumping that clock until logout has closed its sockets.
        var closed = false;
        final closing = fixture.closeFixture().whenComplete(
          () => closed = true,
        );
        await _frames(tester, 'session teardown', () => closed);
        await closing;
        await tester.pump(const Duration(seconds: 1));
      }
    },
    skip: Platform.environment['MOBILE_TEST_RELAY'] == null,
    timeout: const Timeout(Duration(minutes: 5)),
  );
}
