import 'dart:convert';
import 'package:astrion_mobile/updates/controller.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

class TestUpdates extends RemoteUpdates {
  @override
  bool get supported => true;
}

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  late TestUpdates updates;
  late int target, ignored, checks;
  late String phase;
  late List<String> calls;
  setUp(() {
    updates = TestUpdates();
    target = 61;
    ignored = -1;
    checks = 0;
    phase = 'available';
    calls = [];
    binding.defaultBinaryMessenger.setMockMethodCallHandler(RemoteUpdates.channel, (call) async {
      calls.add(call.method);
      if (call.method == 'check') checks++;
      if (call.method == 'ignore') ignored = call.arguments['code'];
      if (call.method == 'start') phase = 'downloading';
      if (call.method == 'pause') phase = 'paused';
      return {'code':60, 'version':'0.9.9', 'bytes':63, 'phase':phase, 'ignored':ignored,
        'json':jsonEncode({'releases':[{'code':target,'version':'1.0.0','size':100,'date':'2026-12-30','zh':'测试','en':'Test'}]})};
    });
  });
  tearDown(() {
    updates.stop();
    binding.defaultBinaryMessenger.setMockMethodCallHandler(RemoteUpdates.channel,null);
  });
  testWidgets('cold start, six hours and only one ignored build', (tester) async {
    await updates.start();
    expect(checks,1);
    expect(updates.banner,isTrue);
    updates.dismiss();
    await tester.pump();
    expect(ignored,61);
    expect(updates.banner,isFalse);
    await tester.pump(const Duration(hours:6,seconds:1));
    expect(checks,2);
    expect(calls, isNot(contains('start')));
    expect(updates.banner,isFalse);
    target++;
    await updates.check();
    expect(updates.banner,isTrue);
    await updates.action('start',target:61);
    expect(calls, isNot(contains('start')));
    updates.stop();
  });
  testWidgets('manual download, hide progress, pause and show ready without auto install', (tester) async {
    await updates.start();
    await updates.action('start');
    expect(updates.percent,63);
    updates.dismiss();
    expect(calls,isNot(contains('ignore')));
    expect(calls,isNot(contains('pause')));
    await updates.action('pause');
    expect(updates.phase,'paused');
    await updates.action('start');
    phase = 'ready';
    await tester.pump(const Duration(milliseconds:350));
    expect(updates.banner,isTrue);
    expect(calls,isNot(contains('install')));
    updates.stop();
  });
  testWidgets('updated app does not show release content', (tester) async {
    target=60;
    phase='idle';
    await updates.start();
    expect(updates.banner,isFalse);
    expect(updates.history.single.version,'1.0.0');
    updates.stop();
  });
}
