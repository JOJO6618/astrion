import 'dart:math';

import 'package:astrion_mobile/ui/welcome_copy.dart';
import 'package:flutter_test/flutter_test.dart';
import 'catalog_probe.dart' show catalogRows;

void main() {
  test('all approved day, time, name, workspace and voice combinations', () {
    final rows = catalogRows().toList();
    final scenarios = <(String, String, String, String, String)>{};
    final chat = <(String, String)>{};
    final agent = <(String, String, String)>{};
    final ids = <String>{};
    for (final r in rows) {
      scenarios.add((r[0], r[1], r[3], r[4], r[5]));
      ids.addAll(r[9].split(' · '));
      if (r[2] == 'Chat') {
        chat.add((r[6], r[7]));
      } else {
        agent.add((r[6], r[7], r[8]));
      }
      if (r[6].contains('Harry') != (r[3] == '带称呼') ||
          r[7].contains('agents') != (r[4] == '短名称') ||
          r[6].contains('夜猫子，Harry') ||
          r[6].contains('周') &&
              RegExp('早安|早上|上午|中午|午安|下午|晚上|深夜').hasMatch(r[6]) ||
          r[6].contains('周') && r[7].contains('周')) {
        fail(r.toString());
      }
    }
    expect(rows.length, 13523);
    expect(scenarios.length, 7 * 6 * 2 * 4 * 3);
    expect(ids.length, 21 + 38 + 44);
    expect(chat.length, 576);
    expect(agent.length, 2499);
  });

  test('local time boundaries, weekday priority, exclusions and English', () {
    const starts = {
      0: 'H01',
      5: 'H04',
      11: 'H07',
      14: 'H09',
      18: 'H11',
      22: 'H11',
    };
    for (var day = 0; day < 7; day++) {
      for (var hour = 0; hour < 24; hour++) {
        final when = DateTime(2026, 12, 28 + day, hour, 59);
        final first = starts.entries.lastWhere((e) => e.key <= hour).value;
        final options = welcomeChoices(
          when,
          agent: false,
          named: false,
        ).toList();
        expect(options.first.headingId, first);
        final weekly = switch (when.weekday) {
          DateTime.monday => hour >= 5 && hour < 11,
          DateTime.wednesday => hour >= 11 && hour < 18,
          DateTime.friday => hour >= 14 && hour < 22,
          DateTime.saturday || DateTime.sunday => hour >= 5 && hour < 22,
          _ => false,
        };
        expect(options.any((e) => e.weekly), weekly, reason: '$when');
        expect(
          options
              .where((e) => e.headingId == 'H02')
              .any((e) => const {'C08', 'C09', 'C11'}.contains(e.questionId)),
          isFalse,
        );
        expect(options.any((e) => e.headingId == 'H13'), hour >= 22);
        for (final mode in [false, true]) {
          for (final choice in welcomeChoices(when, agent: mode, named: true)) {
            final title = choice.heading(zh: false, name: 'Ren');
            final text = choice.question(zh: false, workspace: 'today');
            if (!title.contains('Ren') ||
                RegExp('[一-龥{}]').hasMatch(title + text) ||
                !text.endsWith('?') ||
                (mode && !text.contains('today'))) {
              fail('$title $text');
            }
          }
        }
      }
    }
  });

  test('name, weekday and tone weights apply before selecting a sentence', () {
    final picker = WelcomePicker(
      random: Random(42),
      now: () => DateTime(2026, 12, 26, 15),
    );
    var named = 0, weekly = 0;
    final byTone = List.filled(3, 0);
    const count = 10000;
    String? last;
    for (var i = 0; i < count; i++) {
      final choice = picker.forPage(Object(), agent: true);
      if (choice.named) named++;
      if (choice.weekly) weekly++;
      byTone[choice.tone.index]++;
      if (choice.questionId == last) fail('consecutive duplicate $last');
      last = choice.questionId;
    }
    expect(named / count, closeTo(.40, .025));
    expect(weekly / count, closeTo(.40, .025));
    for (final (i, p) in [.5, .35, .15].indexed) {
      expect(byTone[i] / count, closeTo(p, .025));
    }
  });

  test('one draw per page, with no replacement inside user-supplied names', () {
    var now = DateTime(2026, 12, 29, 16);
    final picker = WelcomePicker(random: Random(17), now: () => now);
    final owner = Object();
    final first = picker.forPage(owner, agent: true);
    now = DateTime(2026, 12, 30, 2);
    expect(picker.forPage(owner, agent: true), same(first));
    expect(picker.forPage(owner, agent: false).questionId, startsWith('C'));
    expect(
      picker.forPage(Object(), agent: true).headingId,
      anyOf('H01', 'H02', 'H03'),
    );
    final build = welcomeChoices(
      now,
      agent: true,
      named: true,
    ).firstWhere((e) => e.questionId == 'A05');
    expect(build.question(zh: true, workspace: '今天'), '今晚我们在 今天 中构建什么？');
    expect(
      build.question(zh: false, workspace: 'today'),
      'What are we building in today tonight?',
    );
    expect(build.heading(zh: true, name: '  '), build.heading(zh: true));
  });
}
