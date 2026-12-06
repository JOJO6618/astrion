import assert from 'node:assert/strict';
import test from 'node:test';
import { chromiumDownloadPath } from '../../desktop-electron/src/browser/downloadDestination.js';

test('Windows canonical drive paths are passed to Chromium without the device prefix', () => {
  assert.equal(chromiumDownloadPath(String.raw`\\?\E:\astrion\项目\downloads`), String.raw`E:\astrion\项目\downloads`);
  assert.equal(chromiumDownloadPath(String.raw`\\?\UNC\server\share\downloads`), String.raw`\\server\share\downloads`);
});

test('ordinary paths and unrelated device namespaces retain their meaning', () => {
  for (const path of ['/Users/test/downloads', String.raw`E:\astrion\downloads`, String.raw`\\server\share`, String.raw`\\?\Volume{123}\downloads`]) {
    assert.equal(chromiumDownloadPath(path), path);
  }
});
