import { app } from 'electron';
import { createRequire } from 'node:module';
import { previewEnvironment, previewName } from './computer-use/preview-profile.js';

// Import before lifecycle.js. Quick Chat discovery and run-data settings both
// capture paths during module evaluation, before the single-instance lock.
export const isComputerPreview =
  process.platform === 'darwin' &&
  app.isPackaged &&
  createRequire(import.meta.url)('../package.json').astrionComputerPreview === true;
export const desktopName = isComputerPreview ? previewName : 'Astrion';
if (isComputerPreview) {
  Object.assign(process.env, previewEnvironment(process.env.ASTRION_COMPUTER_PREVIEW_ROOT));
  delete process.env.ASTRION_RUST_EXPERIMENT;
}
