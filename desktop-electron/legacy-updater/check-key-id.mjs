// Tauri wraps a textual Minisign document in base64. Compare the key IDs in
// the binary records, not the leading comment. This is not signature verification.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

function keyId(wrapped, length) {
  const lines = Buffer.from(wrapped.trim(), 'base64').toString('utf8').split(/\r?\n/);
  if (!lines[0].startsWith('untrusted comment:') || !lines[1]) {
    throw new Error('Expected a Tauri-wrapped Minisign document');
  }
  const record = Buffer.from(lines[1].trim(), 'base64');
  if (record.length !== length || !['Ed', 'ED'].includes(record.toString('ascii', 0, 2))) {
    throw new Error('Invalid Minisign record');
  }
  return record.subarray(2, 10);
}

export function assertMatchingKeyId(signature, publicKey) {
  if (!keyId(signature, 74).equals(keyId(publicKey, 42))) {
    throw new Error('Updater signing key does not match the original client');
  }
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  if (process.argv.length !== 3) throw new Error('Usage: node check-key-id.mjs <installer.sig>');
  const config = JSON.parse(readFileSync(new URL('./updater.json', import.meta.url), 'utf8'));
  assertMatchingKeyId(readFileSync(process.argv[2], 'utf8'), config.plugins.updater.pubkey);
  console.log('Signing key ID matches the legacy Windows client.');
}
