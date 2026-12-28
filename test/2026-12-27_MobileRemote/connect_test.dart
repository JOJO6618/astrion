import 'package:astrion_mobile/connect/connect_gate.dart';
import 'package:astrion_mobile/connect/session_store.dart';
import 'package:astrion_mobile/language.dart';
import 'package:astrion_mobile/network/remote.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('strict sender and no external credentials', () {
    expect(serverOrigin(' Example.COM:443/ '), 'https://example.com');
    expect(serverOrigin('https://[::1]:8443'), 'https://[::1]:8443');
    for (final input in [
      'http://x.test',
      'https://x.test:65536',
      'https://x.test:',
      '//x.test',
      'https://x.test?x',
      'x.test:4/fail',
      'x.test@other.test',
      'x.test#bad',
    ]) {
      expect(() => serverOrigin(input), throwsA(isA<RemoteError>()));
    }
  });
  for (final zh in [false, true]) {
    testWidgets('Connection is local and usable at narrow width ($zh)', (
      tester,
    ) async {
      FlutterSecureStorage.setMockInitialValues({});
      tester.view.physicalSize = const Size(320, 521);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final locale = Locale(zh ? 'zh' : 'en');
      setConversationLocale(locale.languageCode);
      addTearDown(() => setConversationLocale(null));
      await tester.pumpWidget(
        MaterialApp(
          locale: locale,
          supportedLocales: [locale],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          theme: phoneTheme(zh ? Brightness.light : Brightness.dark),
          home: ConnectGate(
            builder: (_, _, _) => const Text('unexpected connection'),
          ),
        ),
      );
      expect(find.text('Astrion Remote'), findsOneWidget);
      expect(find.byType(TextField), findsOneWidget);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byType(TextField),
        'http://untrusted.example',
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text(zh ? '连接' : 'Connect'));
      await tester.pumpAndSettle();
      final notice = find.byKey(const ValueKey('top-notice'));
      expect(find.byType(SnackBar), findsNothing);
      expect(notice, findsOneWidget);
      expect(tester.getRect(notice).right, closeTo(306, .1));
      expect(tester.getRect(notice).top, closeTo(56, .1));
      expect(
        find.descendant(
          of: notice,
          matching: find.text(
            zh
                ? '请输入 HTTPS 域名，可包含端口'
                : 'Enter an HTTPS domain with an optional port',
          ),
        ),
        findsOneWidget,
      );
      expect(find.text('unexpected connection'), findsNothing);
      expect(activeRemote, isNull);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    });
  }
}
