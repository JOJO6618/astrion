// Run from any directory with node mobile/tool/sync_web_icons.mjs [--check].
// The mobile app never fetches the host's sprite or a supplied provider URL.
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
const root = new URL('../../static/', import.meta.url);
const read = path => readFileSync(new URL(path, root), 'utf8');
const source = read('src/utils/icons.ts');
const glyphs = new Map();
for (const folder of ['', 'providers/']) {
  const prefix = 'icons/' + folder;
  for (const file of readdirSync(new URL(prefix, root)).sort()) {
    if (!file.endsWith('.svg')) continue;
    // A provider favicon includes an unused light/dark CSS filter reset.
    const svg=read(prefix+file).replace(/<style>@media[^]*?<\/style>/g, '');
    glyphs.set(folder + file.slice(0, -4), svg);
  }
}
// flutter_svg does not implement stylesheets. Inline the exact avatar mask
// geometry and stroke overrides from static/src/utils/icons.ts.
glyphs.set('asta', read('astrion-avatar.svg')
  .replace(/[ \t]*<style>[\s\S]*?<\/style>/, '')
  .replace(/viewBox="[^"]+"/, 'viewBox="6 2 188 188"')
  .replace(/class="sa-(frame|eye)"/g, (_, kind) =>
    'stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" fill="none" stroke-width="' +
    (kind === 'frame' ? '15.5' : '14') + '"'));
function values(key) {
  const block = source.split('const ' + key + ' = Object.freeze({')[1]?.split('}')[0];
  const rows = [...(block ?? '').matchAll(/^\s*(\w+):\s*'([^']+)'/gm)];
  if (!rows.length) throw Error('Cannot parse ' + key);
  return new Map(rows.map(([, name, value]) => [name, value]));
}
const aliases = values('ICON_FILES');
const tools = key => [...values(key)].map(([name, alias]) => {
  const glyph = aliases.get(alias);
  if (!glyphs.has(glyph)) throw Error(name + ': missing glyph ' + alias);
  return [name, glyph];
});
// The mobile home silhouette from the reference recording (formerly
// _HomeMark). Both the Flutter sidebar and the UIKit dock use this path.
const home = 'M0 11.3Q0 9.3 1.9 7.9L10 1.45Q13 -.95 16 1.45L24.1 7.9Q26 9.3 26 11.3V21.15Q26 25 22.2 25H17.25Q16 25 16 23.55V20C16 15.55 10 15.55 10 20V23.55Q10 25 8.75 25H3.8Q0 25 0 21.15Z';
for (const filled of [true, false]) {
  const attr = filled ? 'fill="currentColor" transform="translate(0 .5)"'
    : 'fill="none" stroke="currentColor" stroke-width="2.55" stroke-linejoin="round" transform="translate(1.15 1.6) scale(.912)"';
  glyphs.set(filled ? 'mobile-home-fill' : 'mobile-home',
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 26 26"><path d="' + home + '" ' + attr + '/></svg>');
}
// During a route transition Flutter draws the selected symbols in place of
// UITabBar. Keep the original silhouettes and cut the eyes through the fill.
const frame = glyphs.get('asta').match(/<path\b[^>]*\sd="([^"]+)"/m)?.[1];
if (!frame) throw Error('Missing Asta frame path');
const eyes = [84, 116].map(x => `M${x - 7} 85a7 7 0 0 1 14 0v22a7 7 0 0 1-14 0Z`).join(' ');
glyphs.set('mobile-asta-fill',
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="6 2 188 188">' +
  `<path d="${frame} ${eyes}" fill="currentColor" fill-rule="evenodd"/>` +
  `<path d="${frame}" fill="none" stroke="currentColor" stroke-width="15.5" stroke-linejoin="round"/>` +
  '</svg>');
glyphs.set('mobile-layout-grid-fill',
  glyphs.get('layout-grid').replace('fill="none"', 'fill="currentColor"'));
const lines = [
  '// Generated from static/icons, static/astrion-avatar.svg and static/src/utils/icons.ts.',
  '// Run node mobile/tool/sync_web_icons.mjs to refresh. Do not edit directly.',
  '// dart format off',
];
for (const [key, rows] of [
  ['webToolIcons', tools('TOOL_ICON_MAP')],
  ['webCategoryIcons', tools('TOOL_CATEGORY_ICON_MAP')],
  ['webGlyphs', glyphs],
]) {
  lines.push('const ' + key + ' = <String, String>{');
  for (const [name, value] of rows) {
    const text = value.trim().replace(/\s*\n\s*/g, ' ');
    if (text.includes("'''")) throw Error('Unexpected quote in ' + name);
    lines.push("  '" + name + "': r'''" + text + "''',");
  }
  lines.push('};', '');
}
const result = lines.join('\n');
const out = new URL('../lib/ui/web_glyphs.g.dart', import.meta.url);
if (process.argv.includes('--check')) {
  if (readFileSync(out, 'utf8') !== result) throw Error('Run sync_web_icons.mjs');
} else {
  writeFileSync(out, result);
}
// UIImage uses compiled template assets. Reuse WebIcon's exact paths for
// native menu rows and buttons without parsing SVG on the touch-down path.
const native = [
  'align-left', 'camera', 'chat-bubble', 'clock', 'copy', 'ellipsis', 'file',
  'folder', 'globe', 'keyboard', 'layout-grid', 'pencil', 'pin', 'plus', 'refresh-cw',
  'search', 'settings', 'site-controls', 'square-arrow-out-up-right',
  'square-pen', 'terminal', 'trash', 'volume-on', 'asta', 'mobile-home', 'mobile-home-fill',
];
for (const name of native) {
  const dir = new URL('../ios/Runner/Assets.xcassets/web-' + name + '.imageset/', import.meta.url);
  if (!process.argv.includes('--check')) mkdirSync(dir, { recursive: true });
  const contents = {
    images: [{ filename: 'icon.svg', idiom: 'universal' }],
    info: { author: 'xcode', version: 1 },
    properties: { 'preserves-vector-representation': true, 'template-rendering-intent': 'template' },
  };
  const svg = glyphs.get(name).replaceAll('currentColor', '#000000');
  for (const [file, data] of [['Contents.json', JSON.stringify(contents, null, 2) + '\n'], ['icon.svg', svg]]) {
    const path = new URL(file, dir);
    if (process.argv.includes('--check')) {
      if (readFileSync(path, 'utf8') !== data) throw Error('Outdated iOS glyph ' + name);
    } else {
      writeFileSync(path, data);
    }
  }
}
console.log(glyphs.size + ' bundled SVGs, including provider icons and ' + native.length + ' UIKit templates');
