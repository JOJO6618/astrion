// Build the old half of this upgrade test only in a separate Windows 0.9.3 checkout.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
if (process.platform !== 'win32' || !process.env.ASTRION_LEGACY_CHECKOUT) {
  throw new Error('Use Windows and point ASTRION_LEGACY_CHECKOUT at a separate e8493697 checkout');
}
const checkout = fs.realpathSync(process.env.ASTRION_LEGACY_CHECKOUT);
const desktop = path.join(checkout, 'desktop');
const source = path.join(desktop, 'src-tauri');
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'));
const old = read(path.join(source, 'tauri.conf.json'));
const identity = read(path.join(root, 'desktop-electron/legacy-updater/updater.json'));
const revision = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: checkout, encoding: 'utf8' }).trim();
if (!revision.startsWith('e8493697') || old.version !== '0.9.3' || old.identifier !== identity.identifier ||
    old.plugins.updater.pubkey !== identity.plugins.updater.pubkey) {
  throw new Error('Unexpected legacy revision or update identity');
}
const output = path.join(root, 'output/windows-electron/cross-shell');
fs.mkdirSync(output, { recursive: true });
const temp = fs.mkdtempSync(path.join(output, 'legacy-build-'));
const target = path.join(temp, 'target');
const config = read(path.join(here, 'tauri-test.json'));
config.bundle.windows.nsis.installerHooks = path.join(here, 'legacy-test-hooks.nsh');
const configPath = path.join(temp, 'tauri-test.json');
fs.writeFileSync(configPath, JSON.stringify(config));
const env = { ...process.env, CARGO_TARGET_DIR: target, CARGO_NET_OFFLINE: 'true', CARGO_BUILD_JOBS: '2',
  TEMP: temp, TMP: temp, PATH: path.join(process.env.USERPROFILE, '.cargo/bin') + path.delimiter + process.env.PATH };
delete env.TAURI_SIGNING_PRIVATE_KEY;
delete env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD;
const cli = path.join(desktop, 'node_modules/@tauri-apps/cli/tauri.js');
execFileSync(process.execPath, [cli, 'build', '--config', configPath, '--bundles', 'nsis', '--ci', '--no-sign'],
  { cwd: desktop, env, stdio: 'inherit', windowsHide: true, timeout: 1800000 });
const installer = path.join(target, 'release/bundle/nsis/Astrion CrossShell Test_0.9.3_x64-setup.exe');
fs.copyFileSync(installer, path.join(output, 'legacy-0.9.3-setup.exe'));
console.log('Isolated legacy Tauri test installer built.');
