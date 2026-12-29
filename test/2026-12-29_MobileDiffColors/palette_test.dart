import 'package:astrion_mobile/data/wire.dart' show parseActions;
import 'package:flutter/material.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import '../2026-12-27_MobileFrontend/home_test.dart' show Harness, withSurface;
import '../2026-12-29_MobileToolResults/output_test.dart' show open;
import '../2026-12-29_MobileToolResults/report_test.dart' show step;

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  const edit = {'old_string': 'oldValue', 'new_string': 'newValue'};
  for (final dark in [false, true]) {
    final theme = dark ? 'dark' : 'light';
    final add = dark ? const Color(0xff81d7a1) : const Color(0xff10b981);
    final remove = dark ? const Color(0xffff7067) : const Color(0xffdc2626);
    final addFill = dark ? add : const Color(0xff16a34a);
    final alpha = dark ? .09 : .12;

    void checkLine(WidgetTester t, String label, Color text, Color fill) {
      final line = find.text(label);
      expect(t.widget<Text>(line).style?.color, text);
      final box = find.ancestor(of: line, matching: find.byType(ColoredBox));
      expect(
        t.widget<ColoredBox>(box.first).color,
        fill.withValues(alpha: alpha),
      );
    }

    withSurface('$theme edit preview colors', (t) async {
      final h = Harness(t);
      h.scene
        ..id = 'a'
        ..approvals = parseActions(
          {
            'pending_tool_approvals': [
              {
                'approval_id': 'edit',
                'tool_name': 'edit_file',
                'preview': {'file_path': 'work.dart'},
                'arguments': {
                  'file_path': 'work.dart',
                  'replacements': [edit],
                },
              },
            ],
          },
          'one',
          'run-a',
        );
      await h.mount(dark: dark);
      checkLine(t, '− oldValue', remove, remove);
      checkLine(t, '+ newValue', add, addFill);
    });

    withSurface('$theme tool diff colors', (t) async {
      final item = step(
        'edit_file',
        {'file_path': 'work.dart'},
        {
          'success': true,
          'replacements': 1,
          'details': [
            {
              ...edit,
              'status': 'success',
              'matched_lines': [12],
            },
          ],
        },
      );
      await open(t, item, dark: dark);
      checkLine(t, 'oldValue', remove, remove);
      checkLine(t, 'newValue', add, addFill);
    });
  }
}
