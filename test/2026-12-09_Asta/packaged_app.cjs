const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { createHash } = require('node:crypto');
const { execFileSync } = require('node:child_process');
const { createRequire } = require('node:module');
const repository = path.resolve(__dirname, '../..');
const desktopRequire = createRequire(path.join(repository, 'desktop-electron/package.json'));
const asar = desktopRequire('@electron/asar');
const app = process.env.ASTRION_TEST_APP || path.join(repository, 'desktop-electron/dist/asta-dream-test-revised/mac-arm64/Astrion.app');
const resources = path.join(app, 'Contents/Resources');
const runtime = path.join(resources, 'runtime/rust');
const binary = path.join(runtime, 'astrion-headless');
const digest = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const sourceBinary = path.join(repository, 'desktop-electron/.cache/asta-dream-cargo-target/release/astrion-headless');
// macOS signing changes the Mach-O signature bytes. Compare unsigned temporary
// copies, while retaining strict verification of the shipped app below.
const temporary = fs.mkdtempSync(path.join(repository, 'cache/asta-app-verify-'));
function unsignedDigest(file, name) {
  const copy = path.join(temporary, name);
  fs.copyFileSync(file, copy);
  execFileSync('/usr/bin/codesign', ['--remove-signature', copy]);
  const bytes = fs.readFileSync(copy);
  assert.equal(bytes.readUInt32LE(0), 0xfeedfacf, 'Expected a little-endian 64-bit Mach-O');
  let offset = 32;
  for (let i = 0; i < bytes.readUInt32LE(16); i++) {
    const command = bytes.readUInt32LE(offset), size = bytes.readUInt32LE(offset + 4);
    if (command === 0x19 && bytes.subarray(offset + 8, offset + 24).toString().replace(/\0.*$/, '') === '__LINKEDIT') {
      // codesign retains a larger virtual reservation after removing its blob.
      // Normalize only that reservation to the stripped segment's page count.
      const fileSize = bytes.readBigUInt64LE(offset + 48);
      bytes.writeBigUInt64LE((fileSize + 16383n) / 16384n * 16384n, offset + 32);
    }
    offset += size;
  }
  return createHash('sha256').update(bytes).digest('hex');
}
assert.equal(digest(path.join(repository, 'desktop-electron/.cache/rust-app/build/runtime/astrion-headless')), digest(sourceBinary));
assert.equal(unsignedDigest(binary, 'packaged'), unsignedDigest(sourceBinary, 'source'));
fs.rmSync(temporary, { recursive: true });
const archive = path.join(resources, 'app.asar');
const metadata = JSON.parse(asar.extractFile(archive, 'package.json'));
assert.ok(metadata.astrionBuildId && metadata.astrionBuildId !== 'legacy');
assert.equal(metadata.version, JSON.parse(fs.readFileSync(path.join(repository, 'desktop-electron/package.json'))).version);
for (const file of ['src/asta-notifications.js', 'src/window.js', 'src/browser/policy.js', 'src/views/manager.js', 'src/lifecycle.js']) {
  assert.deepEqual(asar.extractFile(archive, file), fs.readFileSync(path.join(repository, 'desktop-electron', file)), file);
}
function files(root, prefix = '') {
  return fs.readdirSync(path.join(root, prefix), { withFileTypes: true }).flatMap(entry => {
    const item = path.join(prefix, entry.name);
    return entry.isDirectory() ? files(root, item) : [item];
  }).sort();
}
const sourceStatic = path.join(repository, 'static/dist');
const packagedStatic = path.join(runtime, 'static/dist');
const sourceFiles = files(sourceStatic), packagedFiles = files(packagedStatic);
assert.deepEqual(packagedFiles, sourceFiles, 'Packaged frontend must match the clean build without stale chunks');
for (const file of sourceFiles) assert.equal(digest(path.join(packagedStatic, file)), digest(path.join(sourceStatic, file)), file);
assert.deepEqual(fs.readdirSync(path.join(resources, 'runtime')), ['rust']);
for (const name of ['quick-entry-listener', 'quick-entry-capture']) fs.accessSync(path.join(resources, name), fs.constants.X_OK);
const architecture = execFileSync('/usr/bin/file', [path.join(app, 'Contents/MacOS/Astrion'), binary], { encoding: 'utf8' });
assert.match(architecture, /arm64/);
const version = execFileSync('/usr/libexec/PlistBuddy', ['-c', 'Print :CFBundleShortVersionString', path.join(app, 'Contents/Info.plist')], { encoding: 'utf8' }).trim();
assert.equal(version, metadata.version);
execFileSync('/usr/bin/codesign', ['--verify', '--deep', '--strict', '--verbose=2', app], { stdio: 'inherit' });
const result = { app: path.relative(repository, app), version, buildId: metadata.astrionBuildId, architecture: architecture.trim(), binarySha256: digest(binary), frontendFiles: sourceFiles.length, allFrontendHashesMatch: true, productionShellSourcesMatch: true, signature: 'ad-hoc; codesign --verify --deep --strict passed', published: false };
fs.mkdirSync(path.join(repository, 'output/asta-dream-test'), { recursive: true });
fs.writeFileSync(path.join(repository, 'output/asta-dream-test/build-receipt.json'), JSON.stringify(result, null, 2));
console.log(JSON.stringify(result, null, 2));
