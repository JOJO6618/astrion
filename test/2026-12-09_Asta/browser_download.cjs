const test = require('node:test');
const assert = require('node:assert/strict');
const { compile } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

test('readonly AI downloads cancel before any filesystem or profile mutation', () => {
  let writes = 0;
  const forbidden = () => { writes++; throw new Error('readonly download attempted a filesystem action'); };
  const { BrowserFeatures } = compile('desktop-electron/src/browser/features.js', {
    'node:fs': { mkdirSync: forbidden, openSync: forbidden, closeSync: forbidden, promises: { rm: forbidden } },
    'node:path': require('node:path'), 'node:crypto': require('node:crypto'),
    electron: { app: { getPath: forbidden }, shell: {}, webContents: {} },
    './policy.js': { safeFilename: forbidden }, './ai/driver.js': { TabDriver: {} },
    './downloadDestination.js': { chromiumDownloadPath: forbidden, createStagedDownload: forbidden, publishStagedDownload: forbidden }
  });
  for (const field of ['aiDownload', 'openingDownload']) {
    for (const remote of [false, true]) {
      const profile = { data: { downloads: [] } };
      const call = { denied: true, until: Date.now() + 60000 };
      const tab = { profile, remote, [field]: call };
      let cancels = 0;
      BrowserFeatures.prototype.download.call({ profile, manager: { byContents: () => tab }, items: new Map() }, { cancel: () => cancels++, setSavePath: forbidden }, {});
      assert.equal(cancels, 1); assert.equal(call.deniedCount, 1);
      assert.equal(profile.data.downloads.length, 0);
    }
  }
  assert.equal(writes, 0);
});
