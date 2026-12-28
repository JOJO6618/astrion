import 'dart:io';

import 'package:astrion_mobile/settings/host_settings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileRemote/fixture.dart';
import 'settings_test.dart' show Fixture, Json, open, tap;

/// Read real Host snapshots once, keep only redacted data in memory, then
/// replay the same settings over a deterministic fake animation clock.
class Snapshots extends Fixture {
  final values = <String, Json>{};

  @override
  Future<Json> get(String path, {String? workspace}) async {
    reads.add(path);
    return values[Uri.parse(path).path]!;
  }

  Future<void> capture() async {
    final before = HttpOverrides.current;
    HttpOverrides.global = null;
    try {
      final api = HostSettings(await connectFixture());
      try {
        for (final source in SettingSource.values) {
          final data = await api.read(
            source,
            workspace: source == SettingSource.paths ? 'default' : null,
          );
          values[source.endpoint] = data;
        }
        for (
          int i = 0;
          i < 6 &&
              values[SettingSource.storage.endpoint]?['data']['scanning'] ==
                  true;
          i++
        ) {
          await Future<void>.delayed(const Duration(milliseconds: 300));
          values[SettingSource.storage.endpoint] = await api.read(
            SettingSource.storage,
          );
        }
      } finally {
        await closeFixture();
      }
    } finally {
      HttpOverrides.global = before;
    }
  }
}

void main() {
  testWidgets(
    'each settings section opens with Rust fixture values on a narrow phone',
    (t) async {
      FlutterSecureStorage.setMockInitialValues({});
      final fixture = Snapshots();
      await t.runAsync(fixture.capture);
      expect(t.takeException(), isNull, reason: 'isolated HTTPS fixture');
      expect(fixture.values.length, SettingSource.values.length);
      await open(t, fixture);
      for (final name in [
        'Personalization',
        'General',
        'Desktop & message display',
        'Chat settings',
        'Providers',
        'Models',
        'Model preferences',
        'ChatGPT subscription',
        'Workspaces & permissions',
        'Remote control',
        'Search & extraction',
        'Tools & skills',
        'MCP',
        'Memory & context',
        'Files',
        'Built-in browser',
        'Desktop features',
        'Asta',
        'Dream',
        'Subagents',
        'Review agents',
        'Usage',
        'Storage',
      ]) {
        await tap(t, name);
        expect(find.text(name), findsWidgets, reason: name);
        expect(find.text('Retry'), findsNothing, reason: name);
        expect(find.byType(ListView), findsOneWidget, reason: name);
        final list = find.byType(ListView).first;
        await t.drag(list, const Offset(0, -340));
        await t.pumpAndSettle();
        expect(t.takeException(), isNull, reason: name);
        Navigator.of(t.element(list)).pop();
        await t.pumpAndSettle();
      }
      expect(fixture.writes, isEmpty);
      final paths = fixture.reads.map((p) => Uri.parse(p).path).toSet();
      expect(paths, containsAll(SettingSource.values.map((e) => e.endpoint)));
    },
    timeout: const Timeout(Duration(minutes: 3)),
    skip: !Platform.environment.containsKey('MOBILE_TEST_RELAY'),
  );
}
