import fs from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { buildCuaDriver } from './cua_driver.mjs';
import { macTarget, verifyMacBinary } from './mac_target.mjs';

const desktop = fileURLToPath(new URL('../', import.meta.url));
const cache = path.join(desktop, '.cache');
const target = macTarget();
const destination = path.join(desktop, target.stage, 'computer-use');
// This archive provides the bundle and universal theme helper. Its original
// executable is verified, then replaced by a source build for the target CPU.
const packageName = 'cua-driver-rs-0.76.3-darwin-arm64.tar.gz';
const sha = (f) => createHash('sha256').update(fs.readFileSync(f)).digest('hex');
const run = (bin, ...args) => execFileSync(bin, args, { cwd: desktop, stdio: 'inherit' });
if (process.platform !== 'darwin') throw Error('Requires macOS');
fs.mkdirSync(destination, { recursive: true });
install();

function install() {
  const stage = fs.mkdtempSync(path.join(cache, 'computer-use-stage-'));
  const undo = [];
  const move = (from, to) => {
    fs.renameSync(from, to);
    undo.push(() => fs.renameSync(to, from));
  };
  let keepBackup = false;
  try {
    prepare(stage);
    // Keep the metadata, helper programs and driver on the same revision.
    for (const item of [
      'host',
      'display',
      'LICENSE',
      'THIRD_PARTY_NOTICES.md',
      'CuaDriver.app',
      'cua-build.json'
    ]) {
      const dest = path.join(destination, item);
      if (fs.existsSync(dest)) move(dest, path.join(stage, `previous-${item}`));
      move(path.join(stage, item), dest);
    }
  } catch (error) {
    for (const restore of undo.reverse()) {
      try {
        restore();
      } catch (rollback) {
        keepBackup = true;
        throw new AggregateError(
          [error, rollback],
          `Recover previous Computer Use files from ${stage}`
        );
      }
    }
    throw error;
  } finally {
    if (!keepBackup) fs.rmSync(stage, { recursive: true, force: true });
  }
}

function prepare(output) {
  const archive = path.resolve(process.env.ASTRION_CUA_ARCHIVE || path.join(cache, packageName));
  const download = !process.env.ASTRION_CUA_ARCHIVE && !fs.existsSync(archive);
  const input = download ? path.join(output, packageName) : archive;
  if (download)
    run(
      'curl',
      '-fLsS',
      '--retry',
      '3',
      '-o',
      input,
      `https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.76.3/${packageName}`
    );
  if (sha(input) !== 'b4b5601b61bf9320120c1c192c2bc32b453a60c3b9edc9280c9aacef7249211c')
    throw Error('Unexpected Cua archive');
  if (download) fs.renameSync(input, archive);
  const root = packageName.slice(0, -7);
  run(
    'tar',
    '-xzf',
    archive,
    '-C',
    output,
    '--strip-components',
    '1',
    ...['CuaDriver.app', 'LICENSE', 'THIRD_PARTY_NOTICES.md'].map((f) => `${root}/${f}`)
  );
  const entry = path.join(output, 'CuaDriver.app/Contents/MacOS/cua-driver');
  if (sha(entry) !== '7267c9a5bf2c5698dc9cbc30c1941e6e2b7272b175834c52c2b08ee4fe97021c')
    throw Error('Unexpected Cua binary');
  for (const file of ['LICENSE', 'THIRD_PARTY_NOTICES.md']) fs.accessSync(path.join(output, file));
  buildCuaDriver(output, target);
  const src = 'native/computer-use/';
  run(
    'clang',
    '-O2',
    '-arch',
    target.cpu,
    '-mmacosx-version-min=13.0',
    '-fobjc-arc',
    '-framework',
    'Cocoa',
    '-framework',
    'CoreGraphics',
    src + 'Display.m',
    '-o',
    path.join(output, 'display')
  );
  run(
    'swiftc',
    '-parse-as-library',
    '-O',
    '-target',
    `${target.cpu}-apple-macos13.0`,
    '-swift-version',
    '5',
    '-module-cache-path',
    path.join(cache, 'cu-modules'),
    ...[
      'Host',
      'Screen',
      'Script',
      'Drag',
      'Pointer',
      'Applications',
      'PermissionPanel',
      'SelfProtection'
    ].map((n) => src + n + '.swift'),
    '-o',
    path.join(output, 'host')
  );
  verifyMacBinary(path.join(output, 'host'), target);
  verifyMacBinary(path.join(output, 'display'), target);
}
