import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/model_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/scene.dart';
import '../2026-12-27_MobileModels/fixture.dart' as fixture;

class _Catalogue extends Scene {
  final choices = List.generate(
    960,
    (i) => ModelChoice(
      key: 'p${i ~/ 12}/m$i',
      name: 'Model $i',
      providerId: 'p${i ~/ 12}',
      provider: 'Provider ${i ~/ 12}',
      thinking: true,
      efforts: const ['low', 'high'],
    ),
  );
  @override
  List<ModelChoice> get models => choices;
  @override
  String get model => choices[893].key;
  @override
  bool get modelBusy => false;
  void notifyUnrelated() => notifyListeners();
}

void main() {
  testWidgets(
    'a large catalogue starts at the selected row and builds only nearby headings',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(402, 874);
      addTearDown(t.view.reset);
      final data = _Catalogue();
      addTearDown(data.dispose);
      await t.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.light),
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () => showModelPicker(context, data),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await t.tap(find.text('open'));
      await t.pump();
      final selected = find.byKey(
        ValueKey('model-${data.model}'),
        skipOffstage: false,
      );
      final headers = find.byType(PinnedHeaderSliver, skipOffstage: false);
      final startCount = headers.evaluate().length;
      final initiallyBuilt = selected.evaluate().length;
      final list = find.byType(CustomScrollView);
      final controller = t.widget<CustomScrollView>(list).controller!;
      final initialPosition = controller.offset;
      await t.pumpAndSettle();
      expect(startCount, lessThan(6));
      expect(initiallyBuilt, 1);
      expect(initialPosition, greaterThan(40000));
      expect(controller.offset, initialPosition);
      expect(t.getCenter(selected).dy, closeTo(t.getCenter(list).dy, 2));
      final previous = t.widget(selected);
      data.notifyUnrelated();
      await t.pump();
      expect(t.widget(selected), same(previous));
      controller.jumpTo(0);
      await t.pumpAndSettle();
      expect(find.text('Provider 0'), findsOneWidget);
      expect(find.text('Provider 74'), findsNothing);
      await t.enterText(find.byType(TextField), 'model 893');
      await t.pumpAndSettle();
      expect(selected, findsOneWidget);
      await t.enterText(find.byType(TextField), '');
      await t.pumpAndSettle();
      expect(t.getCenter(selected).dy, closeTo(t.getCenter(list).dy, 2));
      Navigator.pop(t.element(list));
      await t.pumpAndSettle();
    },
  );

  test('hidden model filtering reuses only the current catalogue', () async {
    final host = fixture.ModelHost()..hidden.add(fixture.simple);
    final c = await fixture.controller(host, Lane.agent);
    final first = c.models;
    expect(first.any((m) => m.key == fixture.simple), isFalse);
    expect(c.models, same(first));
    c.setHiddenModels([fixture.other]);
    expect(c.models, isNot(same(first)));
    expect(c.models.any((m) => m.key == fixture.simple), isTrue);
    expect(c.models.any((m) => m.key == fixture.other), isFalse);
    final second = c.models;
    await c.switchLane(Lane.chat);
    expect(c.models, isNot(same(second)));
  });
}
