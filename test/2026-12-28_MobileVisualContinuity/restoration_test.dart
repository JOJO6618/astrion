import 'dart:async';

import 'package:astrion_mobile/ui/ios_surface.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final kind in [SurfaceKind.top, SurfaceKind.history]) {
    testWidgets(
      'retain $kind backing until the native restore has been acknowledged',
      (tester) async {
        final messenger = tester.binding.defaultBinaryMessenger;
        final channels = <MethodChannel>[];
        final completions = <Completer<void>>[];
        messenger.setMockMethodCallHandler(SystemChannels.platform_views, (
          call,
        ) async {
          if (call.method != 'create') return null;
          final channel = MethodChannel(
            '${IosSurface.viewType}/${call.arguments['id']}',
          );
          channels.add(channel);
          messenger.setMockMethodCallHandler(channel, (change) async {
            expect(change.method, 'update');
            if (change.arguments['restoreBackdrop'] == true) {
              final wait = Completer<void>();
              completions.add(wait);
              await wait.future;
            }
            return null;
          });
          return null;
        });
        addTearDown(() {
          messenger.setMockMethodCallHandler(
            SystemChannels.platform_views,
            null,
          );
          for (final channel in channels) {
            messenger.setMockMethodCallHandler(channel, null);
          }
        });
        const blurKey = ValueKey('transition-blur');
        final blur = find.byKey(blurKey);
        final platform = find.byType(UiKitView);
        Future<void> show(bool hidden) => tester.pumpWidget(
          Directionality(
            textDirection: TextDirection.ltr,
            child: MaterialCapture(
              active: hidden,
              child: IosSurface(
                kind: kind,
                dark: false,
                underlay: const SizedBox.expand(key: blurKey),
              ),
            ),
          ),
        );
        await show(false);
        await tester.pump();
        expect(blur, findsOneWidget);
        expect(completions, hasLength(1));
        completions.single.complete();
        await tester.pumpAndSettle();
        expect(blur, findsNothing);
        final retained = tester.state(platform);
        await show(true);
        expect(blur, findsOneWidget);
        expect(platform, findsNothing);
        await show(false);
        await tester.pump(const Duration(milliseconds: 100));
        expect(tester.state(platform), same(retained));
        expect(blur, findsOneWidget);
        expect(completions, hasLength(2));
        // Re-enter before the previous restoration can finish.
        await show(true);
        completions[1].complete();
        await tester.pumpAndSettle();
        expect(blur, findsOneWidget);
        await show(false);
        expect(blur, findsOneWidget);
        completions[2].complete();
        await tester.pump();
        expect(blur, findsOneWidget);
        await tester.pumpAndSettle();
        expect(blur, findsNothing);
        expect(tester.state(platform), same(retained));
        expect(channels, hasLength(1));
        await tester.pumpWidget(const SizedBox());
        await tester.pump();
      },
      variant: TargetPlatformVariant.only(TargetPlatform.iOS),
    );
  }
}
