// Validate a local signed preview against this checkout. Never launch Electron,
// the screen helper or an input action. The only RPC is driver initialization.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { macTarget, verifyMacBinary } from '../../desktop-electron/scripts/mac_target.mjs';
import {
  previewBundle,
  previewName
} from '../../desktop-electron/src/computer-use/preview-profile.js';

const [arch, app] = process.argv.slice(2);
if (!arch || !app) throw Error('Usage: node verify_preview.mjs <x64|arm64> <preview.app>');
const target = macTarget(arch);
const repo = fileURLToPath(new URL('../../', import.meta.url));
const desktop = join(repo, 'desktop-electron');
const require = createRequire(join(desktop, 'package.json'));
const asar = require('@electron/asar');
const contents = resolve(app, 'Contents');
const resources = join(contents, 'Resources');
const runtime = join(resources, 'runtime/rust');
const native = join(resources, 'computer-use');
const bundle = join(native, 'CuaDriver.app');
const entry = join(bundle, 'Contents/MacOS/cua-driver');
const archive = join(resources, 'app.asar');
const pkg = JSON.parse(asar.extractFile(archive, 'package.json'));
assert.equal(pkg.astrionComputerPreview, true);
assert.ok(pkg.astrionBuildId);
assert.equal(JSON.parse(readFileSync(join(native, 'cua-build.json'))).arch, arch);
execFileSync('/usr/bin/codesign', [
  '--verify',
  '--strict',
  '--deep',
  `-R=identifier "${previewBundle}" and anchor apple generic`,
  app
]);
execFileSync('/usr/bin/codesign', ['--verify', '--strict', '--deep', bundle]);
const binaries = [
  join(contents, 'MacOS', previewName),
  join(contents, 'Frameworks/Electron Framework.framework/Electron Framework'),
  join(runtime, 'astrion-headless'),
  join(resources, 'quick-entry-listener'),
  join(resources, 'quick-entry-capture'),
  join(resources, 'notification-permission.node'),
  join(resources, 'speech.node'),
  join(native, 'host'),
  join(native, 'display'),
  entry,
  join(bundle, 'Contents/MacOS/cua-cursor-theme')
];
for (const binary of binaries) verifyMacBinary(binary, target);

function compareTree(root, copy) {
  let count = 0;
  for (const item of readdirSync(root, { recursive: true, withFileTypes: true })) {
    if (!item.isFile() || item.name === '.DS_Store') continue;
    const file = join(item.parentPath, item.name);
    const relative = file.slice(root.length + 1);
    assert.ok(readFileSync(file).equals(copy(relative)), relative);
    count++;
  }
  assert.ok(count > 0);
  return count;
}
const sources = compareTree(join(desktop, 'src'), (name) =>
  asar.extractFile(archive, `src/${name}`)
);
const assets = compareTree(join(repo, 'static/dist'), (name) =>
  readFileSync(join(runtime, 'static/dist', name))
);
const skill = 'agentskills/computer-use/SKILL.md';
assert.ok(readFileSync(join(repo, skill)).equals(readFileSync(join(runtime, skill))));

const home = mkdtempSync(join(tmpdir(), 'cu-verify-'));
try {
  const start = Date.now();
  const reply = execFileSync(entry, ['mcp', '--direct', '--embedded'], {
    cwd: home,
    env: {
      HOME: home,
      TMPDIR: home,
      PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
      LANG: 'en_US.UTF-8',
      CUA_DRIVER_RS_TELEMETRY_ENABLED: 'false',
      CUA_TELEMETRY: '0',
      DO_NOT_TRACK: '1',
      CUA_DRIVER_EMBEDDED: '1'
    },
    input:
      JSON.stringify({
        jsonrpc: '2.0',
        id: 1,
        method: 'initialize',
        params: {
          protocolVersion: '2025-03-26',
          capabilities: {},
          clientInfo: { name: 'Astrion', version: '1' }
        }
      }) + '\n',
    timeout: 15000,
    encoding: 'utf8'
  });
  const { version, astrionClick, astrionMenuFocus, astrionMacInput } = JSON.parse(reply).result.serverInfo;
  assert.deepEqual([version, astrionClick, astrionMenuFocus, astrionMacInput], ['0.76.3', 1, 1, 1]);
  console.log(
    JSON.stringify({
      arch,
      buildId: pkg.astrionBuildId,
      binaries: binaries.length,
      sources,
      assets,
      version,
      astrionClick,
      astrionMenuFocus,
      astrionMacInput,
      initializeMs: Date.now() - start
    })
  );
} finally {
  rmSync(home, { recursive: true, force: true });
}
