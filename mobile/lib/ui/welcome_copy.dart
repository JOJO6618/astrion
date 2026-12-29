import 'dart:math';

part 'welcome_catalog.dart';

enum WelcomeTone { daily, creative, playful }

/// A single selection can be rendered in either language, with any work area.
/// Only IDs and the choice of time words are frozen, never personal data.
class WelcomeChoice {
  const WelcomeChoice._(
    this.headingId,
    this.questionId,
    this.named,
    this._tonight,
  );

  final String headingId, questionId;
  final bool named, _tonight;
  bool get weekly => headingId.startsWith('W');
  WelcomeTone get tone => _questions[questionId]!.tone;

  String heading({required bool zh, String name = ''}) =>
      _greetings[headingId]!.render(zh, named ? name.trim() : '');

  String question({required bool zh, String? workspace}) {
    final q = _questions[questionId]!;
    final label = workspace?.trim() ?? '';
    final scoped = zh ? q.workspaceZh : q.workspaceEn;
    var text = label.isNotEmpty && scoped != null ? scoped : (zh ? q.zh : q.en);
    if (_tonight) {
      text = zh
          ? text.replaceFirst('今天', '今晚')
          : text.replaceFirst('today', 'tonight');
    }
    // Substitute user-supplied labels last. They can contain time words too.
    return text.replaceFirst('{workspace}', label);
  }
}

class _Pool {
  const _Pool(this.headings, this.chat, this.agent);
  final List<String> headings, chat, agent;
}

const _general = _Pool(
  [],
  ['C01', 'C02', 'C03', 'C04', 'C05', 'C06', 'C07'],
  [
    'A01',
    'A02',
    'A03',
    'A04',
    'A05',
    'A06',
    'A07',
    'A08',
    'A09',
    'A10',
    'A11',
    'A12',
  ],
);

_Pool _timePool(int hour) => switch (hour) {
  < 5 => const _Pool(['H01', 'H02', 'H03'], ['C08', 'C09', 'C10', 'C11'], [
    'A13',
    'A14',
    'A15',
  ]),
  < 11 => const _Pool(['H04', 'H05', 'H06'], ['C12', 'C13', 'C14'], [
    'A16',
    'A17',
    'A18',
  ]),
  < 14 => const _Pool(['H07', 'H08'], ['C15', 'C16', 'C17'], [
    'A19',
    'A20',
    'A21',
  ]),
  < 18 => const _Pool(['H09', 'H10'], ['C18', 'C19', 'C20'], [
    'A22',
    'A23',
    'A24',
  ]),
  < 22 => const _Pool(['H11', 'H12'], ['C21', 'C22', 'C23'], [
    'A25',
    'A26',
    'A27',
  ]),
  _ => const _Pool(['H11', 'H13'], ['C24', 'C25', 'C26'], [
    'A28',
    'A29',
    'A30',
  ]),
};

_Pool _weekPool(DateTime local) {
  final h = local.hour;
  const none = _Pool([], [], []);
  if (h < 5 || h >= 22) return none;
  return switch (local.weekday) {
    DateTime.monday when h < 11 => const _Pool(['W01'], ['C27', 'C28', 'C29'], [
      'A31',
      'A32',
      'A33',
    ]),
    DateTime.monday when h < 18 => const _Pool(
      [],
      ['C27', 'C28'],
      ['A31', 'A32'],
    ),
    DateTime.wednesday when h >= 11 && h < 18 => const _Pool(
      ['W02'],
      ['C30', 'C31'],
      ['A34', 'A35'],
    ),
    DateTime.friday when h >= 18 => const _Pool(
      ['W03'],
      ['C32', 'C33', 'C34'],
      ['A38', 'A39'],
    ),
    DateTime.friday when h >= 14 => const _Pool(
      ['W03', 'W04'],
      ['C32', 'C33', 'C34'],
      ['A36', 'A37'],
    ),
    DateTime.sunday when h >= 18 => const _Pool(
      ['W05', 'W08'],
      ['C37', 'C38'],
      ['A43', 'A44'],
    ),
    DateTime.saturday || DateTime.sunday => _Pool(
      [
        'W05',
        if (local.weekday == DateTime.saturday && h < 14) 'W06',
        if (local.weekday == DateTime.sunday) 'W07',
      ],
      const ['C35', 'C36'],
      const ['A40', 'A41', 'A42'],
    ),
    _ => none,
  };
}

// Avoid a second question about being awake, or repeating the opening phrase.
const _skip = {
  'H01': {'C11'},
  'H02': {'C08', 'C09', 'C11'},
  'H03': {'C08'},
  'H06': {'C27'},
  'H07': {'C15'},
  'H08': {'C15'},
};

/// Enumerating and sampling share the same compatibility rules.
Iterable<WelcomeChoice> welcomeChoices(
  DateTime local, {
  required bool agent,
  required bool named,
}) sync* {
  final time = _timePool(local.hour);
  final week = _weekPool(local);
  final tonight = local.hour >= 18 || local.hour < 5;
  for (final heading in [...time.headings, ...week.headings]) {
    if (named && heading == 'W08') continue;
    for (final pool in [_general, time, if (!heading.startsWith('W')) week]) {
      for (final question in agent ? pool.agent : pool.chat) {
        if (_skip[heading]?.contains(question) ?? false) continue;
        yield WelcomeChoice._(
          heading,
          question,
          named,
          tonight && identical(pool, _general),
        );
      }
    }
  }
}

/// Lives with one connected home screen. Rebuilding, reconnecting and resizing
/// an existing empty page reuse its selection, even across a time boundary.
class WelcomePicker {
  WelcomePicker({Random? random, DateTime Function()? now})
    : _random = random ?? Random(),
      _now = now ?? DateTime.now;

  final Random _random;
  final DateTime Function() _now;
  final _recentChat = <WelcomeChoice>[];
  final _recentAgent = <WelcomeChoice>[];
  (Object, bool)? _page;
  late WelcomeChoice _current;

  WelcomeChoice forPage(Object owner, {required bool agent}) {
    final key = (owner, agent);
    if (key == _page) return _current;
    final recent = agent ? _recentAgent : _recentChat;
    final choices = welcomeChoices(
      _now(),
      agent: agent,
      named: _random.nextInt(100) < 40,
    ).toList();
    final weekly = choices.any((c) => c.weekly) && _random.nextInt(100) < 40;
    final tone = switch (_random.nextInt(100)) {
      < 50 => WelcomeTone.daily,
      < 85 => WelcomeTone.creative,
      _ => WelcomeTone.playful,
    };
    // Choose the group before the sentence so a larger pool has no advantage.
    choices.removeWhere((c) => c.weekly != weekly || c.tone != tone);
    for (final previous in recent.reversed) {
      if (choices.any((c) => c.questionId != previous.questionId)) {
        choices.removeWhere((c) => c.questionId == previous.questionId);
      }
    }
    if (recent.isNotEmpty &&
        choices.any((c) => c.headingId != recent.last.headingId)) {
      choices.removeWhere((c) => c.headingId == recent.last.headingId);
    }
    final next = choices[_random.nextInt(choices.length)];
    _current = _page?.$1 == owner
        ? WelcomeChoice._(
            _current.headingId,
            next.questionId,
            _current.named,
            _current._tonight,
          )
        : next;
    recent.add(_current);
    if (recent.length > 3) recent.removeAt(0);
    _page = key;
    return _current;
  }
}
