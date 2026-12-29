import 'dart:convert';
import 'dart:typed_data';

import 'package:mime/mime.dart';

import 'entities.dart';
import 'message_origin.dart';
import 'tool_detail.dart';
import 'wire.dart';

part 'message_reuse.dart';

String _messageId(Row m) => str(m['message_id'], str(m['id']));
Row _chat(Row m) => row(row(m['metadata'])['chat']);
String _parent(Row m) => str(_chat(m)['parent_id']);
bool _hidden(Row m) => hiddenMessage(m);

/// Chat archives do not become user messages. Match the same visible branch
/// prefix and insertion point as the Host web client; never mutate the tree.
Map<String, List<ChatItem>> _archivedSummaries(ChatTree tree, List<Row> path) {
  final archives = rows(_chat(tree.document)['summaries']);
  if (archives.isEmpty) return const {};
  final byAnchor = <String, List<ChatItem>>{};
  final visible = {
    for (final m in path)
      if (m['role'] != 'tool' && !_hidden(m)) _messageId(m),
  };
  final used = <String>{};
  for (final a in archives) {
    final ids = a['message_ids'];
    final id = optional(a['id']);
    final body = optional(a['content']);
    if (a['valid'] != true ||
        id == null ||
        body == null ||
        ids is! List ||
        ids.isEmpty ||
        ids.length > path.length ||
        ids.indexed.any((p) => p.$2 != _messageId(path[p.$1]))) {
      continue;
    }
    final after =
        optional(a['after_message_id']) ??
        ids.reversed.whereType<String>().where(visible.contains).firstOrNull;
    if (after == null || !visible.contains(after) || !used.add(id)) continue;
    (byAnchor[after] ??= []).add(
      ChatItem(
        id: 'compression:$id',
        category: 'compression',
        role: 'thinking',
        localizedLabel: () => local('上下文摘要', 'Context summary'),
        text: body,
      ),
    );
  }
  return byAnchor;
}

/// Index the complete tree once. Browsing never changes latest_leaf_id on disk.
class ChatTree {
  ChatTree(this.document) {
    for (final item in rows(document['messages'])) {
      final id = _messageId(item);
      if (id.isEmpty) continue;
      nodes[id] = item;
      children.putIfAbsent(_parent(item), () => []).add(id);
    }
    for (final item in nodes.values) {
      if (item['role'] != 'user' || _hidden(item)) continue;
      var parent = _parent(item);
      final previous = nodes[parent];
      if (previous != null &&
          row(previous['metadata'])['message_source'] ==
              'conversation_idle_notice') {
        parent = _parent(previous);
      }
      final ids = siblings.putIfAbsent(parent, () => []);
      ids.add(_messageId(item));
      versions[_messageId(item)] = ids;
    }
    final turns = <String, List<String>>{};
    for (final turn in rows(_chat(document)['turns'])) {
      final tip = str(turn['tip_id']);
      if (tip.isEmpty || !nodes.containsKey(tip)) continue;
      final ids = turns.putIfAbsent(str(turn['parent_id']), () => []);
      ids.add(tip);
      versions[tip] = ids;
    }
  }

  final Row document;
  final nodes = <String, Row>{};
  final children = <String, List<String>>{};
  final siblings = <String, List<String>>{};
  final versions = <String, List<String>>{};
  String? get latest => optional(_chat(document)['latest_leaf_id']);
  int get revision => number(_chat(document)['revision']);
  String? turn(String id) => optional(_chat(row(nodes[id]))['turn_id']);
  String? acceptedUser(String op) {
    final receipt = row(row(_chat(document)['commands'])[op]);
    return optional(row(row(receipt['result'])['value'])['parent_id']);
  }

  String descend(String id) {
    final seen = <String>{};
    while (children.containsKey(id) && seen.add(id)) {
      id = children[id]!.last;
    }
    return id;
  }

  List<Row> path(String? leaf) {
    String? id = leaf ?? latest;
    final reversed = <Row>[];
    final visited = <String>{};
    while (id != null) {
      final message = nodes[id];
      if (message == null || !visited.add(id)) {
        throw FormatException(local('无法读取当前聊天分支', 'Invalid chat branch'));
      }
      reversed.add(message);
      id = optional(_parent(message));
    }
    return reversed.reversed.toList();
  }
}

String _text(Object? value) {
  if (value is String) return value;
  return rows(
    value,
  ).where((p) => p['type'] == 'text').map((p) => str(p['text'])).join('\n');
}

String _filename(String path) => path.split(RegExp(r'[/\\]')).last;
bool _uploaded(String path) =>
    (path.startsWith('user_upload/') ||
        path.startsWith('.astrion/user_upload/')) &&
    !path.contains('..');

List<ChatFile> attachments(
  Row item,
  Lane lane,
  String? ws, {
  String? conversation,
}) {
  final meta = row(item['metadata']);
  final refs = rows(item['media_refs'] ?? meta['media_refs']);
  final files = <ChatFile>[];
  final seen = <String>{};
  String? documentUrl(String path, int index) {
    if (lane == Lane.asta && _messageId(item).isNotEmpty) {
      return '/api/asta/messages/${pathPart(_messageId(item))}/files/$index';
    }
    if (lane != Lane.agent || ws == null || path.isEmpty) return null;
    if (_uploaded(path)) {
      final name = path.replaceFirst(
        RegExp(r'^(?:\.astrion/)?user_upload/'),
        '',
      );
      return '/user_upload/${name.split('/').map(pathPart).join('/')}';
    }
    if (conversation == null || item['role'] != 'user') return null;
    final origin = optional(item['file_origin'] ?? meta['file_origin']);
    final relative = !RegExp(
      r'^(?:/|[A-Za-z]:|\\|@worktree/|\.astrion/)',
    ).hasMatch(path);
    return Uri(
      path: '/api/download/file',
      queryParameters: {
        'conversation_id': conversation,
        'path': origin != null && relative ? '$origin/$path' : path,
      },
    ).toString();
  }

  void document(String path, String name, int index, {String? mime}) {
    if (name.isEmpty) return;
    final url = documentUrl(path, index);
    if (!seen.add(url ?? 'file:$index:$path:$name')) return;
    files.add(
      ChatFile(
        name: name,
        workspaceId: ws,
        url: url,
        mime: mime ?? lookupMimeType(name) ?? 'application/octet-stream',
      ),
    );
  }

  void media(Object? input, String kind) {
    final ref = row(input);
    final id = str(ref['media_id']);
    final location = str(ref['source_path'], str(ref['path'], str(input)));
    final mime = str(
      ref['mime_type'],
      str(ref['mimeType'], kind == 'image' ? 'image/jpeg' : 'video/mp4'),
    );
    final base = switch (lane) {
      Lane.chat => '/api/chat/media',
      Lane.agent => '/api/conversations/media',
      Lane.asta => '/api/asta/media',
    };
    final raw = str(ref['data_url'], str(ref['url'], location));
    String? url;
    Uint8List? bytes;
    if (id.isNotEmpty) {
      url = '$base/${pathPart(id)}';
    } else if (_uploaded(location)) {
      url = '/user_upload/${pathPart(_filename(location))}';
    } else if (raw.startsWith('data:image/') || raw.startsWith('data:video/')) {
      try {
        bytes = base64Decode(raw.split(',').last);
      } on FormatException {
        return;
      }
    } else if (lane == Lane.agent && !location.startsWith('data:')) {
      url = documentUrl(location, files.length);
    }
    if (url != null && !seen.add(url)) return;
    final name = str(
      ref['name'],
      location.isNotEmpty && !location.startsWith('data:')
          ? _filename(location)
          : kind,
    );
    files.add(
      ChatFile(
        name: name,
        mime: mime,
        url: url,
        bytes: bytes,
        workspaceId: ws,
        uploadKey: lane == Lane.agent
            ? (_uploaded(location) ? location : null)
            : optional(ref['media_id']),
      ),
    );
  }

  if (refs.isNotEmpty) {
    for (final ref in refs) {
      media(ref, str(ref['kind'], 'image'));
    }
  } else {
    for (final kind in ['image', 'video']) {
      final values = item['${kind}s'] ?? meta['${kind}s'];
      if (values is List) {
        for (final ref in values) {
          media(ref, kind);
        }
      }
    }
  }
  final paths = item['files'] ?? meta['files'];
  if (paths is List) {
    for (final (index, path) in paths.indexed) {
      if (path is String) document(path, _filename(path), index);
    }
  }
  final attached = item['attachments'];
  if (attached is List) {
    for (final (index, entry) in attached.indexed) {
      final attachment = row(entry);
      final ref = row(attachment['media_ref']);
      if (ref.isNotEmpty) {
        media({...ref, 'name': attachment['name']}, str(ref['kind'], 'image'));
      } else {
        final path = str(attachment['path']);
        document(
          path,
          str(attachment['name'], _filename(path)),
          index,
          mime: optional(attachment['mime_type']),
        );
      }
    }
  }
  final legacy = row(item['legacy_images']);
  final seq = legacy['seq'];
  final call = optional(legacy['call']);
  if (lane == Lane.agent &&
      ws != null &&
      conversation != null &&
      legacy['conversation'] == conversation &&
      call != null &&
      seq is int &&
      seq >= 0 &&
      legacy['indices'] is List) {
    for (final i in (legacy['indices'] as List).whereType<int>()) {
      if (i < 0) continue;
      final url =
          '/api/conversations/${pathPart(conversation)}/mcp-images/$seq/$i?call=${Uri.encodeQueryComponent(call)}';
      if (seen.add(url))
        files.add(
          ChatFile(
            name: 'image-$seq-$i',
            mime: 'image/png',
            workspaceId: ws,
            url: url,
          ),
        );
    }
  }
  return files;
}

ChatItem _tool(
  Row tool,
  Lane lane,
  String? ws, {
  String? messageId,
  String? conversation,
  Row? reply,
  bool settled = false,
}) {
  final id = str(
    tool['preparingId'],
    str(tool['tool_call_id'], str(tool['id'], str(messageId))),
  );
  final result = toolValue(tool['result']);
  final payload = row(result);
  // Retain the existing wire value, not a second decoded copy of large files.
  final info = toolDescription({
    ...tool,
    'result': result,
  }, originalResult: tool['result']);
  final media = row(payload['media_ref']);
  final refs = [
    if (media.isNotEmpty) media,
    ...rows(payload['media_refs']),
    ...rows(tool['media_refs']),
    ...rows(reply?['media_refs']),
    ...rows(row(reply?['metadata'])['media_refs']),
  ];
  final files = attachments(
    {
      if (refs.isNotEmpty) 'media_refs': refs,
      if (payload.containsKey('legacy_images'))
        'legacy_images': payload['legacy_images'],
      if (payload['images'] is List) 'images': payload['images'],
      if (payload['videos'] is List) 'videos': payload['videos'],
    },
    lane,
    ws,
    conversation: conversation,
  );
  return ChatItem(
    id: 'tool:$id',
    role: 'tool',
    messageId: messageId,
    localizedLabel: localizedToolLabel(
      info.detail,
      tool,
      active: !settled && info.streaming,
    ),
    text: info.text,
    tool: info.detail,
    category: info.detail.category,
    citations: rows(payload['citations']).toList(growable: false),
    streaming: !settled && info.streaming,
    failed: info.failed,
    interrupted: interruptedMessage(tool),
    files: files,
  );
}

final _handoff = RegExp(r'<suggest_agent\b[^>]*/>', caseSensitive: false);

// Some histories duplicate an assistant's structured function calls in the
// text slot. Suppress only an exact matching call, never an ordinary JSON
// answer, a user prompt, or commentary adjacent to a tool.
bool _mirroredCall(Object? content, List<Row> calls) {
  if (calls.isEmpty || content is! String) return false;
  final decoded = toolValue(content);
  final envelope = row(decoded);
  final values = decoded is List ? decoded : envelope['tool_calls'];
  final candidates = values is List ? values : [envelope];
  if (candidates.isEmpty) return false;
  bool matches(Object? entry) {
    final item = row(entry);
    final fn = item['function'] is Row ? row(item['function']) : item;
    final args = fn['arguments'];
    if (optional(fn['name']) == null || args == null) return false;
    return calls.any((call) {
      final original = call['function'] is Row ? row(call['function']) : call;
      return original['name'] == fn['name'] &&
          (item['id'] == null || item['id'] == call['id']) &&
          (original['arguments'] == args ||
              stamp({'args': toolValue(original['arguments'])}) ==
                  stamp({'args': toolValue(args)}));
    });
  }

  return candidates.every(matches);
}

ChatItem? _block(
  Row block,
  String mid, {
  List<String> versions = const [],
  bool regenerate = false,
  List<Row>? citations,
  bool settled = false,
  bool interrupted = false,
  DateTime? time,
}) {
  if (block['type'] != 'text' && block['type'] != 'thinking') return null;
  final id = str(block['block_id'], str(block['id'], mid));
  final thinking = block['type'] == 'thinking';
  final text = _text(block['content']);
  final body = thinking ? text : text.replaceAll(_handoff, '');
  final summary =
      optional(block['thinkingSummary']) ??
      optional(row(block['thinking_summary'])['text']) ??
      optional(row(block['summary'])['summary']);
  if (body.isEmpty && summary == null && block['streaming'] != true) {
    return null;
  }
  return ChatItem(
    id: 'block:$id',
    role: thinking ? 'thinking' : 'assistant',
    text: body,
    label: summary,
    messageId: mid.isEmpty ? null : mid,
    time: time,
    fileOrigin: optional(block['file_origin'] ?? block['fileOrigin']),
    citations: citations ?? rows(block['citations']).toList(growable: false),
    streaming: !settled && block['streaming'] == true,
    interrupted: interrupted,
    versions: versions,
    version: versions.indexOf(mid).clamp(0, versions.length),
    canRegenerate: regenerate,
  );
}

/// Uses stable server message/block/call identities for both live and persisted rows.
List<ChatItem> historyItems({
  required List<Row> history,
  required Lane lane,
  String? workspace,
  String? conversation,
  required Map<String, String> aliases,
  ChatTree? tree,
  bool active = false,
  MessageReuse? reuse,
}) {
  final result = <ChatItem>[];
  final archives = tree == null
      ? const <String, List<ChatItem>>{}
      : _archivedSummaries(tree, history);
  final replies = <String, Row>{
    for (final item in history)
      if (item['role'] == 'tool' &&
          !_hidden(item) &&
          optional(item['tool_call_id']) != null)
        str(item['tool_call_id']): item,
  };
  for (final (index, item) in history.indexed) {
    final mid = optional(_messageId(item)) ?? 'legacy-$index';
    final meta = row(item['metadata']);
    final versions = tree?.versions[mid] ?? const <String>[];
    final time = instant(
      item['timestamp'] ?? item['created_at'] ?? meta['timestamp'],
    );
    if (_hidden(item)) {
      if (item['role'] == 'user' &&
          !const {
            'compression',
            'compression_handoff',
          }.contains(messageSource(item))) {
        final boundary = userMessage(
          item,
          id: 'boundary:$mid',
          messageId: mid,
          text: '',
          files: const [],
          versions: const [],
          time: time,
        );
        if (boundary.startsWork) result.add(boundary);
      }
      if (const {
            'compression',
            'compression_handoff',
          }.contains(messageSource(item)) &&
          optional(meta['summary_text']) != null) {
        result.add(
          ChatItem(
            id: 'compression:$mid',
            role: 'thinking',
            category: 'compression',
            localizedLabel: () => local('上下文摘要', 'Summary'),
            text: str(meta['summary_text']),
            time: time,
          ),
        );
      }
      continue;
    }
    final assistant = item['role'] == 'assistant';
    final settled = !active || meta['deep_compacted'] == true;
    final calls = assistant ? rows(item['tool_calls']).toList() : const <Row>[];
    final regenerable =
        tree?.turn(mid) != null && tree!.versions.containsKey(mid);
    List<ChatItem> parseBody() {
      if (!assistant) {
        return [
          userMessage(
            item,
            id: aliases[mid] ?? 'user:$mid',
            messageId: mid,
            time: time,
            text: _text(item['content'] ?? item['text'] ?? item['message']),
            files: attachments(
              item,
              lane,
              workspace,
              conversation: conversation,
            ),
            versions: versions,
          ),
        ];
      }
      final body = <ChatItem>[];
      final blocks = rows(
        item['display_blocks'],
      ).where((b) => b['type'] == 'thinking' || b['type'] == 'text').toList();
      if (blocks.isEmpty) {
        if (optional(item['reasoning_content']) != null) {
          blocks.add({
            'id': '$mid:thinking',
            'type': 'thinking',
            'content': item['reasoning_content'],
            'thinking_summary': item['thinking_summary'],
          });
        }
        blocks.add({'id': mid, 'type': 'text', 'content': item['content']});
      }
      final lastText = blocks.lastIndexWhere((b) => b['type'] == 'text');
      for (final (i, b) in blocks.indexed) {
        if (b['type'] == 'text' && _mirroredCall(b['content'], calls)) continue;
        final block = _block(
          b,
          mid,
          time: time,
          settled: settled,
          citations: meta['citations'] is List
              ? rows(meta['citations']).toList(growable: false)
              : null,
          interrupted: interruptedMessage(item),
          versions: i == lastText ? versions : const [],
          regenerate: i == lastText && regenerable,
        );
        if (block != null) body.add(block);
      }
      return body;
    }

    if (assistant || item['role'] == 'user') {
      final context = (
        lane,
        workspace,
        conversation,
        mid,
        aliases[mid],
        assistant && settled,
        regenerable,
        conversationLanguage,
      );
      result.addAll(
        reuse?._body(item, context, versions, parseBody) ?? parseBody(),
      );
    }
    if (assistant) {
      for (final (callIndex, call) in calls.indexed) {
        final fn = row(call['function']);
        final callId = str(
          call['id'],
          str(call['tool_call_id'], '$mid:$callIndex'),
        );
        final reply = replies[callId];
        final toolResult =
            reply?['content'] ?? reply?['result'] ?? call['result'];
        final status =
            reply?['status'] ??
            row(reply?['metadata'])['status'] ??
            call['status'] ??
            (toolResult == null && !active ? 'interrupted' : null);
        // An already paired result stays settled across task boundaries.
        final finished = settled || reply != null;
        ChatItem parseCall() => _tool(
          {
            ...call,
            ...fn,
            'id': callId,
            'result': toolResult,
            'status': status,
          },
          lane,
          workspace,
          messageId: mid,
          conversation: conversation,
          reply: reply,
          settled: finished,
        );
        final context = (
          lane,
          workspace,
          conversation,
          mid,
          callId,
          reply,
          finished,
          status,
          conversationLanguage,
        );
        result.add(reuse?._call(call, context, parseCall) ?? parseCall());
      }
    }
    final summaries = archives[mid];
    if (summaries != null) result.addAll(summaries);
  }
  return result;
}

List<ChatItem> liveItems(
  Row display,
  Lane lane,
  String? workspace, {
  MessageReuse? reuse,
}) {
  final items = <ChatItem>[];
  final current = <Object, ({Row raw, ChatItem? item})>{};
  for (final message in rows(display['messages'])) {
    for (final action in rows(message['actions'])) {
      final type = action['type'];
      if (type != 'tool' && type != 'text' && type != 'thinking') continue;
      final mid = str(action['responseMessageId'], str(message['id']));
      final raw = type == 'tool' ? row(action['tool']) : action;
      final key = (
        lane,
        workspace,
        mid,
        type,
        raw['block_id'] ?? raw['preparingId'] ?? raw['id'],
        conversationLanguage,
      );
      final old = reuse?._live[key];
      final item = old != null && sameWire(old.raw, raw)
          ? old.item
          : type == 'tool'
          ? _tool(raw, lane, workspace, messageId: mid)
          : _block(raw, mid);
      if (reuse != null) current[key] = (raw: raw, item: item);
      if (item != null) items.add(item);
    }
  }
  if (reuse != null) reuse._live = current;
  final state = row(display['state']);
  final compression = row(state['compression']);
  final stream = row(compression['stream']);
  final body = str(
    stream['content'],
    str(stream['text'], str(compression['content'], str(compression['text']))),
  );
  final task = row(display['task']);
  final compressing = compression['in_progress'] ?? state['compressing'];
  if (body.isNotEmpty &&
      compressing != false &&
      (task['status'] == null || task['status'] == 'running')) {
    final summaryId =
        optional(stream['summary_id']) ??
        optional(compression['summary_id']) ??
        str(task['task_id']);
    items.add(
      ChatItem(
        id: 'compression:$summaryId',
        role: 'thinking',
        category: 'compression',
        text: body,
        label: local('正在压缩', 'Compressing'),
        streaming: true,
      ),
    );
  }
  return items;
}

/// Poll rows contain the current provider blocks but no tool rows. Insert
/// the tool rows from the same bootstrap cursor exactly as Rust with_tools
/// does. Tool mutations always trigger a new authoritative snapshot.
List<ChatItem> contentItems(
  Row data, {
  List<Row> tools = const [],
  String? workspace,
}) => liveItems(blockDisplay(data, tools: tools), Lane.agent, workspace);

Row blockDisplay(Row data, {List<Row> tools = const []}) {
  final actions = <Row>[];
  for (final block in rows(data['content_blocks'])) {
    final id = str(
      block['block_id'],
      '${data['task_id']}:${block['start_idx']}:${block['type']}',
    );
    actions.add({
      ...block,
      'block_id': id,
      'blockOrder': block['block_order'],
      'responseMessageId': block['response_message_id'],
    });
  }
  for (final tool in tools) {
    final order = tool['blockOrder'];
    final start = number(tool['start_idx'], 0x7fffffff);
    final position = order is num
        ? actions.indexWhere(
            (a) => a['blockOrder'] is num && a['blockOrder'] > order,
          )
        : actions.lastIndexWhere(
                (a) => a['start_idx'] is num && a['start_idx'] <= start,
              ) +
              1;
    actions.insert(position < 0 ? actions.length : position, tool);
  }
  return {
    'messages': [
      {'actions': actions},
    ],
  };
}

List<ChatItem> joinItems(List<ChatItem> past, List<ChatItem> live) {
  if (live.isEmpty) return past;
  final known = past.map((item) => item.id).toSet();
  final tools = {
    for (final item in live)
      if (item.role == 'tool') item.id: item,
  };
  return [
    for (final item in past)
      if (item.role == 'tool' && item.streaming)
        tools[item.id] ?? item
      else
        item,
    ...live.where((item) => known.add(item.id)),
  ];
}

List<ChatItem> astaItems(
  Iterable<Row> timeline,
  List<PendingAction> pending,
  String? taskId, {
  Map<String, String> aliases = const {},
}) {
  final list = <ChatItem>[];
  for (final m in timeline) {
    final mid = str(m['id']);
    if (mid.isEmpty) continue;
    final card = row(m['card']);
    final question = str(card['question']);
    final options = strings(card['options']);
    final answered = number(m['answer'], -1);
    if (card['type'] == 'ask_user' &&
        m['status'] == 'sent' &&
        options.isNotEmpty &&
        answered < 0 &&
        m['expired'] != true) {
      pending.add(
        PendingAction(
          id: mid,
          kind: 'asta',
          stamp: stamp(card),
          title: question,
          detail: str(m['text']),
          taskId: optional(m['task_id']),
          options: options,
        ),
      );
    }
    final user = m['role'] == 'user';
    final text = [
      if (optional(m['text']) != null) m['text'],
      if (question.isNotEmpty) question,
      if (answered >= 0 && answered < options.length) options[answered],
    ].join('\n');
    list.add(
      ChatItem(
        id: aliases[mid] ?? (user ? 'user:$mid' : 'asta:$mid'),
        role: user
            ? 'user'
            : m['role'] == 'assistant'
            ? 'assistant'
            : 'system',
        messageId: mid,
        text: text,
        files: attachments(m, Lane.asta, null),
        time: instant(m['created_at']),
        streaming: m['status'] == 'streaming',
        failed: m['status'] == 'failed' || m['status'] == 'interrupted',
      ),
    );
  }
  return list;
}
