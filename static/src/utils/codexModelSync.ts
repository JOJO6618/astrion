import { t } from '@/locales';

export function codexSyncWarning(fallback: unknown): string {
  if (fallback === 'cache') return t('settings.codexModelsUsingCache');
  if (fallback === 'bootstrap') return t('settings.codexModelsUsingBackup');
  return t('settings.codexModelsRefreshFailed');
}
