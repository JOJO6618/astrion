part of '../ui/library.dart';

Future<void> openUpdateSettings(BuildContext context) => _openSettings<void>(
  context,
  (ctx) => _SettingsFrame(
    title: ctx.tr('软件更新', 'Software update'),
    body: ListenableBuilder(
      listenable: updates,
      builder: (context, _) {
        final item = updates.available;
        return ListView(
          padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 20),
          children: [
            Center(
              child: Text(
                'Astrion Remote ${updates.version} (${updates.code})',
                style: TextStyle(
                  fontSize: 16,
                  color: ctx.ink,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ),
            const SizedBox(height: 24),
            if (item != null) ...[
              _Group(
                children: [
                  MenuRow(
                    CupertinoIcons.arrow_down,
                    updateStatus(ctx, item),
                    () {
                      if (updates.phase == 'available') {
                        _openSettings<void>(
                          ctx,
                          (detail) => _SettingsFrame(
                            title: 'Astrion Remote ${item.version}',
                            body: Padding(
                              padding: const EdgeInsets.only(top: 16),
                              child: ReleaseDetails(
                                item,
                                onAnswer: (name) {
                                  _SettingsPanel.of(detail).close();
                                  unawaited(
                                    updates.action(name, target: item.code),
                                  );
                                },
                              ),
                            ),
                          ),
                        );
                      } else {
                        unawaited(runUpdateAction(ctx, item));
                        if (updates.phase == 'paused' ||
                            updates.phase == 'failed') {
                          _SettingsPanel.of(ctx).close();
                        }
                      }
                    },
                    value: updateAction(ctx),
                  ),
                  if (updates.phase == 'paused' || updates.phase == 'failed')
                    MenuRow(
                      CupertinoIcons.xmark,
                      ctx.tr('取消下载', 'Cancel download'),
                      () => updates.action('cancel', target: item.code),
                      danger: true,
                    ),
                ],
              ),
              const SizedBox(height: 18),
            ],
            _Group(
              children: [
                MenuRow(
                  CupertinoIcons.refresh,
                  ctx.tr('检查更新', 'Check for updates'),
                  updates.check,
                  value: updates.checking
                      ? ctx.tr('检查中', 'Checking')
                      : updates.offline
                      ? ctx.tr('检查失败', 'Check failed')
                      : item == null && updates.history.isNotEmpty
                      ? ctx.tr('已是最新版本', 'Up to date')
                      : null,
                ),
                if (updates.history.isNotEmpty)
                  MenuRow(
                    CupertinoIcons.clock,
                    ctx.tr('历史版本', 'Version history'),
                    () {
                      _openSettings<void>(
                        ctx,
                        (history) => _SettingsFrame(
                          title: history.tr('历史版本', 'Version history'),
                          body: ListView(
                            padding: const EdgeInsets.symmetric(horizontal: 22),
                            children: [
                              for (final release in updates.history)
                                Padding(
                                  padding: const EdgeInsets.symmetric(
                                    vertical: 16,
                                  ),
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        release.version,
                                        style: TextStyle(
                                          fontSize: 19,
                                          fontWeight: FontWeight.w600,
                                          color: history.ink,
                                        ),
                                      ),
                                      Text(
                                        release.date,
                                        style: TextStyle(
                                          fontSize: 13,
                                          color: history.secondary,
                                        ),
                                      ),
                                      const SizedBox(height: 10),
                                      Text(
                                        history.zh ? release.zh : release.en,
                                        style: TextStyle(
                                          fontSize: 16,
                                          height: 1.6,
                                          color: history.ink,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                            ],
                          ),
                        ),
                      );
                    },
                    arrow: true,
                  ),
              ],
            ),
          ],
        );
      },
    ),
  ),
);
