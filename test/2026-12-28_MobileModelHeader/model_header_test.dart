import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/model_slider.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileNativeMenus/menu_preview.dart' show MenuScene;

void main() {
  for (final size in [const Size(430, 932), const Size(568, 320)]) {
    testWidgets('model header precedes the rail and accepts taps at $size', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = size;
      addTearDown(tester.view.reset);
      final scene = MenuScene()..current = Lane.agent;
      addTearDown(scene.dispose);
      await tester.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.light),
          home: const Scaffold(body: Text('conversation')),
        ),
      );
      final context = tester.element(find.text('conversation'));
      final result = showModelPicker(context, scene);
      await tester.pumpAndSettle();

      // Stack paints in child order. Widget tests cannot see the final UIKit
      // composite, so guard the order separately from the simulator pixel test.
      final layers = tester.widgetList<Widget>(
        find.byWidgetPredicate(
          (w) => w is PhoneSheetHeader || w is ModelEffortSlider,
        ),
      );
      expect(
        layers,
        orderedEquals([isA<PhoneSheetHeader>(), isA<ModelEffortSlider>()]),
      );
      final field = find.byType(TextField);
      await tester.tap(field);
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(field).focusNode!.hasFocus, isTrue);
      await tester.enterText(field, 'Astra');
      await tester.pumpAndSettle();
      expect(find.byType(ModelEffortSlider), findsNothing);
      await tester.enterText(field, '');
      await tester.pumpAndSettle();
      expect(find.byType(ModelEffortSlider), findsOneWidget);
      await tester.tap(find.byType(SheetCloseButton));
      await tester.pumpAndSettle();
      expect(await result, isNull);

      final manage = showModelPicker(context, scene);
      await tester.pumpAndSettle();
      await tester.tap(
        find.byWidgetPredicate(
          (w) => w is Tap && (w.label == 'Manage models' || w.label == '管理模型'),
        ),
      );
      await tester.pumpAndSettle();
      expect(await manage, isTrue);
    });
  }
}
