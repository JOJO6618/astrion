import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-28_MobileReadingPosition/reading_test.dart'
    show DrawerFixture;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('Android settles without a full-screen foreground mask', (
    t,
  ) async {
    t.view.devicePixelRatio = 3.5;
    t.view.physicalSize = const Size(1440, 3200);
    t.view.viewPadding = const FakeViewPadding(top: 124);
    addTearDown(t.view.reset);
    final drawer = DrawerFixture(t);
    await drawer.mount();
    Iterable<ShaderMaskLayer> masks() => t.layers.whereType<ShaderMaskLayer>();
    Iterable<BackdropFilter> bands() => t
        .widgetList<BackdropFilter>(find.byType(BackdropFilter))
        .where((b) => b.blendMode == BlendMode.src && b.enabled);
    for (final p in [.7, .989, .99, .999, 1.0, .95, .6, .999, 1.0]) {
      drawer.progress.value = p;
      await t.pump();
      expect(masks(), isEmpty, reason: 'progress $p');
      expect(bands(), isEmpty);
    }
    await drawer.move(50);
    await t.pump();
    expect(masks(), isEmpty);
    expect(bands(), isEmpty);
    final filters = t.layers.whereType<ImageFilterLayer>();
    expect(filters, hasLength(1));
    final first = filters.single.imageFilter;
    for (final layer in t.layers.whereType<BackdropFilterLayer>()) {
      for (var parent = layer.parent; parent != null; parent = parent.parent) {
        expect(parent, isNot(isA<ShaderMaskLayer>()));
      }
    }
    await drawer.close();
    await drawer.open();
    await t.pump();
    expect(drawer.position.pixels, closeTo(50, .01));
    expect(masks(), isEmpty);
    expect(bands(), isEmpty);
    expect(t.layers.whereType<ImageFilterLayer>().single.imageFilter, first);
    await drawer.move(0);
    await t.pump();
    expect(masks(), isEmpty);
    expect(bands(), isEmpty);
    expect(t.layers.whereType<ImageFilterLayer>(), isEmpty);
    await t.pumpWidget(const SizedBox.shrink());
  });
}
