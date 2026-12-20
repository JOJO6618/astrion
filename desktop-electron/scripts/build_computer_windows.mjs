import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { prepareCuaSource, revision } from './cua_driver.mjs';

const cache = fileURLToPath(new URL('../.cache/', import.meta.url));
const archiveHash = '736550bb9a846580e5767a11ba3f1cb71890a08e944b3ea32346bbb2d10e6382';
const resources = {
  'cua-driver-uia.exe': '3bc80ac82e2d27fe4a37f99dc9589a34ab662200c06a0338fc03ce6beadf7eee',
  'cua-cursor-theme.exe': '2088391d462d33a37e76c169ad6a4806731f76b97d83108bc567d24e83ff714b',
  LICENSE: 'd0a32419a44fa38d5023d1431dfcbedd1457eb5e7b2e6c7c87ca064facb41b41',
  'THIRD_PARTY_NOTICES.md': '415d68c93ef8fdbcc935ae2e3c9a57d49e87143daf024fbb6cf95a6878ef3f23'
};
const digest = (file) => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
const run = (cmd, args, opts = {}) =>
  execFileSync(cmd, args, { stdio: 'inherit', windowsHide: true, ...opts });

function extractResources(stage) {
  const local = process.env.ASTRION_CUA_ARCHIVE;
  const archive = local ? path.resolve(local) : path.join(cache, 'cua-0.76.3-win-x64.zip');
  if (!local && !fs.existsSync(archive)) {
    const tmp = path.join(stage, 'release.zip');
    run('curl.exe', [
      '--fail',
      '--location',
      '--proto',
      '=https',
      '--retry',
      '2',
      '-H',
      'Accept: application/octet-stream',
      '-o',
      tmp,
      'https://api.github.com/repos/trycua/cua/releases/assets/883297311'
    ]);
    if (digest(tmp) !== archiveHash) throw Error('Unexpected Cua archive');
    fs.renameSync(tmp, archive);
  }
  if (digest(archive) !== archiveHash) throw Error('Unexpected Cua archive');
  // Keep the signed-off companions and notices. Never extract the stock executor.
  run(
    'powershell.exe',
    [
      '-NoProfile',
      '-NonInteractive',
      '-Command',
      `
    $ErrorActionPreference='Stop'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip=[IO.Compression.ZipFile]::OpenRead($env:CUA_ZIP)
    try {
      foreach ($name in $env:CUA_FILES.Split(',')) {
        $entry=$zip.GetEntry('cua-driver-rs-0.76.3-windows-x86_64/'+$name)
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,(Join-Path $env:CUA_STAGE $name))
      }
    } finally { $zip.Dispose() }`
    ],
    {
      env: {
        ...process.env,
        CUA_ZIP: archive,
        CUA_STAGE: stage,
        CUA_FILES: Object.keys(resources).join(',')
      }
    }
  );
}

export function verifyWindowsDriver(dir) {
  const metadata = JSON.parse(fs.readFileSync(path.join(dir, 'driver.json'), 'utf8'));
  if (metadata.revision !== revision || metadata.protocol !== 4 || !metadata.fingerprint)
    throw Error('Wrong Windows Cua revision');
  for (const [name, hash] of Object.entries({ ...resources, 'cua-driver.exe': metadata.sha256 })) {
    if (digest(path.join(dir, name)) !== hash) throw Error(`Unexpected Windows Cua file ${name}`);
  }
}

export function buildWindowsDriver() {
  if (process.platform !== 'win32' || process.arch !== 'x64') throw Error('Requires x64 Windows');
  const { tree, fingerprint } = prepareCuaSource(undefined, true);
  const target = path.join(cache, 'cua-target');
  run(
    'cargo',
    [
      'build',
      '--locked',
      '--release',
      '-p',
      'cua-driver',
      '--bin',
      'cua-driver',
      '--target',
      'x86_64-pc-windows-msvc',
      '--target-dir',
      target
    ],
    {
      cwd: path.join(tree, 'libs/cua-driver/rust'),
      env: { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS || '5' }
    }
  );
  const stage = fs.mkdtempSync(path.join(cache, 'windows-cua-'));
  try {
    extractResources(stage);
    const binary = path.join(stage, 'cua-driver.exe');
    fs.copyFileSync(path.join(target, 'x86_64-pc-windows-msvc/release/cua-driver.exe'), binary);
    fs.writeFileSync(
      path.join(stage, 'driver.json'),
      JSON.stringify({ revision, fingerprint, protocol: 4, sha256: digest(binary) })
    );
    verifyWindowsDriver(stage);
    const dir = path.join(cache, 'computer-use');
    fs.mkdirSync(dir, { recursive: true });
    for (const name of fs.readdirSync(stage))
      fs.copyFileSync(path.join(stage, name), path.join(dir, name));
    verifyWindowsDriver(dir);
  } finally {
    fs.rmSync(stage, { recursive: true, force: true });
  }
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url))
  buildWindowsDriver();
