import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { tmpdir } from 'node:os';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import check from '../../desktop-electron/scripts/check_mac_permissions.cjs';

const require = createRequire(new URL('../../desktop-electron/package.json', import.meta.url));
const config = require('js-yaml').load(readFileSync('desktop-electron/electron-builder.yml', 'utf8'));
test('release builder uses the audio entitlement and checks the signed product', () => {
  assert.equal(config.mac.entitlements, 'build/entitlements.mac.plist');
  assert.notEqual(config.mac.hardenedRuntime, false);
  assert.equal(require(config.afterSign), check);
  for (const file of ['speech.node', 'permission-panel']) {
    assert.ok(config.extraResources.some(entry => entry.to === file && entry.from === `.cache/${file}`));
  }
});

// A disposable Mach-O fixture. No signing identity, TCC access, or application launch.
test('the packaged permission check rejects missing audio input and accepts a signed positive fixture',
  { skip: process.platform !== 'darwin' }, t => {
    const appOutDir = mkdtempSync(path.join(tmpdir(), 'astrion-usage-check-'));
    t.after(() => rmSync(appOutDir, { recursive: true, force: true }));
    const context = { appOutDir, electronPlatformName: 'darwin', packager: {
      appInfo: { productFilename: 'Fixture' }, platformSpecificBuildOptions: {}
    } };
    const app = path.join(appOutDir, 'Fixture.app');
    const contents = path.join(app, 'Contents');
    mkdirSync(path.join(contents, 'MacOS'), { recursive: true });
    mkdirSync(path.join(contents, 'Resources'));
    const executable = path.join(contents, 'MacOS/Fixture');
    execFileSync('/usr/bin/clang', ['-x', 'c', '-', '-o', executable], { input: 'int main(void) { return 0; }' });
    copyFileSync(executable, path.join(contents, 'Resources/permission-panel'));
    writeFileSync(path.join(contents, 'Resources/speech.node'), 'fixture');
    const plist = path.join(contents, 'Info.plist');
    writeFileSync(plist, JSON.stringify({ CFBundleExecutable: 'Fixture', CFBundleIdentifier: 'test.astrion.fixture',
      CFBundlePackageType: 'APPL', NSSpeechRecognitionUsageDescription: 'Dictation', NSMicrophoneUsageDescription: 'Mic' }));
    execFileSync('/usr/bin/plutil', ['-convert', 'xml1', plist]);
    for (const [file, expected] of [['node_modules/app-builder-lib/templates/entitlements.mac.plist', false],
      [config.mac.entitlements, true]]) {
      execFileSync('/usr/bin/codesign', ['--force', '--options', 'runtime', '--sign', '-', '--timestamp=none',
        '--entitlements', path.resolve('desktop-electron', file), app], { stdio: 'pipe' });
      if (expected) check(context);
      else assert.throws(() => check(context), /Missing audio-input/);
    }
    context.packager.platformSpecificBuildOptions.identity = null;
    check({ ...context, appOutDir: 'not-signed-yet' });
  });
