import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/network/remote.dart';

class _Bound implements Remote {
  @override
  String get deviceId => 'test-machine';
  @override
  String get deviceName => 'Mac';
  @override
  String get origin => 'https://example.invalid';
  @override
  String get scope => 'synthetic';
  @override
  dynamic noSuchMethod(Invocation i) =>
      throw StateError(i.memberName.toString());
}

class Scene extends Conversations {
  Scene() : super(_Bound());
  @override
  Future<void> start() async {}
  @override
  bool get loading => false;
  @override
  bool get canSend => !sending && !running;
  @override
  bool get running => active;
  @override
  bool get sending => inFlight;
  @override
  String? get conversationId => id;
  @override
  List<ChatItem> get messages => items;
  @override
  bool get thinking => true;
  @override
  String get model => '6.3 Astra';
  @override
  String? get effort => 'xhigh';
  @override
  String get title => '新对话';
  @override
  List<PendingAction> get pending => approvals;
  List<PendingAction> approvals = [];
  String? decision;
  @override
  Future<void> respond(
    PendingAction action, {
    bool allow = false,
    String? answer,
    int? optionIndex,
    Map<String, String>? answers,
  }) async {
    decision = allow ? (answer ?? '') : 'rejected';
    approvals = [];
    notifyListeners();
  }

  @override
  List<ThreadInfo> searchLocal(String query) =>
      history.where((item) => item.title.contains(query)).toList();
  @override
  Future<List<ThreadInfo>> search(String query) async => searchLocal(query);
  @override
  Lane get lane => current;
  @override
  List<ThreadInfo> get history => List.generate(
    25,
    (i) => ThreadInfo(
      lane: lane,
      id: 'chat-$i',
      title: [
        '查询任务运行时间',
        '工作区变更记录',
        '准备一次旅行',
        '简历排版建议',
        '整理今天的会议',
        '代码审查',
        '项目计划',
      ][i % 7],
    ),
  );
  @override
  Future<void> refreshHistory() async {}
  @override
  Future<void> refreshSidebar({String query = ''}) async {}
  @override
  Future<void> refresh() async {}
  @override
  Future<void> stop() async {
    active = false;
    notifyListeners();
  }

  @override
  Future<void> switchLane(Lane target) async {
    if (target != current) {
      items = [];
      id = null;
      active = false;
      raw = '';
    }
    current = target;
    notifyListeners();
  }

  @override
  Future<void> newThread() async {
    items = [];
    id = null;
    active = false;
    inFlight = false;
    notifyListeners();
  }

  @override
  Future<void> open(ThreadInfo thread) async {
    id = thread.id;
    items = [ChatItem(id: 'history', role: 'assistant', text: thread.title)];
    notifyListeners();
  }

  @override
  void setDraft(String text) {
    raw = text;
  }

  @override
  String get draft => raw;
  @override
  Future<void> send(String text, {List<PickedFile> files = const []}) async {
    raw = '';
    inFlight = true;
    items = [
      ...items,
      ChatItem(id: 'user:local', role: 'user', optimistic: true, text: text),
    ];
    notifyListeners();
  }

  void accept() {
    inFlight = false;
    active = true;
    id = 'server';
    items = [ChatItem(id: 'user:local', role: 'user', text: items.last.text)];
    notifyListeners();
  }

  void reply(String text, {bool complete = false}) {
    active = !complete;
    items = [
      items.first,
      ChatItem(id: 'answer', role: 'assistant', text: text, streaming: active),
    ];
    notifyListeners();
  }

  void change(List<ChatItem> value) {
    items = value;
    notifyListeners();
  }

  String raw = '';
  Lane current = Lane.chat;
  String? id;
  List<ChatItem> items = [];
  bool inFlight = false, active = false;
}
