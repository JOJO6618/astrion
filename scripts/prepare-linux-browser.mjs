// The unprivileged download step never installs or executes Chrome. The root
// installer independently verifies its private copy against the same manifest.
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream, createWriteStream } from 'node:fs';
import { lstat, mkdir, readFile, rename, rm } from 'node:fs/promises';
import { homedir } from 'node:os';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';

const manifest = JSON.parse(await readFile(new URL('./chrome-linux.json', import.meta.url)));
async function verified(file) {
  const stat = await lstat(file).catch(() => null);
  if (!stat?.isFile() || stat.size > 512 * 1024 * 1024) return false;
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex') === manifest.sha256;
}

async function prepare() {
  if (process.getuid?.() === 0) throw new Error('Run the Chrome download as the Host user.');
  if (process.env.ASTRION_CHROME_SOURCE) {
    const archive = path.resolve(process.env.ASTRION_CHROME_SOURCE);
    if (!(await verified(archive)))
      throw new Error('Invalid ASTRION_CHROME_SOURCE ZIP or checksum.');
    return archive;
  }
  const dir = path.join(homedir(), '.cache', 'astrion', 'chrome');
  await mkdir(dir, { recursive: true, mode: 0o700 });
  const archive = path.join(dir, `chrome-linux64-${manifest.version}.zip`);
  if (await verified(archive)) return archive;
  const source = new URL(process.env.ASTRION_CHROME_URL || manifest.url);
  if (source.protocol !== 'https:') throw new Error('Chrome downloads require HTTPS.');
  const temp = archive + '.' + randomUUID();
  try {
    console.error(`Downloading Chrome for Testing ${manifest.version}…`);
    const res = await fetch(source, { signal: AbortSignal.timeout(900000) });
    if (!res.ok || !res.body || !res.url.startsWith('https:'))
      throw new Error(`Download failed (${res.status})`);
    let size = 0;
    await pipeline(
      res.body,
      async function* (chunks) {
        for await (const chunk of chunks) {
          size += chunk.length;
          if (size > 512 * 1024 * 1024) throw new Error('Chrome archive too large.');
          yield chunk;
        }
      },
      createWriteStream(temp, { flags: 'wx', mode: 0o600 })
    );
    if (!(await verified(temp))) throw new Error('Chrome ZIP checksum mismatch.');
    await rename(temp, archive);
    return archive;
  } finally {
    await rm(temp, { force: true });
  }
}
try {
  console.log(await prepare());
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
