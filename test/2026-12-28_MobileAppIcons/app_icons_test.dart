import 'dart:convert';
import 'dart:io';

import 'package:astrion_mobile/settings/app_icons.dart';
import 'package:astrion_mobile/settings/app_icon_picker.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileSettings/settings_test.dart' as settings;

void expectRgbPng(String path, int pixels) {
  final file = File(path).openSync();
  try {
    final header = file.readSync(26);
    expect(header.take(8), [137, 80, 78, 71, 13, 10, 26, 10], reason: path);
    final data = header.buffer.asByteData();
    expect(data.getUint32(16), pixels, reason: path);
    expect(data.getUint32(20), pixels, reason: path);
    expect(header[24], 8, reason: path);
    expect(header[25], 2, reason: 'Expected RGB in $path');
  } finally {
    file.closeSync();
  }
}

void expectAlternate(String id) {
  const slots = {
    'iphone': {
      '20': [2, 3],
      '29': [2, 3],
      '40': [2, 3],
      '60': [2, 3],
    },
    'ipad': {
      '20': [1, 2],
      '29': [1, 2],
      '40': [1, 2],
      '76': [2],
      '83.5': [2],
    },
  };
  const sizes = [20, 29, 40, 58, 60, 80, 87, 120, 152, 167, 180];
  final root = 'ios/Runner/Assets.xcassets/$id.appiconset';
  expectRgbPng('artwork/app_icons/$id.png', 1024);
  final spec = jsonDecode(File('$root/Contents.json').readAsStringSync());
  expect(
    spec['images'],
    unorderedEquals([
      for (final device in slots.entries)
        for (final size in device.value.entries)
          for (final scale in size.value)
            {
              'idiom': device.key,
              'size': '${size.key}x${size.key}',
              'scale': '${scale}x',
              'filename':
                  'icon_${(double.parse(size.key) * scale).round()}.png',
            },
    ]),
    reason: id,
  );
  expect(
    Directory(root).listSync().map((f) => f.path.split('/').last),
    unorderedEquals(['Contents.json', for (final px in sizes) 'icon_$px.png']),
    reason: id,
  );
  for (final px in sizes) {
    expectRgbPng('$root/icon_$px.png', px);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'every selectable icon has matching iOS, Android and preview resources',
    () {
      const primary = 'asta_close_apricot';
      final ios = Directory('ios/Runner/Assets.xcassets')
          .listSync()
          .whereType<Directory>()
          .map((d) => d.path.split('/').last)
          .where((n) => n.endsWith('.appiconset'))
          .map((n) => n.split('.').first)
          .map((n) => n == 'AppIcon' ? primary : n)
          .toSet();
      final android = File(
        'android/app/src/main/AndroidManifest.xml',
      ).readAsStringSync();
      final ids = RegExp(
        r'\.launcher\.(asta_[a-z_]+)"',
      ).allMatches(android).map((m) => m[1]!).toList();
      expect(AppIconChoice.primary.id, primary);
      expect(AppIconChoice.catalog, hasLength(241));
      expect(ios, AppIconChoice.catalog.keys.toSet());
      expect(ids, unorderedEquals(ios));
      expect(
        RegExp(
          '<activity-alias [^>]*android:enabled="true"',
        ).allMatches(android).single[0],
        contains(primary),
      );
      for (final icon in AppIconChoice.catalog.values) {
        expect(File(icon.asset).existsSync(), isTrue, reason: icon.asset);
        if (icon.id == primary) continue;
        if (icon.pose == IconPose.original) {
          expect(icon.asset, 'assets/launcher/asta_original.png');
          expect(
            File(
              'ios/Runner/Assets.xcassets/asta_original.appiconset/Icon-App-1024x1024@1x.png',
            ).existsSync(),
            isTrue,
          );
          for (final scale in ['m', 'h', 'xh', 'xxh', 'xxxh']) {
            final folder = 'android/app/src/main/res/mipmap-${scale}dpi';
            expect(File('$folder/asta_original.png').existsSync(), isTrue);
            expect(File('$folder/asta_original.webp').existsSync(), isFalse);
          }
          continue;
        }
        expect(
          File(
            'android/app/src/main/res/mipmap-xxxhdpi/${icon.id}.webp',
          ).existsSync(),
          isTrue,
        );
        expectAlternate(icon.id);
      }
    },
  );

  testWidgets(
    'settings previews locally, applies once and restores the primary icon',
    (t) async {
      FlutterSecureStorage.setMockInitialValues({});
      final remote = settings.Fixture();
      final changes = <String>[];
      var selected = AppIconChoice.primary.id;
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(DeviceIcons.channel, (call) async {
        if (call.method == 'apply') {
          selected = call.arguments as String;
          changes.add(selected);
        }
        return selected;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(DeviceIcons.channel, null),
      );
      Future<void> option(String label) async {
        final item = find.byWidgetPredicate(
          (w) => w is Tap && w.label == label,
        );
        await t.ensureVisible(item);
        await t.pumpAndSettle();
        await t.tap(item);
        await t.pumpAndSettle();
      }

      Future<void> apply() async {
        final item = find.descendant(
          of: find.byType(AppIconPicker),
          matching: find.text('应用图标'),
        );
        await t.ensureVisible(item);
        await t.pumpAndSettle();
        await t.tap(item);
        await t.pumpAndSettle();
      }

      await settings.open(t, remote, zh: true);
      await settings.tap(t, '应用图标');
      expect(find.byType(AppIconPicker), findsOneWidget);
      expect(find.text('背景颜色'), findsNothing);
      await option('抬头');
      await option('薄荷');
      await option('极光紫');
      expect(changes, isEmpty);
      await apply();
      expect(changes, ['asta_up_mint_aurora']);
      await settings.tap(t, '应用图标');
      expect(find.text('极光紫'), findsOneWidget);
      await settings.tap(t, '恢复默认');
      expect(changes, hasLength(1));
      await apply();
      expect(changes.last, AppIconChoice.primary.id);
      expect(remote.writes, isEmpty);
      expect(t.takeException(), isNull);
    },
  );
}
