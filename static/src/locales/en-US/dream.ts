export default {
  title: 'Dream',
  enabled: 'Review conversations',
  enabledDesc: 'Review updated workspace and Chat conversations and deliver the findings to Asta.',
  progress: 'Reviewed {days} days',
  running: 'Reviewing {completed} / {total} groups',
  pending: '{count} batches will be retried on later nights',
  nightlyTime: 'Nightly review time',
  nightlyTimeDesc: 'Uses your computer’s local time, shared with Asta’s nightly compaction.',
  groupModel: 'Group review model',
  summaryModel: 'Final summary model',
  inheritLow: 'Use the low-intelligence sub-agent model',
  inheritHigh: 'Use the high-intelligence sub-agent model',
  sources: 'Review sources',
  firstTitle: 'Enable Dream',
  firstPrompt:
    'This is your first time enabling Dream. Would you like to review past conversations? This may take some time.',
  lookback: 'Days to look back',
  skip: 'Skip history',
  start: 'Start review',
  invalidDays: 'Enter a number of days between 1 and 36500.',
  invalidTime: 'Enter a valid time, such as 03:00.'
} as const;
