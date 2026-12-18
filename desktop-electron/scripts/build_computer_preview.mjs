// Signed, local-only macOS Computer Use package. Run build:quick-native and
// prepare-rust-backend first. No release, installer, or production output paths.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { previewBundle, previewName } from '../src/computer-use/preview-profile.js';
import { signLocalMacApp } from './local_mac_sign.mjs';

const identity = process.env.ASTRION_COMPUTER_SIGN_IDENTITY?.trim();
if (process.platform !== 'darwin' || process.arch !== 'arm64')
  throw Error('Requires an Apple Silicon Mac');
if (!/^[a-fA-F0-9]{40}$/.test(identity ?? ''))
  throw Error('Set ASTRION_COMPUTER_SIGN_IDENTITY to a local code signing certificate SHA-1');
const root = fileURLToPath(new URL('../', import.meta.url));
const require = createRequire(import.meta.url);
const buildId = require('../build/build-id.cjs');
const electronDist = path.dirname(require.resolve('electron/package.json')) + '/dist';
for (const file of [
  'quick-entry-capture',
  'quick-entry-listener',
  'computer-use/host',
  'computer-use/display',
  'rust-app/build/runtime/astrion-headless'
]) {
  fs.accessSync(path.join(root, '.cache', file), fs.constants.X_OK);
}
process.env.CSC_IDENTITY_AUTO_DISCOVERY = 'false';
const { Arch, Platform, build } = require('electron-builder');
const output = fs.mkdtempSync(path.join(root, 'dist-test-computer-'));
await build({
  projectDir: root,
  targets: Platform.MAC.createTarget('dir', Arch.arm64),
  publish: 'never',
  config: {
    appId: previewBundle,
    productName: previewName,
    electronDist,
    npmRebuild: false,
    forceCodeSigning: false,
    directories: { output },
    // Only the macOS bundle gets the preview name. Electron derives its shared
    // userData directory and singleton lock from the original package metadata.
    extraMetadata: {
      astrionBuildId: buildId,
      astrionComputerPreview: true
    },
    mac: { identity: null, notarize: false }
  }
});
const app = path.join(output, 'mac-arm64', `${previewName}.app`);
const plist = path.join(app, 'Contents/Info.plist');
const read = (key) =>
  execFileSync('/usr/libexec/PlistBuddy', ['-c', `Print :${key}`, plist], {
    encoding: 'utf8'
  }).trim();
if (
  read('CFBundleIdentifier') !== previewBundle ||
  read('CFBundleExecutable') !== previewName ||
  read('CFBundleDisplayName') !== previewName
)
  throw Error('Wrong preview identity');
await signLocalMacApp(app, identity);
execFileSync('/usr/bin/codesign', [
  '--verify',
  '--strict',
  `-R=identifier "${previewBundle}" and anchor apple generic`,
  app
]);
console.info(
  JSON.stringify({ app: path.relative(process.cwd(), app), buildId, bundle: previewBundle })
);
