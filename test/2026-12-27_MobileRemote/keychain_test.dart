import 'package:astrion_mobile/connect/connect_gate.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const store = MethodChannel('plugins.it_nomads.com/flutter_secure_storage');
  for (final code in [null, -34018, -25308]) {
    testWidgets('new installation or Keychain status $code', (tester) async {
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(store, (call) async {
        expect(call.method, 'read');
        if (code == null) return null;
        throw PlatformException(
          code: 'Unexpected security result code',
          message: 'do not display raw native errors',
          details: code,
        );
      });
      addTearDown(() => messenger.setMockMethodCallHandler(store, null));
      await tester.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.light),
          home: ConnectGate(
            builder: (_, _, _) => const Text('unexpected sign-in'),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(TextField), findsOneWidget);
      expect(find.text('unexpected sign-in'), findsNothing);
      expect(find.textContaining('raw native'), findsNothing);
      if (code == null) {
        expect(find.byType(SnackBar), findsNothing);
      } else {
        expect(find.textContaining('($code)'), findsOneWidget);
      }
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    });
  }
}
