import 'dart:async';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:astrion_mobile/data/wire.dart' as wire;
import 'package:astrion_mobile/ui/library.dart';
import 'package:astrion_mobile/ui/style.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileConversations/controller_test.dart' as f;

class UsageHost extends f.Host {
  String provider = 'codex-42';
  bool wrongAccount = false;
  int queries = 0;
  int resetSeconds = 5000;
  Completer<wire.Row>? delayed;
  @override
  Future<wire.Row> get(String path, {String? workspace}) async {
    if (path == '/api/v1/models') {
      return {
        'items': [
          {
            'model_key': 'm',
            'provider_id': provider,
            'is_chatgpt_model': provider.startsWith('codex-'),
          },
        ],
      };
    }
    if (path.endsWith('/token-statistics')) {
      queries++;
      expect(workspace, 'one');
      if (delayed != null) return delayed!.future;
      return {
        'success': true,
        'data': {
          'conversation_id': 'conv_a',
          'total_input_tokens': 12000,
          'total_output_tokens': 352,
          'total_cached_input_tokens': 8000,
          'cache_exempt_input_tokens': 2000,
          'costs': {
            'total_usd': '2.5',
            'has_priced': true,
            'exchange_rate': {'usd_cny': 7.1},
          },
        },
      };
    }
    if (path == '/api/codex/accounts') {
      return {
        'success': true,
        'accounts': [
          {'id': 'x', 'connected': false},
          {'id': 'y', 'connected': true, 'credential_missing': true},
          {'id': 'codex-42', 'connected': true},
        ],
      };
    }
    if (path == '/api/codex/usage?account_id=codex-42') {
      return {
        'success': true,
        'account_id': wrongAccount ? 'other' : 'codex-42',
        'account_hash': 'A1B2',
        'usage': {
          'rate_limit': {
            'primary_window': {
              'used_percent': 64.7,
              'limit_window_seconds': 604800,
              'reset_after_seconds': resetSeconds,
            },
            'secondary_window': {'used_percent': 99, 'reset_at': 1},
          },
        },
      };
    }
    if (path == '/api/subscription/opencode-usage?provider_id=ocgo-work') {
      return {
        'success': true,
        'provider_id': 'ocgo-work',
        'windows': [
          for (final key in ['rolling', 'weekly', 'monthly'])
            {'key': key, 'percent': 17, 'reset_at': '2099-01-01T06:00:00Z'},
        ],
      };
    }
    return super.get(path, workspace: workspace);
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('context numbers always include units, even below one thousand', () {
    for (final entry in <int?, String>{
      null: '—',
      0: '0K',
      1: '0.001K',
      350: '0.35K',
      999: '0.999K',
      1000: '1K',
      1255: '1.26K',
      250000: '250K',
      999994: '999.99K',
      999995: '1M',
      1000000: '1M',
      1234567: '1.23M',
      2000000: '2M',
    }.entries) {
      expect(contextTokenCount(entry.key), entry.value, reason: '${entry.key}');
    }
  });

  test(
    'Chat and Agent totals ignore speed-only frames and exempt cold input',
    () {
      final totals = const TokenTotals().merge({
        'total_input_tokens': 100,
        'total_cached_input_tokens': 0,
        'cache_exempt_input_tokens': 100,
      });
      expect(totals.hitRate, isNull);
      final live = totals.merge({
        'cumulative_input_tokens': 400,
        'cumulative_output_tokens': 19,
        'cumulative_cached_input_tokens': 150,
      });
      expect(live.hitRate, 50);
      expect(live.output, 19);
      expect(live.merge({'token_speed': 20}), same(live));
    },
  );

  test(
    'old statistics cannot land on the same ID in another workspace',
    () async {
      final host = UsageHost()..delayed = Completer<wire.Row>();
      final c = f.controller(host);
      await c.start();
      await c.open(f.first);
      final pending = c.refreshTokenTotals();
      await c.open(f.second);
      host.delayed!.complete({
        'success': true,
        'data': {'conversation_id': 'conv_a', 'total_input_tokens': 31},
      });
      await pending;
      expect(c.tokenTotals.input, isNull);
    },
  );

  test(
    'OpenCode windows and explicitly pinned Codex source use their own connections',
    () async {
      final host = UsageHost()..provider = 'ocgo-work';
      final c = f.controller(host);
      await c.start();
      expect(c.quotaSource?.provider, 'ocgo-work');
      final go = await c.readQuota(c.quotaSource!, current: () => true);
      expect(go!.windows.map((w) => w.key), ['rolling', 'weekly', 'monthly']);
      c.setDisplayPreferences({'subscription_quota_source': 'chatgpt'});
      final codex = await c.readQuota(c.quotaSource!, current: () => true);
      expect(codex!.windows.single.used, 65);
      expect(codex.windows.single.seconds, 604800);
      host.wrongAccount = true;
      expect(await c.readQuota(c.quotaSource!, current: () => true), isNull);
      c.setDisplayPreferences({'subscription_quota_enabled': false});
      expect(c.quotaSource, isNull);
    },
  );

  testWidgets(
    'Chinese subscription and account line up with the threshold text',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(430, 932);
      addTearDown(t.view.reset);
      final host = UsageHost()
        ..snapshot = () {
          final data = f.agent();
          data['data']['current_context_tokens'] = 98500;
          data['data']['compress_limit_tokens'] = 1250000;
          data['data']['context_baseline_tokens'] = 20000;
          return data;
        };
      final c = f.controller(host);
      await t.runAsync(c.start);
      await t.runAsync(() => c.open(f.first));
      c.setDisplayPreferences({'adaptive_compress_enabled': true});
      await t.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.light),
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          locale: const Locale('zh', 'CN'),
          supportedLocales: const [Locale('zh', 'CN')],
          home: const Scaffold(body: Text('phone')),
        ),
      );
      await t.pumpAndSettle();
      unawaited(contextDetails(t.element(find.text('phone')), c));
      await t.pumpAndSettle();
      expect(find.text('98.5K / 1.27M tokens'), findsOneWidget);
      expect(find.text('20K'), findsOneWidget);
      final left = t.getRect(find.text('深度压缩阈值')).left;
      final right = t.getRect(find.text('1.25M')).right;
      final bar = t.getRect(find.byType(LinearProgressIndicator));
      expect(t.getRect(find.text('ChatGPT订阅')).left, closeTo(left, .01));
      expect(t.getRect(find.text('每周')).left, closeTo(left, .01));
      expect(t.getRect(find.text('A1B2')).right, closeTo(right, .01));
      expect(t.getRect(find.text('已用 65%')).right, closeTo(right, .01));
      expect(bar.left, closeTo(left, .01));
      expect(bar.right, closeTo(right, .01));
      Navigator.of(t.element(find.text('ChatGPT订阅'))).pop();
      await t.pumpAndSettle();
    },
  );

  testWidgets(
    'narrow phone removes a window at reset before the next refresh',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(320, 640);
      addTearDown(t.view.reset);
      final host = UsageHost()..resetSeconds = 2;
      final c = f.controller(host);
      await t.runAsync(c.start);
      await t.runAsync(() => c.open(f.first));
      await t.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.dark),
          home: const Scaffold(body: Text('phone')),
        ),
      );
      unawaited(contextDetails(t.element(find.text('phone')), c));
      await t.pumpAndSettle();
      expect(find.text('65% used'), findsOneWidget);
      // The subscription deadline uses the device wall clock. Advance both it
      // and the widget binding's independent timer queue.
      await t.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 2100)),
      );
      await t.pump(const Duration(milliseconds: 2100));
      expect(find.text('65% used'), findsNothing);
      expect(find.text('Subscription quota unavailable'), findsOneWidget);
      expect(host.queries, 1);
      Navigator.of(
        t.element(find.text('Subscription quota unavailable')),
      ).pop();
      await t.pumpAndSettle();
    },
  );

  testWidgets(
    'sheet shows six values, weekly primary quota and stops querying on close',
    (t) async {
      final host = UsageHost()
        ..snapshot = () {
          final result = f.agent();
          result['data']['current_context_tokens'] = 1234;
          return result;
        };
      final c = f.controller(host);
      await t.runAsync(c.start);
      await t.runAsync(() => c.open(f.first));
      c.setDisplayPreferences({'display_currency': 'CNY'});
      await t.pumpWidget(
        MaterialApp(
          theme: phoneTheme(Brightness.light),
          home: Scaffold(
            body: Builder(
              builder: (ctx) => TextButton(
                onPressed: () => contextDetails(ctx, c),
                child: const Text('open'),
              ),
            ),
          ),
        ),
      );
      await t.tap(find.text('open'));
      await t.pumpAndSettle();
      for (final text in [
        '1.23K',
        '1.23K / 250K tokens',
        '250K',
        '12K',
        '0.352K',
        '8K',
        'ChatGPT subscription',
        '80.0%',
        '¥17.7500',
        'Weekly',
        '65% used',
        'A1B2',
      ]) {
        expect(find.text(text), findsOneWidget, reason: text);
      }
      expect(find.text('5 hours'), findsNothing);
      expect(find.text('ChatGPT / Codex'), findsNothing);
      void aligned() {
        final left = t.getRect(find.text('Compression threshold')).left;
        final right = t.getRect(find.text('250K')).right;
        final bar = t.getRect(find.byType(LinearProgressIndicator));
        expect(bar.left, closeTo(left, .01));
        expect(bar.right, closeTo(right, .01));
        expect(
          t.getRect(find.text('ChatGPT subscription')).left,
          closeTo(left, .01),
        );
        expect(t.getRect(find.text('A1B2')).right, closeTo(right, .01));
        expect(t.getRect(find.text('Weekly')).left, closeTo(left, .01));
        expect(t.getRect(find.text('65% used')).right, closeTo(right, .01));
      }

      expect(c.canSetThreshold, isTrue);
      aligned();
      host.snapshot = () => f.agent(running: true);
      await t.runAsync(c.refresh);
      await t.pumpAndSettle();
      expect(c.canSetThreshold, isFalse);
      aligned();
      expect(host.queries, 1);
      await t.pump(const Duration(seconds: 5));
      expect(host.queries, 2);
      Navigator.of(t.element(find.text('Weekly'))).pop();
      await t.pumpAndSettle();
      await t.pump(const Duration(seconds: 65));
      expect(host.queries, 2);
    },
  );
}
