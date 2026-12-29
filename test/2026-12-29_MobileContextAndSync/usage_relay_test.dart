import 'dart:io';
import 'package:astrion_mobile/data/conversations.dart';
import 'package:flutter_test/flutter_test.dart';
import '../2026-12-27_MobileRemote/fixture.dart';
import '../2026-12-27_MobileConversations/relay_test.dart' show until;

void main() {
  test(
    'Agent usage endpoint returns the scoped counters and ledger via Relay',
    () async {
      HttpOverrides.global = null;
      final remote = await connectFixture();
      addTearDown(closeFixture);
      final c = Conversations(remote);
      addTearDown(c.dispose);
      await c.start();
      await c.switchLane(Lane.agent);
      final model = c.models.firstWhere((m) => m.key.contains('mobile-e2e'));
      await c.setModel(model.key, thinking: false);
      await c.send('Synthetic usage check');
      await until(c, () => !c.running && !c.refreshing, 'initial reply');
      await c.refreshTokenTotals();
      // The local SSE fixture deliberately omits usage. The empty ledger must
      // still be returned under the selected workspace, with no invented rate.
      expect(c.tokenTotals.input, 0);
      expect(c.tokenTotals.output, 0);
      expect(c.tokenTotals.hitRate, isNull);
      expect(c.tokenTotals.costs['currency'], 'USD');
      expect(c.tokenTotals.costs['has_priced'], isFalse);
      expect(c.tokenTotals.costs['total_usd'], isNotNull);
    },
    skip: Platform.environment['MOBILE_TEST_RELAY'] == null
        ? 'Use the disposable Relay fixture.'
        : false,
    timeout: const Timeout(Duration(minutes: 3)),
  );
}
