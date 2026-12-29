import 'dart:convert';
import 'dart:io';
import 'package:astrion_mobile/ui/welcome_copy.dart';

/// Emit only synthetic copy, in the same columns as the review sheet. No
/// device settings, account, application assets or network are needed.
Iterable<List<String>> catalogRows() sync* {
  const days = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];
  const hours = {0: '凌晨', 5: '早上', 11: '中午', 14: '下午', 18: '晚上', 22: '深夜'};
  const tones = ['日常', '创造', '随性'];
  const spaces = {'短名称': '切换工作区', '长名称': '从一份外卖到 ChatGPT', '未选择': '选择工作区'};
  for (final (day, label) in days.indexed) {
    for (final slot in hours.entries) {
      final date = DateTime(2026, 12, 28 + day, slot.key);
      for (final agent in [false, true]) {
        for (final named in [false, true]) {
          for (final line in welcomeChoices(date, agent: agent, named: named)) {
            for (final workspace in agent ? spaces.keys : ['—']) {
              yield [
                label,
                slot.value,
                agent ? 'Agent' : 'Chat',
                named ? '带称呼' : '不带称呼',
                workspace,
                tones[line.tone.index],
                line.heading(zh: true, name: 'Harry'),
                line.question(
                  zh: true,
                  workspace: workspace == '短名称' ? 'agents' : null,
                ),
                spaces[workspace] ?? '',
                '${line.headingId} · ${line.questionId}',
              ];
            }
          }
        }
      }
    }
  }
}

void main() {
  for (final row in catalogRows()) {
    stdout.writeln(jsonEncode(row));
  }
}
