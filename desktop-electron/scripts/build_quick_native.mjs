import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, existsSync, copyFileSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildSpeech } from './build_speech.mjs';
import { macTarget } from './mac_target.mjs';
const desktop = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
if (process.platform === 'darwin') {
  const target = macTarget();
  const stage = path.join(desktop, target.stage);
  buildSpeech();
  mkdirSync(stage, { recursive: true });
  // Like speech.node, the permission panel is shared by both macOS packages.
  const panel = path.join(desktop, '.cache/permission-panel');
  const slices = ['arm64', 'x86_64'].map(arch => {
    const output = `${panel}-${arch}`;
    execFileSync('/usr/bin/swiftc', ['-parse-as-library', '-target', `${arch}-apple-macosx12.0`,
      '-module-cache-path', path.join(desktop, '.cache/speech-modules'),
      path.join(desktop, 'native/PermissionPanel.swift'), '-o', output], { stdio: 'inherit' });
    return output;
  });
  execFileSync('/usr/bin/lipo', ['-create', ...slices, '-output', panel], { stdio: 'inherit' });
  const nodeHeaders = path.resolve(path.dirname(process.execPath), '../include/node');
  execFileSync('/usr/bin/clang', [
    '-arch', target.cpu,
    '-bundle', '-undefined', 'dynamic_lookup', '-fobjc-arc', '-mmacosx-version-min=12.0',
    '-I', nodeHeaders, '-framework', 'Foundation', '-framework', 'UserNotifications',
    path.join(desktop, 'native/notification-permission.m'),
    '-o', path.join(stage, 'notification-permission.node')
  ], { stdio: 'inherit' });
  const swiftTarget = ['-target', `${target.cpu}-apple-macosx14.0`];
  execFileSync('/usr/bin/swiftc', [
    ...swiftTarget, path.join(desktop, 'native/quick-entry.swift'), '-o', path.join(stage, 'quick-entry-listener')
  ], { stdio: 'inherit' });
  execFileSync('/usr/bin/swiftc', [
    ...swiftTarget, '-parse-as-library', path.join(desktop, 'native/quick-capture.swift'),
    path.join(desktop, 'native/window-discovery-policy.swift'), '-o', path.join(stage, 'quick-entry-capture')
  ], { stdio: 'inherit' });
} else if (process.platform === 'win32') {
  const installedCargo = path.join(process.env.USERPROFILE || '', '.cargo/bin/cargo.exe');
  const cargo = existsSync(installedCargo) ? installedCargo : 'cargo';
  const target = path.join(desktop, '.cache/windows-native-target');
  const { buildWindowsDriver } = await import('./build_computer_windows.mjs');
  buildWindowsDriver();
  const digest = (file) => createHash('sha256').update(readFileSync(path.join(desktop, '.cache/computer-use', file))).digest('hex');
  const env = {
    ...process.env,
    ASTRION_ADMIN_DRIVER_SHA256: digest('cua-driver.exe'),
    ASTRION_ADMIN_UIA_SHA256: digest('cua-driver-uia.exe')
  };
  execFileSync(cargo, ['build', '--locked', '--release', '--manifest-path', path.join(desktop, 'native/windows-helper/Cargo.toml'), '--target-dir', target], { env, stdio: 'inherit', windowsHide: true });
  copyFileSync(path.join(target, 'release/astrion-windows-helper.exe'), path.join(desktop, '.cache/astrion-windows-helper.exe'));
} else {
  throw new Error(`Desktop native build is unsupported on ${process.platform}; Windows artifacts must be built on Windows.`);
}
