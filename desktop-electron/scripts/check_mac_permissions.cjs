const { execFileSync } = require('node:child_process');
const { accessSync, constants } = require('node:fs');
const path = require('node:path');

// Check the actual signed bundle. Info.plist usage strings alone cannot grant audio input.
module.exports = function checkMacPermissions({ electronPlatformName, appOutDir, packager }) {
  if (electronPlatformName !== 'darwin') return;
  // Local development builds explicitly sign later, outside electron-builder.
  if (packager.platformSpecificBuildOptions.identity === null) return;
  const contents = path.join(appOutDir, `${packager.appInfo.productFilename}.app`, 'Contents');
  const signed = execFileSync('/usr/bin/codesign', ['-d', '--entitlements', '-', '--xml', path.dirname(contents)], {
    stdio: ['ignore', 'pipe', 'pipe']
  });
  if (!signed.length) throw new Error('Cannot read signed macOS entitlements');
  const plist = (source, input) => JSON.parse(execFileSync('/usr/bin/plutil', ['-convert', 'json', '-o', '-', source], {
    input, encoding: 'utf8'
  }));
  if (plist('-', signed)['com.apple.security.device.audio-input'] !== true) {
    throw new Error('Missing audio-input entitlement in signed macOS app');
  }
  const info = plist(path.join(contents, 'Info.plist'));
  for (const key of ['NSMicrophoneUsageDescription', 'NSSpeechRecognitionUsageDescription']) {
    if (!info[key]?.trim()) throw new Error(`Missing ${key}`);
  }
  accessSync(path.join(contents, 'Resources/permission-panel'), constants.X_OK);
  accessSync(path.join(contents, 'Resources/speech.node'), constants.R_OK);
};
