// Run from any directory with node mobile/tool/sync_tool_status.mjs [--check].
// Keep the mobile waiting labels tied to the actual Web status mapping and locales.
import { readFileSync, writeFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const root = new URL('../../', import.meta.url);
const read = path => readFileSync(new URL(path, root), 'utf8');
const desktop = read('static/src/utils/chatDisplay.ts');
const locales = Object.fromEntries(['zh-CN', 'en-US'].map(locale => [locale, {
  tools: read(`static/src/locales/${locale}/toolResults.ts`),
  computer: read(`static/src/locales/${locale}/computer.ts`),
  chat: read(`static/src/locales/${locale}/chat.ts`),
}]));

// Restrict evaluation to a single quoted literal; reject unexpected syntax so
// source changes cannot silently create an incomplete or inaccurate table.
const literalPattern = String.raw`('(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*")`;
function literal(text, key, label) {
  const match = text.match(new RegExp(`^\\s*${key}:\\s*${literalPattern}\\s*,?\\s*(?://.*)?$`, 'm'));
  if (!match) throw Error(`Cannot parse ${label}.${key}`);
  return runInNewContext(match[1], Object.create(null));
}
function block(text, key, label) {
  const match = text.match(new RegExp(`^\\s*${key}:\\s*\\{\\s*\\n([\\s\\S]*?)^\\s*\\},?\\s*$`, 'm'));
  if (!match) throw Error(`Cannot parse ${label}.${key}`);
  const rows = new Map();
  const linePattern = new RegExp(`^\\s*(\\w+):\\s*${literalPattern}\\s*,?\\s*(?://.*)?$`);
  for (const line of match[1].split('\n')) {
    if (!line.trim() || line.trimStart().startsWith('//')) continue;
    const row = line.match(linePattern);
    if (!row || rows.has(row[1])) throw Error(`Cannot parse ${label}.${key}: ${line}`);
    rows.set(row[1], runInNewContext(row[2], Object.create(null)));
  }
  if (!rows.size) throw Error(`Empty ${label}.${key}`);
  return rows;
}
function statusMapping(status) {
  const source = desktop.match(new RegExp(`^    ${status}: \\{\\n([\\s\\S]*?)^    \\}`, 'm'))?.[1];
  if (!source) throw Error(`Cannot parse desktop ${status} mapping`);
  const result = new Map();
  const pattern = new RegExp(`^\\s*(\\w+): t\\('toolResults\\.${status}Status\\.(\\w+)'\\),?\\s*$`);
  for (const line of source.split('\n')) {
    if (!line.trim() || line.trimStart().startsWith('//')) continue;
    const row = line.match(pattern);
    if (!row || result.has(row[1])) throw Error(`Cannot parse desktop ${status}: ${line}`);
    result.set(row[1], row[2]);
  }
  if (!result.has('fallback') || !result.has('mcpTool')) {
    throw Error(`Missing desktop ${status} fallback`);
  }
  return result;
}
const browserSource = desktop.match(/^const BROWSER_STATUS_GROUPS:[^=]*= \{\n([\s\S]*?)^\};/m)?.[1];
if (!browserSource) throw Error('Cannot parse desktop browser groups');
const browserGroups = new Map();
for (const line of browserSource.split('\n')) {
  if (!line.trim() || line.trimStart().startsWith('//')) continue;
  const match = line.match(/^\s*(\w+): '([^']+)',?\s*$/);
  if (!match || browserGroups.has(match[1])) throw Error(`Cannot parse browser group: ${line}`);
  browserGroups.set(match[1], match[2]);
}
const translated = (zh, en, key, context) => {
  if (!zh.has(key) || !en.has(key)) throw Error(`Missing ${context}.${key} translation`);
  return [zh.get(key), en.get(key)];
};
const dart = value => JSON.stringify(value).replaceAll('$', '\\$');
const pair = ([zh, en]) => `(${dart(zh)}, ${dart(en)})`;
const lines = [
  '// Generated from Web chatDisplay.ts and zh-CN/en-US locale files.',
  '// Run node mobile/tool/sync_tool_status.mjs to refresh. Do not edit directly.',
  '// dart format off',
  '',
];
for (const status of ['preparing', 'running']) {
  const map = statusMapping(status);
  const zh = block(locales['zh-CN'].tools, `${status}Status`, 'zh-CN');
  const en = block(locales['en-US'].tools, `${status}Status`, 'en-US');
  const rows = new Map([...map].map(([name, key]) => [name, translated(zh, en, key, status)]));
  // resolveStatusKey() maps browser calls through these keys. If Web has not
  // registered a group in its status table, it falls back to the generic text.
  for (const [name, group] of browserGroups) {
    const key = map.get(group) ?? map.get('fallback');
    rows.set(name, translated(zh, en, key, status));
  }
  if (map.has('browser')) rows.set('__browser', translated(zh, en, map.get('browser'), status));
  if (status === 'running') {
    for (const key of ['readSearch', 'readExtract']) {
      rows.set(`__${key}`, translated(zh, en, key, status));
    }
  }
  lines.push(`const web${status[0].toUpperCase() + status.slice(1)}Status = <String, (String, String)>{`);
  for (const [name, values] of rows) lines.push(`  ${dart(name)}: ${pair(values)},`);
  lines.push('};', '');
}
const zhComputer = block(locales['zh-CN'].computer, 'actions', 'zh-CN computer');
const enComputer = block(locales['en-US'].computer, 'actions', 'en-US computer');
if (zhComputer.size !== enComputer.size || [...enComputer.keys()].some(key => !zhComputer.has(key))) {
  throw Error('Computer action locale keys differ');
}
lines.push('const webComputerActions = <String, (String, String)>{');
for (const [key] of zhComputer) {
  lines.push(`  ${dart(key)}: ${pair(translated(zhComputer, enComputer, key, 'computer'))},`);
}
lines.push('};', '');
for (const [name, source, key] of [
  ['webComputerTitle', 'computer', 'title'],
  ['webHintedStatus', 'tools', 'hinted'],
  ['webExecutingTool', 'chat', 'executingTool'],
]) {
  lines.push(`const ${name} = ${pair(['zh-CN', 'en-US'].map(locale => literal(locales[locale][source], key, `${locale} ${source}`)))};`);
}
lines.push('');
const result = lines.join('\n');
const out = new URL('../lib/data/web_tool_status.g.dart', import.meta.url);
if (process.argv.includes('--check')) {
  if (readFileSync(out, 'utf8') !== result) throw Error('Run node mobile/tool/sync_tool_status.mjs');
} else {
  writeFileSync(out, result);
}
