type NumericLike = number | string | null | undefined;

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];
const RATE_UNITS = ['B/s', 'KB/s', 'MB/s', 'GB/s'];

function normalizeNumber(value: NumericLike): number {
  const num = Number(value);
  return Number.isFinite(num) ? num : 0;
}

export function formatTokenCount(tokens: NumericLike): string {
  const num = normalizeNumber(tokens);
  if (num < 1000) {
    return num.toString();
  }
  if (num < 1000000) {
    return `${(num / 1000).toFixed(1)}K`;
  }
  return `${(num / 1000000).toFixed(1)}M`;
}

export function formatBytes(bytes: NumericLike): string {
  if (bytes === null || typeof bytes === 'undefined') {
    return '—';
  }
  let value = Number(bytes);
  if (!Number.isFinite(value)) {
    return '—';
  }
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    value /= 1024;
    unitIndex++;
  }
  const decimals = value >= 10 || unitIndex === 0 ? 0 : 1;
  return `${value.toFixed(decimals)} ${BYTE_UNITS[unitIndex]}`;
}

export function formatRate(bytesPerSecond: NumericLike): string {
  if (bytesPerSecond === null || typeof bytesPerSecond === 'undefined') {
    return '—';
  }
  let value = Number(bytesPerSecond);
  if (!Number.isFinite(value)) {
    return '—';
  }
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < RATE_UNITS.length - 1) {
    value /= 1024;
    unitIndex++;
  }
  const decimals = value >= 10 || unitIndex === 0 ? 0 : 1;
  return `${value.toFixed(decimals)} ${RATE_UNITS[unitIndex]}`;
}
