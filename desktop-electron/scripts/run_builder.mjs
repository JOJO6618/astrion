import { execFileSync } from 'node:child_process';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { macTarget, prepareMacPackage } from './mac_target.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(import.meta.url);
const buildId = require('../build/build-id.cjs');
const target = macTarget();
const args = process.argv.slice(2).filter(arg => arg !== `--${target.arch}`);
if (args.some(arg => /^--(arm64|x64|ia32|armv7l|universal|arch)(=|$)/.test(arg))) {
  throw new Error('Select the macOS architecture with ASTRION_MAC_ARCH before preparing native files.');
}
prepareMacPackage(root, target);
// electron-builder 不会展开 extraMetadata 中的环境变量，必须用 CLI 配置项写入真实编号；
// 否则包内 astrionBuildId 会落成字面量 ${env.ASTRION_BUILD_ID}（0.10.9 及以前的问题）。
execFileSync(
  process.execPath,
  [
    path.join(root, 'node_modules/electron-builder/cli.js'),
    `-c.extraMetadata.astrionBuildId=${buildId}`,
    `--${target.arch}`,
    ...args,
  ],
  {
    cwd: root,
    env: { ...process.env, ASTRION_BUILD_ID: buildId },
    stdio: 'inherit',
    windowsHide: true,
  }
);
