import 'wire.dart';

/// Mirrors the display-only preparation fields in runtime/chat.rs. A batch is
/// applied as a whole, and only to the live tail of a verified snapshot. Anything
/// involving a commit, result, approval or cursor gap needs an authoritative view.
List<Row>? advanceToolActions({
  required List<Row> previous,
  required Row data,
  required List<Row> events,
  required int cursor,
  required int next,
}) {
  if (next <= cursor ||
      events.length != next - cursor ||
      data['window_start'] is! int ||
      number(data['window_start']) > cursor ||
      data['committed_event_offset'] is! int ||
      number(data['committed_event_offset']) > cursor ||
      data['content_blocks'] is! List) {
    return null;
  }
  final tools = List<Row>.of(previous);
  for (final (i, event) in events.indexed) {
    if (event['idx'] != cursor + i) return null;
    final type = event['type'];
    if (const {
      'text_start',
      'text_chunk',
      'text_end',
      'thinking_start',
      'thinking_chunk',
      'thinking_end',
      'thinking_summary',
      'token_update',
    }.contains(type)) {
      continue;
    }
    if (type != 'tool_preparing' &&
        type != 'tool_intent' &&
        type != 'tool_start') {
      return null;
    }
    final value = row(event['data']);
    for (final field in ['task_id', 'workspace_id', 'conversation_id']) {
      if (value[field] != null && value[field] != data[field]) return null;
    }
    final id = optional(value['preparing_id']) ?? optional(value['id']);
    final name = optional(value['name']);
    if (id == null || name == null) return null;
    final index = tools.indexWhere((action) {
      final tool = row(action['tool']);
      return (tool['preparingId'] ?? tool['id']) == id;
    });
    if (index < 0 && type != 'tool_preparing') return null;
    final old = index < 0 ? const <String, dynamic>{} : tools[index];
    final prior = row(old['tool']);
    if (index >= 0 && prior['status'] != 'preparing') return null;
    final start = type == 'tool_start';
    if (start && !value.containsKey('arguments')) return null;
    final intent = start ? row(value['arguments'])['intent'] : value['intent'];
    final actionId = '${data['task_id']}:${event['idx']}:tool';
    final action = <String, dynamic>{
      if (index < 0) ...{
        'type': 'tool',
        'id': actionId,
        'blockId': actionId,
        'start_idx': event['idx'],
        'timestamp': event['ts'],
      } else
        ...old,
      if (value['block_order'] is int) 'blockOrder': value['block_order'],
      if (value['response_message_id'] is String)
        'responseMessageId': value['response_message_id'],
      'tool': {
        ...prior,
        'id': id,
        'preparingId': id,
        'name': name,
        'status': start ? 'running' : 'preparing',
        'arguments': start
            ? value['arguments']
            : prior['arguments'] ?? const {},
        'intent_complete':
            start ||
            value['intent_complete'] == true ||
            prior['intent_complete'] == true,
        if (intent is String) ...{
          'intent_full': intent,
          'intent_rendered': intent,
        },
      },
    };
    if (index < 0) {
      tools.add(action);
    } else {
      tools[index] = action;
    }
  }
  return tools;
}
