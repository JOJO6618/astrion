import 'package:flutter/material.dart';

import 'style.dart';

/// Match the desktop Asta timeline, comparing calendar days in local time.
bool startsAstaGroup(DateTime? previous, DateTime? current) {
  if (current == null) return false;
  return previous == null ||
      !DateUtils.isSameDay(previous.toLocal(), current.toLocal()) ||
      current.difference(previous) > const Duration(minutes: 30);
}

String astaTimestamp(DateTime time, DateTime now, {required bool zh}) {
  final local = time.toLocal();
  final today = now.toLocal();
  // Count calendar days across daylight saving changes, not 24-hour periods.
  DateTime day(DateTime date) => DateTime.utc(date.year, date.month, date.day);
  final days = day(today).difference(day(local)).inDays;
  final hour = (local.hour + 11) % 12 + 1;
  final clock = '$hour:${local.minute.toString().padLeft(2, '0')}';
  final pm = local.hour >= 12;
  final label = zh ? '${pm ? '下午' : '上午'}$clock' : '$clock ${pm ? 'PM' : 'AM'}';
  if (days == 0) return label;
  if (days == 1) return '${zh ? '昨天' : 'Yesterday'} $label';
  if (days > 1 && days < 7) {
    const weekdays = [
      'Monday',
      'Tuesday',
      'Wednesday',
      'Thursday',
      'Friday',
      'Saturday',
      'Sunday',
    ];
    final index = local.weekday - 1;
    final name = zh ? '星期${'一二三四五六日'[index]}' : weekdays[index];
    return '$name $label';
  }
  final year = local.year != today.year;
  final date = zh
      ? '${year ? '${local.year}年' : ''}${local.month}月${local.day}日'
      : '${local.month}/${local.day}${year ? '/${local.year}' : ''}';
  return '$date $label';
}

class AstaMessageRow extends StatelessWidget {
  const AstaMessageRow({
    super.key,
    required this.first,
    required this.user,
    required this.groupTime,
    required this.child,
    this.activity = false,
  });

  final bool first, user, activity;
  final DateTime? groupTime;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final time = groupTime;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (!first) SizedBox(height: time == null ? 10 : 24),
        if (time != null)
          Padding(
            padding: const EdgeInsets.only(bottom: 15),
            child: Text(
              astaTimestamp(time, DateTime.now(), zh: context.zh),
              textAlign: TextAlign.center,
              style: TextStyle(
                fontSize: 12,
                height: 1.33,
                color: context.quiet,
              ),
            ),
          ),
        Align(
          alignment: user ? Alignment.centerRight : Alignment.centerLeft,
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxWidth: MediaQuery.sizeOf(context).width * .75,
            ),
            child: user || context.still
                ? child
                : TweenAnimationBuilder<double>(
                    // Keep this element when the reply takes over the row.
                    tween: Tween(begin: activity ? 0.0 : 1.0, end: 1.0),
                    duration: const Duration(milliseconds: 160),
                    curve: Curves.easeOut,
                    builder: (_, value, content) => Opacity(
                      opacity: .45 + .55 * value,
                      child: Transform.scale(
                        scale: .96 + .04 * value,
                        alignment: Alignment.bottomLeft,
                        child: content,
                      ),
                    ),
                    child: child,
                  ),
          ),
        ),
      ],
    );
  }
}
