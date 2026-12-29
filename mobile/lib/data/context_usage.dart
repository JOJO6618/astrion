part of 'conversations.dart';

/// REST and Chat use total_*, while Agent token_update uses cumulative_*.
/// Speed-only events and lightweight bootstraps carry no cumulative counters.
class TokenTotals {
  const TokenTotals({
    this.input,
    this.output,
    this.cached,
    this.exempt = 0,
    this.costs = const {},
  });
  final int? input, output, cached;
  final int exempt;
  final Row costs;

  double? get hitRate {
    final effective = (input ?? 0) - exempt;
    return effective <= 0 || cached == null ? null : cached! * 100 / effective;
  }

  TokenTotals merge(Row data) {
    int? read(String name, int? old) {
      final value =
          data['total_${name}_tokens'] ?? data['cumulative_${name}_tokens'];
      return value is int && value >= 0 ? value : old;
    }

    final i = read('input', input), o = read('output', output);
    final c = read('cached_input', cached);
    final e = number(data['cache_exempt_input_tokens'], exempt);
    final cost = data.containsKey('costs') ? row(data['costs']) : costs;
    if (input == i &&
        output == o &&
        cached == c &&
        exempt == e &&
        sameWire(cost, costs)) {
      return this;
    }
    return TokenTotals(input: i, output: o, cached: c, exempt: e, costs: cost);
  }
}

typedef QuotaSource = ({bool openCode, String provider});
typedef QuotaWindow = ({String key, int seconds, int used, DateTime? reset});
typedef QuotaReport = ({
  String label,
  String account,
  List<QuotaWindow> windows,
});

extension ContextUsage on Conversations {
  TokenTotals get tokenTotals => _page.controls.totals;
  bool get displayCny => _contextPrefs.cny;

  Future<void> refreshTokenTotals() async {
    final page = _page;
    final id = page.id;
    if (id == null || page.lane != Lane.agent || page.offline || page.cached) {
      return;
    }
    final before = page.controls.totals;
    final result = await remote.get(
      '/api/conversations/${pathPart(id)}/token-statistics',
      workspace: page.workspace,
    );
    if (!_owns(page) ||
        page.id != id ||
        !identical(before, page.controls.totals)) {
      return;
    }
    final data = row(result['data']);
    if (result['success'] != true || threadId(data['conversation_id']) != id) {
      return;
    }
    final next = before.merge(data);
    if (!identical(before, next)) {
      page.controls.totals = next;
      _changed();
    }
  }

  QuotaSource? get quotaSource {
    if (!_contextPrefs.quotaEnabled) return null;
    final selected = _page.models.where((m) => m.key == model).firstOrNull;
    final provider = selected?.providerId ?? '';
    final go = provider == 'ocgo' || provider.startsWith('ocgo-');
    final codex = selected?.isChatgpt == true;
    final source = _contextPrefs.quotaSource;
    if (source == 'opencode' || (source == 'auto' && go)) {
      return (openCode: true, provider: go ? provider : '');
    }
    if (source == 'chatgpt' || (source == 'auto' && codex)) {
      if (codex && provider.isEmpty) return null;
      return (openCode: false, provider: codex ? provider : '');
    }
    return null;
  }

  Future<QuotaReport?> readQuota(
    QuotaSource source, {
    required bool Function() current,
  }) async {
    final page = _page;
    bool valid() => _owns(page) && current() && quotaSource == source;
    if (!valid()) return null;
    var id = source.provider;
    late final Row response;
    late final Iterable<Row> windows;
    if (source.openCode) {
      final query = id.isEmpty
          ? ''
          : '?provider_id=${Uri.encodeQueryComponent(id)}';
      response = await remote.get('/api/subscription/opencode-usage$query');
      if (id.isNotEmpty && response['provider_id'] != id) return null;
      windows = rows(response['windows']);
    } else {
      // Only a manually pinned source may use a different model's default account.
      if (id.isEmpty) {
        final accounts = await remote.get('/api/codex/accounts');
        if (!valid() || accounts['success'] == false) return null;
        id =
            rows(accounts['accounts'])
                .where(
                  (a) =>
                      a['connected'] == true && a['credential_missing'] != true,
                )
                .map((a) => str(a['id']))
                .where((key) => key.isNotEmpty)
                .firstOrNull ??
            '';
        if (id.isEmpty) return null;
      }
      response = await remote.get(
        '/api/codex/usage?account_id=${Uri.encodeQueryComponent(id)}',
      );
      if (response['account_id'] != id) return null;
      final limits = row(row(response['usage'])['rate_limit']);
      windows = [
        row(limits['primary_window']),
        row(limits['secondary_window']),
      ];
    }
    if (!valid() || response['success'] != true) return null;
    final now = DateTime.now();
    final result = <QuotaWindow>[];
    for (final w in windows) {
      final used = w[source.openCode ? 'percent' : 'used_percent'];
      if (used is! num || !used.isFinite) continue;
      final after = number(w['reset_after_seconds'], -1);
      final reset =
          instant(w['reset_at']) ??
          (after < 0 ? null : now.add(Duration(seconds: after)));
      if (reset != null && !reset.isAfter(now)) continue;
      result.add((
        key: str(w['key']),
        seconds: number(w['limit_window_seconds']),
        used: used.round().clamp(0, 100),
        reset: reset,
      ));
    }
    if (result.isEmpty) return null;
    return (
      label: source.openCode
          ? str(response['label'], 'OpenCode Go')
          : 'ChatGPT',
      account: str(response['account_hash']),
      windows: result,
    );
  }
}
