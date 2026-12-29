import 'dart:typed_data';

import 'tool_parts.dart';

enum Lane { chat, agent, asta }

class Workspace {
  const Workspace({required this.id, required this.name, this.path = ''});
  final String id;
  final String name;
  final String path;
}

class ThreadInfo {
  const ThreadInfo({
    required this.id,
    required this.title,
    required this.lane,
    this.workspaceId,
    this.updatedAt,
    this.running = false,
    this.unread = false,
    this.preview = '',
  });
  final String id;
  final String title;
  final Lane lane;
  final String? workspaceId;
  final DateTime? updatedAt;
  final bool running;
  final bool unread;
  final String preview;
}

class TaskInfo {
  const TaskInfo({
    required this.id,
    required this.conversationId,
    required this.title,
    required this.lane,
    required this.status,
    this.workspaceId,
    this.workspaceName = '',
    this.updatedAt,
    this.error,
    this.waiting = false,
    this.approvals = const [],
    this.questions = const [],
    this.plans = const [],
    this.backgroundRunning = false,
  });
  final String id;
  final String conversationId;
  final Lane lane;
  final String? workspaceId;
  final String workspaceName;
  final String title;
  final String status;
  final DateTime? updatedAt;
  final String? error;
  final bool waiting;
  final List<String> approvals;
  final List<String> questions;
  final List<String> plans;
  final bool backgroundRunning;

  bool get running =>
      backgroundRunning ||
      const {'running', 'pending', 'cancel_requested'}.contains(status);

  ThreadInfo get thread => ThreadInfo(
    id: conversationId,
    title: title,
    lane: lane,
    workspaceId: workspaceId,
    running: running,
    updatedAt: updatedAt,
  );
}

class ModelChoice {
  const ModelChoice({
    required this.key,
    required this.name,
    this.provider = '',
    this.providerId = '',
    this.isChatgpt = false,
    this.supportsFastMode = false,
    this.thinking = false,
    this.thinkingOnly = false,
    this.fastOnly = false,
    this.images = false,
    this.videos = false,
    this.efforts = const [],
  });
  final String key;
  final String name;
  final String provider;
  final String providerId;
  final bool isChatgpt;
  final bool supportsFastMode;
  final bool thinking;
  final bool thinkingOnly;
  final bool fastOnly;
  final bool images;
  final bool videos;
  final List<String> efforts;

  bool get canThink => !fastOnly && (thinking || thinkingOnly);
  bool get hasEffort => canThink && efforts.isNotEmpty;
  bool get fastAvailable => isChatgpt && supportsFastMode;
  List<String> get stops => [
    if (!thinkingOnly) 'none',
    if (hasEffort) ...efforts else if (canThink) 'on',
  ];

  String? fallbackEffort(String? preferred) {
    if (!hasEffort) return null;
    if (efforts.contains(preferred)) return preferred;
    return efforts.contains('high') ? 'high' : efforts.last;
  }
}

bool exceedsAttachmentLimit(Lane lane, Iterable<PickedFile> files) =>
    lane == Lane.chat
    ? files.length > 9 || files.where((f) => f.video).length > 1
    : files.where((f) => !f.image && !f.video).length > 9;

class PickedFile {
  const PickedFile({
    required this.name,
    required this.bytes,
    required this.mime,
    this.loadOriginal,
  });
  // For file-backed selections bytes is only a thumbnail or video poster key.
  final Future<Uint8List> Function()? loadOriginal;
  Future<Uint8List> original() async =>
      loadOriginal == null ? bytes : await loadOriginal!();
  ChatFile get pending => ChatFile(
    name: name,
    mime: mime,
    bytes: bytes,
    loadOriginal: loadOriginal,
  );
  final String name;
  final Uint8List bytes;
  final String mime;
  bool get image => mime.startsWith('image/') && mime != 'image/svg+xml';
  bool get video => mime.startsWith('video/');
}

class ChatFile {
  const ChatFile({
    required this.name,
    required this.mime,
    this.url,
    this.workspaceId,
    this.uploadKey,
    this.bytes,
    this.loadOriginal,
  });
  final Future<Uint8List> Function()? loadOriginal;
  final String? uploadKey;
  final String name;
  final String mime;

  /// A relative Host path. Use Conversations.download to apply device and workspace scope.
  final String? url;
  final String? workspaceId;
  final Uint8List? bytes;

  bool get image => mime.startsWith('image/') && mime != 'image/svg+xml';
  bool get video => mime.startsWith('video/');
}

class HistorySection {
  const HistorySection({
    required this.key,
    required this.title,
    required this.lane,
    this.workspaceId,
    this.threads = const [],
    this.hasMore = false,
    this.loading = false,
    this.cached = false,
    this.error,
  });
  final String key, title;
  final Lane lane;
  final String? workspaceId, error;
  final List<ThreadInfo> threads;
  final bool hasMore, loading, cached;
}

class ToolDetail {
  const ToolDetail({
    required this.name,
    required this.category,
    this.target = '',
    this.intent = '',
    this.output = '',
    this.status = '',
    this.format,
  });
  final String name, category, target, intent, output, status;
  final ToolFormatter? format;
}

class ChatItem {
  const ChatItem({
    required this.id,
    required this.role,
    required this.text,
    String? label,
    this.localizedLabel,
    this.messageId,
    this.files = const [],
    this.streaming = false,
    this.optimistic = false,
    this.failed = false,
    this.versions = const [],
    this.version = 0,
    this.canRegenerate = false,
    this.time,
    this.children = const [],
    this.elapsed,
    this.category,
    this.tool,
    this.source = '',
    this.startsWork = false,
    this.interrupted = false,
    this.multiAgent = false,
    this.fileOrigin,
    this.citations = const [],
  }) : _label = label;

  /// Stable row id. For editing use messageId, never the row id.
  final String id;

  /// user, assistant, thinking, tool, notice, work, toolGroup or system
  final String role;
  final String text;
  final String? _label;
  final String Function()? localizedLabel;
  String? get label => localizedLabel?.call() ?? _label;
  final String? messageId;
  final List<ChatFile> files;
  final bool streaming;
  final bool optimistic;
  final bool failed;

  /// Sibling message ids for the branch selector. [version] is zero-based.
  final List<String> versions;
  final int version;
  final bool canRegenerate;
  final DateTime? time;
  final List<ChatItem> children;
  final Duration? elapsed;
  final String? category;
  final ToolDetail? tool;
  final String source;
  final bool startsWork;
  final bool interrupted;
  final bool multiAgent;
  final String? fileOrigin;
  final List<Map<String, dynamic>> citations;
}

/// A final text block with only the layout information safe for local storage.
/// Neither editable server identities nor nested tool data are retained.
class PreviewAnswer extends ChatItem {
  const PreviewAnswer({
    required super.id,
    required super.text,
    required this.workBefore,
    required this.endsReply,
    super.elapsed,
    super.interrupted,
    super.time,
    super.files,
  }) : super(role: 'assistant', source: 'preview');

  final bool workBefore, endsReply;
}

class PendingAction {
  const PendingAction({
    required this.id,
    required this.kind,
    required this.title,
    required this.detail,
    this.options = const [],
    this.questions = const [],
    this.optionIds = const [],
    this.descriptions = const [],
    this.batchId,
    this.batchIndex = 1,
    this.batchTotal = 1,
    this.approval,
    this.planFile,
    this.fullAccess = false,
    this.reviewProgress,
    this.planPath,
    this.planPrefix,
    this.stamp = '',
    this.taskId,
    this.workspaceId,
  });
  final String id;

  /// tool, plan, question or asta
  final String kind;
  final String title;
  final String detail;
  final List<String> options;
  final List<ActionQuestion> questions;
  final List<String> optionIds, descriptions;
  final String? batchId, planFile;
  final int batchIndex, batchTotal;
  final ApprovalDetails? approval;
  final bool fullAccess;
  final String? reviewProgress;
  final String? planPath, planPrefix;

  /// Hash of the decision evidence, including permission scope and arguments.
  final String stamp;
  final String? taskId;
  final String? workspaceId;
}

/// A presentation copy. The authorization stamp still covers the original request.
class ApprovalDetails {
  const ApprovalDetails(this.type, this.important, this.other, this.edits);
  final String type;
  final Map<String, String> important, other;
  final List<({String before, String after, bool all})> edits;
}

class ActionQuestion {
  const ActionQuestion({
    required this.id,
    required this.text,
    this.options = const [],
  });
  final String id;
  final String text;
  final List<String> options;
}
