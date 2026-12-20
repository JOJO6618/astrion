// The release archive supplies the app bundle, resources and notices. Build
// the executable from the matching immutable source plus the reviewed changes.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { macTarget, verifyMacBinary } from './mac_target.mjs';

const desktop = fileURLToPath(new URL('../', import.meta.url));
const repo = path.resolve(desktop, '..');
const cache = path.join(desktop, '.cache');
const changes = path.join(desktop, 'native/computer-use/cua');
export const revision = 'c41cbc0c629bcf7eafea959a6ed4919b9717eecf';
const upstream = '4fb50590a2cd34f65cf8e7612b5f7ad72398b89a01a988a8fde8a643f79c04fb';
const inputs = [
  'libs/cua-driver/rust',
  'libs/cua/Cargo.toml',
  'libs/cua/skills',
  ...['cua-agent-setup', 'cua-home', 'cua-proto', 'cua-telemetry'].map(
    (p) => `libs/cua/crates/${p}`
  ),
  'libs/cua/crates/cua-teleport/src/ux/targets.json',
  'libs/images/sandbox-images.json'
];
const modules = {
  'astrion_click.rs': 'cua-driver-core/src/astrion_click.rs',
  'astrion_focus.rs': 'cua-driver-core/src/astrion_focus.rs',
  'dedicated.rs': 'platform-macos/src/key_focus_guard/dedicated.rs'
};
const hash = (bytes) => createHash('sha256').update(bytes).digest('hex');

// Hash the same bytes we copy. Reject links, special files and unpinned
// contents before running cargo or any build script from the source tree.
function copyInputs(root, dest) {
  const files = [];
  function collect(name) {
    const src = path.join(root, name);
    const stat = fs.lstatSync(src);
    if (stat.isDirectory()) {
      for (const item of fs.readdirSync(src)) collect(`${name}/${item}`);
    } else if (stat.isFile()) files.push(name);
    else throw Error(`Unsupported Cua source entry ${name}`);
  }
  for (const name of inputs) collect(name);
  const digest = createHash('sha256');
  for (const name of files.sort()) {
    const source = path.join(root, name);
    const data = fs.readFileSync(source);
    digest.update(`${name}\0${hash(data)}\n`);
    if (dest) {
      const target = path.join(dest, name);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, data, { flag: 'wx', mode: fs.statSync(source).mode & 0o755 });
    }
  }
  return digest.digest('hex');
}

function sourceRoot() {
  if (process.env.ASTRION_CUA_SOURCE) return path.resolve(process.env.ASTRION_CUA_SOURCE);
  const parent = path.join(cache, 'cua-source');
  const target = path.join(parent, revision);
  if (fs.existsSync(target)) return target;
  fs.mkdirSync(parent, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(parent, 'fetch-'));
  try {
    const git = (...args) => execFileSync('git', args, { cwd: tmp, encoding: 'utf8' });
    git(
      'clone',
      '--depth=1',
      '--filter=blob:none',
      '--no-checkout',
      '--single-branch',
      '--branch',
      'cua-driver-rs-v0.76.3',
      'https://github.com/trycua/cua.git',
      'upstream'
    );
    if (git('-C', 'upstream', 'rev-parse', 'HEAD').trim() !== revision)
      throw Error('Unexpected Cua revision');
    let extracted;
    if (process.platform === 'win32') {
      // git archive may fetch the entire partial clone on Windows. Materialize
      // only the verified build inputs, preserving the original LF bytes.
      const source = path.join(tmp, 'upstream');
      const options = { cwd: source, encoding: 'utf8', windowsHide: true };
      const rows = execFileSync('git', ['ls-tree', '-r', revision, '--', ...inputs], options);
      const ids = [
        ...new Set(
          rows
            .trim()
            .split('\n')
            .map((row) => row.split(/\s+/)[2])
        )
      ];
      if (!ids.length || ids.some((id) => !/^[a-f0-9]{40}$/.test(id)))
        throw Error('Invalid Cua tree');
      for (let i = 0; i < ids.length; i += 120) {
        execFileSync(
          'git',
          [
            'fetch',
            '--refetch',
            '--no-filter',
            '--no-tags',
            '--no-write-fetch-head',
            '--recurse-submodules=no',
            '--stdin',
            'origin'
          ],
          { ...options, input: ids.slice(i, i + 120).join('\n') + '\n' }
        );
      }
      git(
        '-C',
        'upstream',
        '-c',
        'core.autocrlf=false',
        '-c',
        'core.longpaths=true',
        'restore',
        '--source=HEAD',
        '--worktree',
        '--',
        ...inputs
      );
      extracted = path.join(tmp, 'inputs');
      fs.mkdirSync(extracted);
      if (copyInputs(source, extracted) !== upstream) throw Error('Unexpected Cua source');
    } else {
      git(
        '-C',
        'upstream',
        'archive',
        '--format=tar',
        '--output=../inputs.tar',
        revision,
        '--',
        ...inputs
      );
      extracted = path.join(tmp, 'inputs');
      fs.mkdirSync(extracted);
      execFileSync('tar', ['-xf', '../inputs.tar'], { cwd: extracted });
    }
    if (copyInputs(extracted) !== upstream) throw Error('Unexpected Cua source');
    fs.renameSync(extracted, target);
    return target;
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

export function prepareCuaSource(root = sourceRoot(), windows = false) {
  fs.mkdirSync(cache, { recursive: true });
  const tmp = fs.mkdtempSync(path.join(cache, 'cua-prepare-'));
  try {
    if (copyInputs(root, tmp) !== upstream) throw Error('Unexpected Cua source');
    const crates = path.join(tmp, 'libs/cua-driver/rust/crates');
    const patches = windows ? ['windows.patch'] : ['driver.patch', 'mac-input.patch'];
    for (const patch of patches) {
      execFileSync(
        'git',
        [
          'apply',
          '--whitespace=error',
          `--directory=${path.relative(repo, crates).split(path.sep).join('/')}`,
          '-'
        ],
        {
          cwd: repo,
          stdio: ['pipe', 'inherit', 'inherit'],
          input: fs.readFileSync(path.join(changes, patch), 'utf8').replaceAll('\r\n', '\n')
        }
      );
    }
    for (const [src, dest] of Object.entries(windows ? {
      'windows_guard.rs': 'platform-windows/src/windows_guard.rs',
      'windows_hover.rs': 'platform-windows/src/windows_hover.rs',
      'windows_script.rs': 'cua-driver-core/src/windows_script.rs',
      'windows_select.rs': 'platform-windows/src/tools/windows_select.rs'
    } : modules)) {
      fs.mkdirSync(path.dirname(path.join(crates, dest)), { recursive: true });
      fs.copyFileSync(path.join(changes, src), path.join(crates, dest), fs.constants.COPYFILE_EXCL);
    }
    const fingerprint = copyInputs(tmp);
    const tree = path.join(cache, `cua-build-${fingerprint}`);
    if (!fs.existsSync(tree)) fs.renameSync(tmp, tree);
    else if (copyInputs(tree) !== fingerprint) throw Error('Changed Cua build tree');
    return { tree, fingerprint };
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

export function buildCuaDriver(output, target = macTarget()) {
  const { tree, fingerprint } = prepareCuaSource();
  const targetDir = path.join(cache, 'cua-target');
  execFileSync(
    'cargo',
    [
      '+stable',
      'build',
      '--release',
      '--locked',
      '-p',
      'cua-driver',
      '--bin',
      'cua-driver',
      '--target',
      target.rustTarget
    ],
    {
      cwd: path.join(tree, 'libs/cua-driver/rust'),
      stdio: 'inherit',
      env: {
        ...process.env,
        CARGO_TARGET_DIR: targetDir,
        CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS || '5'
      }
    }
  );
  const binary = path.join(targetDir, target.rustTarget, 'release/cua-driver');
  verifyMacBinary(binary, target);
  const app = path.join(output, 'CuaDriver.app');
  verifyMacBinary(path.join(app, 'Contents/MacOS/cua-cursor-theme'), target);
  const entry = path.join(app, 'Contents/MacOS/cua-driver');
  fs.copyFileSync(binary, entry);
  fs.chmodSync(entry, 0o755);
  if (hash(fs.readFileSync(entry)) !== hash(fs.readFileSync(binary)))
    throw Error('Cua copy failed');
  // The upstream signing identity no longer applies. The outer signing walk
  // signs the nested bundle again with the desktop app's own identity.
  fs.rmSync(path.join(app, 'Contents/embedded.provisionprofile'), { force: true });
  execFileSync('/usr/bin/codesign', ['--force', '--sign', '-', '--timestamp=none', app]);
  execFileSync('/usr/bin/codesign', ['--verify', '--strict', app]);
  const info = { revision, source: upstream, patched: fingerprint, protocol: 1, arch: target.arch };
  fs.writeFileSync(path.join(output, 'cua-build.json'), JSON.stringify(info, null, 2) + '\n');
}
