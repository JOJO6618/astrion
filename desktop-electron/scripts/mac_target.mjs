import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

// Electron and Apple's toolchains use different names for the same CPUs.
export function macTarget(arch = process.env.ASTRION_MAC_ARCH || process.arch) {
  if (arch !== 'arm64' && arch !== 'x64') throw Error(`Unsupported macOS architecture: ${arch}`);
  const cpu = arch === 'x64' ? 'x86_64' : 'arm64';
  const rustTarget = arch === 'x64' ? 'x86_64-apple-darwin' : 'aarch64-apple-darwin';
  // Never replace the development shell's native helpers with a cross build.
  const stage = arch === process.arch ? '.cache' : `.cache/mac-${arch}`;
  return { arch, cpu, rustTarget, stage, appDir: arch === 'x64' ? 'mac' : 'mac-arm64' };
}

export function verifyMacBinary(file, target) {
  execFileSync('/usr/bin/lipo', [file, '-verify_arch', target.cpu]);
}

// All three macOS packaging entry points consume the same extraResources list.
export function prepareMacPackage(root, target) {
  for (const file of [
    'quick-entry-capture',
    'quick-entry-listener',
    'notification-permission.node',
    'computer-use/host',
    'computer-use/display',
    'computer-use/CuaDriver.app/Contents/MacOS/cua-driver',
    'computer-use/CuaDriver.app/Contents/MacOS/cua-cursor-theme',
    'rust-app/build/runtime/astrion-headless'
  ]) {
    const binary = path.join(root, target.stage, file);
    fs.accessSync(binary, file.endsWith('.node') ? fs.constants.R_OK : fs.constants.X_OK);
    verifyMacBinary(binary, target);
  }
  verifyMacBinary(path.join(root, '.cache/speech.node'), target);
  verifyMacBinary(path.join(root, '.cache/permission-panel'), target);
  process.env.ASTRION_MAC_STAGE = target.stage;
}

// A local Electron distribution is typically single-architecture. Let the
// builder resolve its matching distribution when cross-compiling.
export function localElectronConfig(dist, target) {
  if (target.arch !== process.arch) return {};
  verifyMacBinary(path.join(dist, 'Electron.app/Contents/MacOS/Electron'), target);
  return { electronDist: dist };
}
