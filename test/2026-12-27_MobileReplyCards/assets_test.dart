import 'dart:convert';
import 'dart:io' show File;
import 'dart:typed_data';

import 'package:file/memory.dart';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_math_fork/flutter_math.dart' as formulas;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileFrontend/home_test.dart'
    show Scene, Harness, withSurface;

class _Files extends Scene {
  _Files(String body, {Lane mode = Lane.agent}) {
    id = 'sample';
    current = mode;
    items = [
      const ChatItem(id: 'task', role: 'user', text: 'start', startsWork: true),
      ChatItem(
        id: 'answer',
        role: 'assistant',
        text: body,
        fileOrigin: '@worktree/main',
      ),
    ];
  }

  @override
  String get workspaceId => 'fixture';
  final requests = <ChatFile>[];

  @override
  Future<void> withAttachmentFile(
    ChatFile file,
    Future<void> Function(File) open,
  ) async {
    final saved = MemoryFileSystem().file(file.name);
    saved.writeAsBytesSync(await download(file));
    await open(saved);
  }

  @override
  Future<Uint8List> download(ChatFile file) async {
    requests.add(file);
    if (file.image) {
      return base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
      );
    }
    return utf8.encode('first\nsecond\nthird\nfourth');
  }
}

void main() {
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    setConversationLocale('zh');
  });
  tearDown(() => setConversationLocale(null));

  withSurface('image tags and Markdown use the same unescaped workspace file', (
    t,
  ) async {
    final s = _Files(
      '![替代文字](图片/示例%20A.png)\n\n<show_image src="图片/示例 A.png" />',
    );
    await Harness(t, source: s).mount();
    expect(s.requests, hasLength(1));
    final request = s.requests.single;
    expect(request.workspaceId, 'fixture');
    expect(Uri.parse(request.url!).queryParameters, {
      'path': '@worktree/main/图片/示例 A.png',
      'conversation_id': 'sample',
    });
  });

  withSurface('the source sheet opens just the cited text range', (t) async {
    final s = _Files('内容【file:说明/记录.txt#L2-3】');
    final h = Harness(t, source: s);
    await h.mount();
    await t.tap(find.byWidgetPredicate((w) => w is Tap && w.label == '记录.txt'));
    await h.settle();
    await t.tap(find.text('说明/记录.txt'));
    await h.settle();
    await h.settle();
    expect(
      find.byWidgetPredicate(
        (w) => w is SelectableText && w.data == 'second\nthird',
      ),
      findsOneWidget,
    );
    expect(s.requests.single.name, '记录.txt');
  });

  withSurface('files with a pinned origin do not acquire another origin', (
    t,
  ) async {
    final s = _Files('<show_file path="@worktree/main/file.txt"></show_file>');
    final h = Harness(t, source: s);
    await h.mount();
    await t.tap(find.text('file.txt'));
    await h.settle();
    expect(
      Uri.parse(s.requests.single.url!).queryParameters['path'],
      '@worktree/main/file.txt',
    );
  });

  withSurface('download links keep the original workspace and conversation', (
    t,
  ) async {
    final s = _Files('[打开文档](download://docs/记录%20A.txt)');
    final h = Harness(t, source: s);
    await h.mount();
    await t.tap(find.text('打开文档', findRichText: true));
    await h.settle();
    final file = s.requests.single;
    expect(file.workspaceId, 'fixture');
    expect(Uri.parse(file.url!).queryParameters, {
      'path': '@worktree/main/docs/记录 A.txt',
      'conversation_id': 'sample',
    });
  });

  withSurface('chat cannot load agent files or local pictures', (t) async {
    final s = _Files(
      '<show_file path="a.txt"/>\n![demo](preview.png)\n【file:a.txt】',
      mode: Lane.chat,
    );
    await Harness(t, source: s).mount();
    expect(s.requests, isEmpty);
    expect(find.text('文件不可用'), findsOneWidget);
  });

  withSurface('inline and display math exclude code and prices', (t) async {
    final s = _Files(
      r'价格 $10 和 $5，`$skip$` 与 $x^2$'
      '\n\n'
      r'$$\frac{1}{2}$$',
    );
    await Harness(t, source: s).mount();
    expect(find.byType(formulas.Math), findsNWidgets(2));
  });
}
