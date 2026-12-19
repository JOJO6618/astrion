import { execFileSync } from 'node:child_process';
import { mkdirSync, existsSync, copyFileSync } from 'node:fs';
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
  execFileSync(cargo, ['build', '--locked', '--release', '--manifest-path', path.join(desktop, 'native/windows-helper/Cargo.toml'), '--target-dir', target], { stdio: 'inherit', windowsHide: true });
  copyFileSync(path.join(target, 'release/astrion-windows-helper.exe'), path.join(desktop, '.cache/astrion-windows-helper.exe'));
} else {
  throw new Error(`Desktop native build is unsupported on ${process.platform}; Windows artifacts must be built on Windows.`);
}
