// Desktop build-time dependencies only. No downloads or environment changes on end-user machines.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const cache = fileURLToPath(new URL('../.cache/video/', import.meta.url));
export const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');

export function verifiedSource(url, sha256) {
  fs.mkdirSync(cache, { recursive: true });
  const file = path.join(cache, path.basename(new URL(url).pathname));
  if (fs.existsSync(file) && hash(file) === sha256) return file;
  const partial = `${file}.download`;
  execFileSync('curl', ['-fL', '--retry', '2', '--proto', '=https', '--max-time', '1800',
    '-C', '-', '-o', partial, url], { cwd: cache, stdio: 'inherit' });
  if (hash(partial) !== sha256) {
    fs.renameSync(partial, `${partial}.invalid-${process.pid}`);
    throw new Error(`Source SHA-256 mismatch: ${url}`);
  }
  fs.renameSync(partial, file);
  return file;
}

// Apple Silicon builders do not normally have Intel Homebrew or an Intel dav1d.
// Build the shared C implementation with clang, without requiring NASM or Rosetta.
export function buildMacDav1d(cpu) {
  const version = '1.5.4';
  const prefix = path.join(cache, `dav1d-${version}-${cpu}-${hash(fileURLToPath(import.meta.url)).slice(0, 12)}`);
  if (fs.existsSync(path.join(prefix, 'COPYING'))) return prefix;
  const source = verifiedSource(`https://download.videolan.org/pub/videolan/dav1d/${version}/dav1d-${version}.tar.xz`,
    '686616b7c69eb88d44459391ab25cac13b6647a3b288835c5784e71c1514a5c5');
  const meson = verifiedSource('https://files.pythonhosted.org/packages/9c/07/b48592d325cb86682829f05216e4efb2dc881762b8f1bafb48b57442307a/meson-1.9.1-py3-none-any.whl',
    'f824ab770c041a202f532f69e114c971918ed2daff7ea56583d80642564598d0');
  const cwd = fs.mkdtempSync(path.join(cache, 'dav1d-build-'));
  // Ninja invokes Meson again from its own build directory.
  const env = { ...process.env, PYTHONPATH: cwd, PYTHONNOUSERSITE: '1' };
  const run = (command, args) => execFileSync(command, args, { cwd, env, stdio: 'inherit' });
  const family = cpu === 'arm64' ? 'aarch64' : 'x86_64';
  fs.writeFileSync(path.join(cwd, 'target.ini'), `[binaries]
c = ['clang', '-arch', '${cpu}']
ar = 'ar'
strip = 'strip'
[host_machine]
system = 'darwin'
cpu_family = '${family}'
cpu = '${family}'
endian = 'little'
[properties]
needs_exe_wrapper = true
`);
  run('tar', ['-xf', source]);
  run('python3', ['-m', 'zipfile', '-e', meson, '.']);
  run('python3', ['-m', 'mesonbuild.mesonmain', 'setup', 'build', `dav1d-${version}`,
    '--cross-file=target.ini', `--prefix=${prefix}`, '--libdir=lib', '--buildtype=release',
    '-Denable_tools=false', '-Denable_tests=false', '-Denable_asm=false']);
  run('ninja', ['-C', 'build', '-j4', 'install']);
  run('lipo', [path.join(prefix, 'lib/libdav1d.7.dylib'), '-verify_arch', cpu]);
  fs.copyFileSync(path.join(cwd, `dav1d-${version}`, 'COPYING'), path.join(prefix, 'COPYING'));
  fs.rmSync(cwd, { recursive: true, force: true });
  return prefix;
}
