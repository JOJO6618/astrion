part of 'library.dart';

class _UsageDetails extends StatefulWidget {
  const _UsageDetails({super.key, required this.data, required this.source});
  final Conversations data;
  final QuotaSource? source;

  @override
  State<_UsageDetails> createState() => _UsageDetailsState();
}

class _UsageDetailsState extends State<_UsageDetails>
    with WidgetsBindingObserver {
  Timer? _statsTimer, _quotaTimer, _expiryTimer;
  int _generation = 0;
  QuotaReport? _report;
  bool _loaded = false;
  late bool _unavailable;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _unavailable = widget.data.cached || widget.data.offline;
    _start();
  }

  @override
  void didUpdateWidget(_UsageDetails oldWidget) {
    super.didUpdateWidget(oldWidget);
    final blocked = widget.data.cached || widget.data.offline;
    if (blocked == _unavailable) return;
    _unavailable = blocked;
    _stop();
    _start();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _stop();
    if (state == AppLifecycleState.resumed) _start();
  }

  void _stop() {
    _generation++;
    _statsTimer?.cancel();
    _quotaTimer?.cancel();
    _expiryTimer?.cancel();
  }

  // Drop individual expired windows even while a refresh is still in flight.
  void _checkExpiry() {
    _expiryTimer?.cancel();
    final report = _report;
    if (report == null) return;
    final now = DateTime.now();
    final valid = report.windows
        .where((w) => w.reset?.isAfter(now) ?? true)
        .toList();
    if (valid.length != report.windows.length) {
      setState(() {
        _report = valid.isEmpty
            ? null
            : (label: report.label, account: report.account, windows: valid);
      });
    }
    final resets = valid.map((w) => w.reset).whereType<DateTime>().toList()
      ..sort();
    if (resets.isNotEmpty) {
      _expiryTimer = Timer(resets.first.difference(now), _checkExpiry);
    }
  }

  void _start() {
    if (_unavailable) return;
    _checkExpiry();
    final generation = _generation;
    bool current() => mounted && generation == _generation;
    final c = widget.data;
    Future<void> stats() async {
      try {
        await c.refreshTokenTotals();
      } catch (_) {
        // Keep the last verified totals on a transient failure.
      }
      if (current()) _statsTimer = Timer(const Duration(seconds: 5), stats);
    }

    final source = widget.source;
    Future<void> quota() async {
      QuotaReport? result;
      try {
        result = await c.readQuota(source!, current: current);
      } catch (_) {
        // Never present an unverified account or expired window as current.
      }
      if (!current()) return;
      setState(() {
        _report = result;
        _loaded = true;
      });
      _checkExpiry();
      _quotaTimer = Timer(const Duration(minutes: 1), quota);
    }

    if (c.lane == Lane.agent && c.conversationId != null) unawaited(stats());
    if (source != null) unawaited(quota());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _stop();
    super.dispose();
  }

  String _money(TokenTotals totals) {
    final costs = totals.costs;
    if (costs.isEmpty) return '—';
    final partial = costs['partial'] == true;
    if (partial && costs['has_priced'] != true) {
      return context.tr('未计价', 'Unpriced');
    }
    final cny = widget.data.displayCny;
    final rate = cny ? row(costs['exchange_rate'])['usd_cny'] : 1;
    final usd = double.tryParse('${costs['total_usd']}');
    if (rate is! num ||
        !rate.isFinite ||
        rate <= 0 ||
        usd == null ||
        !usd.isFinite) {
      return '—';
    }
    final amount = '${cny ? '¥' : r'$'}${(usd * rate).toStringAsFixed(4)}';
    return partial ? '$amount ${context.tr('部分', 'partial')}' : amount;
  }

  String _window(QuotaWindow w) {
    if (w.key == 'rolling' || (w.seconds - 18000).abs() <= 3600) {
      return context.tr('5 小时', '5 hours');
    }
    if (w.key == 'weekly' || (w.seconds - 604800).abs() <= 30240) {
      return context.tr('每周', 'Weekly');
    }
    if (w.key == 'monthly') return context.tr('每月', 'Monthly');
    if (w.seconds <= 0) return context.tr('额度', 'Quota');
    final days = w.seconds >= 172800;
    final amount = (w.seconds / (days ? 86400 : 3600))
        .toStringAsFixed(1)
        .replaceFirst(RegExp(r'\.0$'), '');
    return days
        ? context.tr('$amount 天', '$amount days')
        : context.tr('$amount 小时', '$amount hours');
  }

  Widget _windowRow(QuotaWindow window) {
    final reset = window.reset;
    final when = reset == null
        ? ''
        : '${reset.month}/${reset.day} ${TimeOfDay.fromDateTime(reset).format(context)}';
    return Padding(
      padding: const EdgeInsets.only(top: 10),
      child: Column(
        children: [
          Row(
            children: [
              Text(_window(window), style: const TextStyle(fontSize: 14)),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  reset == null ? '' : context.tr('$when 重置', 'Resets $when'),
                  style: TextStyle(fontSize: 12, color: context.secondary),
                ),
              ),
              Text(
                context.tr('已用 ${window.used}%', '${window.used}% used'),
                style: const TextStyle(
                  fontSize: 13,
                  fontWeight: FontWeight.w500,
                ),
              ),
            ],
          ),
          const SizedBox(height: 6),
          LinearProgressIndicator(
            value: window.used / 100,
            borderRadius: BorderRadius.circular(3),
            minHeight: 5,
            color: window.used >= 95 ? context.danger : context.tint,
            backgroundColor: context.wash,
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = widget.data;
    final t = c.tokenTotals;
    final entries = [
      (context.tr('当前上下文', 'Context'), contextTokenCount(c.contextUsed)),
      (context.tr('累计输入', 'Total input'), contextTokenCount(t.input)),
      (context.tr('累计输出', 'Total output'), contextTokenCount(t.output)),
      (context.tr('累计缓存输入', 'Cached input'), contextTokenCount(t.cached)),
      (
        context.tr('缓存命中率', 'Cache hit rate'),
        t.hitRate == null ? '—' : '${t.hitRate!.toStringAsFixed(1)}%',
      ),
      (context.tr('总花费', 'Total cost'), _money(t)),
    ];
    final report = _unavailable ? null : _report;
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: LayoutBuilder(
              builder: (ctx, constraints) {
                final columns =
                    constraints.maxWidth >=
                        MediaQuery.textScalerOf(ctx).scale(102) * 3
                    ? 3
                    : 2;
                return Wrap(
                  runSpacing: 14,
                  children: [
                    for (final (label, value) in entries)
                      SizedBox(
                        width: constraints.maxWidth / columns,
                        child: Column(
                          children: [
                            Text(
                              label,
                              style: TextStyle(
                                fontSize: 12,
                                color: ctx.secondary,
                              ),
                            ),
                            const SizedBox(height: 3),
                            FittedBox(
                              fit: BoxFit.scaleDown,
                              child: Text(
                                value,
                                style: const TextStyle(
                                  fontSize: 16,
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                  ],
                );
              },
            ),
          ),
          if (widget.source case final source?)
            Padding(
              padding: _SettingItem.valueInsets(showArrow: c.canSetThreshold),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  const SizedBox(height: 22),
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          source.openCode
                              ? report?.label ?? 'OpenCode Go'
                              : context.tr('ChatGPT订阅', 'ChatGPT subscription'),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            fontWeight: FontWeight.w600,
                            fontSize: 16,
                          ),
                        ),
                      ),
                      if (report != null && report.account.isNotEmpty) ...[
                        const SizedBox(width: 8),
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            maxWidth: MediaQuery.sizeOf(context).width * .36,
                          ),
                          child: Text(
                            report.account,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            textAlign: TextAlign.right,
                            style: TextStyle(
                              color: context.secondary,
                              fontSize: 12,
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                  if (report != null)
                    for (final w in report.windows) _windowRow(w)
                  else
                    Padding(
                      padding: const EdgeInsets.only(top: 10),
                      child: Text(
                        _loaded || _unavailable
                            ? context.tr(
                                '订阅额度暂不可用',
                                'Subscription quota unavailable',
                              )
                            : context.tr(
                                '正在查询订阅额度…',
                                'Checking subscription quota…',
                              ),
                        style: TextStyle(
                          color: context.secondary,
                          fontSize: 13,
                        ),
                      ),
                    ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
