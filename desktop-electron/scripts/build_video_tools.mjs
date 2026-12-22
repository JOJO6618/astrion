// Reproducible, offline-at-runtime FFmpeg build. Only the desktop build downloads sources.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { buildMacDav1d, hash, verifiedSource } from './video_sources.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const version = '8.1.2';
const digest = '464beb5e7bf0c311e68b45ae2f04e9cc2af88851abb4082231742a74d97b524c';
const archive = `ffmpeg-${version}.tar.xz`;
const source = `https://ffmpeg.org/releases/${archive}`;
const windows = process.platform === 'win32';
const flags = [
  '--disable-everything', '--disable-autodetect', '--disable-network', '--disable-doc',
  '--disable-debug', '--disable-static', '--enable-shared', '--disable-avdevice',
  '--disable-ffplay', '--enable-small', '--enable-zlib',
  '--enable-ffmpeg', '--enable-ffprobe', '--enable-protocol=fd,pipe',
  '--enable-demuxer=mov,matroska,avi', '--enable-muxer=image2pipe,pcm_s16le',
  '--enable-decoder=h264,hevc,vp8,vp9,av1,mpeg4,mjpeg,mpeg2video,prores,png,ffv1,rawvideo',
  '--enable-decoder=aac,aac_latm,mp3,opus,vorbis,flac,ac3,eac3,alac,pcm_s16le,pcm_s24le,pcm_s32le,pcm_f32le,pcm_s16be',
  '--enable-parser=h264,hevc,vp8,vp9,av1,aac,mpegaudio,mpeg4video,opus,vorbis,ac3,flac',
  '--enable-encoder=png,pcm_s16le', '--enable-bsf=aac_adtstoasc,h264_mp4toannexb,hevc_mp4toannexb',
  '--enable-filter=scale,format,fps,transpose,hflip,vflip,rotate,trim,atrim,aresample,aformat,apad,null,anull,setsar,setpts,asetpts',
];
const run = (cmd, args, cwd, env = process.env) => execFileSync(cmd, args, { cwd, env, stdio: 'inherit' });

export function videoTools(arch = process.arch) {
  if (!(windows ? arch === 'x64' : process.platform === 'darwin' && ['arm64','x64'].includes(arch))) {
    throw new Error(`Unsupported desktop video target ${process.platform}/${arch}`);
  }
  const cpu = arch === 'arm64' ? 'arm64' : 'x86_64';
  const msys = process.env.MSYS2_ROOT || 'C:\\msys64';
  const brew = arch === 'arm64' ? '/opt/homebrew/opt/dav1d' : '/usr/local/opt/dav1d';
  const dav1d = windows ? path.join(msys, 'ucrt64') : process.env.ASTRION_DAV1D_PREFIX ||
    (fs.existsSync(path.join(brew, 'lib/libdav1d.7.dylib')) ? brew : buildMacDav1d(cpu));
  const decoder = path.join(dav1d, windows ? 'bin/libdav1d-7.dll' : 'lib/libdav1d.7.dylib');
  if (!fs.existsSync(decoder)) throw new Error(`Missing ${arch} dav1d dependency: ${decoder}`);
  const key = hash(fileURLToPath(import.meta.url)).slice(0, 12) + '-' + hash(decoder).slice(0, 10);
  const cache = path.join(root, '.cache/video', `${process.platform}-${arch}-${key}`);
  const out = path.join(cache, 'bin');
  if (fs.existsSync(path.join(out, 'BUILD.txt'))) return out;
  fs.mkdirSync(cache, { recursive: true });
  const tarball = verifiedSource(source, digest);
  const work = fs.mkdtempSync(path.join(cache, 'build-'));
  const dir = path.join(work, `ffmpeg-${version}`);
  const bin = path.join(work, 'bin');
  fs.mkdirSync(bin);
  const jobs = Math.min(os.availableParallelism(), 8);
  const args = [...flags, '--enable-libdav1d', '--enable-decoder=libdav1d'];
  if (arch === 'x64') args.push('--disable-x86asm');
  if (windows) {
    // Native MinGW-w64 from MSYS2 UCRT64.
    const bash = path.join(msys, 'usr/bin/bash.exe');
    const env = { ...process.env, MSYSTEM: 'UCRT64', CHERE_INVOKING: '1' };
    args.push('--target-os=mingw32', '--arch=x86_64', '--extra-ldflags=-static-libgcc');
    run(bash, ['-lc', `tar -xf ../../${archive} && cd ffmpeg-${version} && ./configure ${args.join(' ')} && make -j${jobs}`], work, env);
  } else {
    args.push(`--arch=${cpu}`, '--target-os=darwin', '--cc=clang', '--disable-metal',
      `--extra-cflags=-arch ${cpu}`, `--extra-ldflags=-arch ${cpu}`, '--install-name-dir=@loader_path');
    if (arch !== process.arch) args.push('--enable-cross-compile');
    run('tar', ['-xf', tarball], work);
    // pkgconf escapes non-ASCII bytes and spaces in absolute paths. FFmpeg passes
    // those escapes literally to clang, so keep compiler search paths relative.
    fs.symlinkSync(path.resolve(dav1d), path.join(work, 'dav1d'), 'dir');
    args.push('--pkg-config-flags=--define-variable=prefix=../dav1d');
    const env = { ...process.env, PKG_CONFIG_LIBDIR: '../dav1d/lib/pkgconfig', PKG_CONFIG_PATH: '' };
    run('./configure', args, dir, env);
    run('make', [`-j${jobs}`], dir, env);
  }
  for (const name of ['ffmpeg', 'ffprobe']) {
    const filename = name + (windows ? '.exe' : '');
    fs.copyFileSync(path.join(dir, filename), path.join(bin, filename));
  }
  for (const lib of ['avcodec','avformat','avfilter','avutil','swresample','swscale']) {
    const folder = path.join(dir, 'lib'+lib);
    const binary = fs.readdirSync(folder).find(name => windows ? /^\w+-\d+\.dll$/.test(name) : /^lib\w+\.\d+\.dylib$/.test(name));
    if (!binary) throw new Error(`Missing ${lib} binary`);
    fs.copyFileSync(path.join(folder, binary), path.join(bin, binary));
  }
  fs.copyFileSync(decoder, path.join(bin, path.basename(decoder)));
  if (windows) {
    const prefix = path.join(msys, 'ucrt64/bin');
    // UCRT64 zlib 1.4 ships two distinct DLLs. Follow the actual PE imports
    // so older UCRT64 installations and the current toolchain both work.
    const libraries = new Map([
      ['libz-1.dll', 'zlib'], ['zlib1.dll', 'zlib'],
      ['libwinpthread-1.dll', 'libwinpthread'], ['libgcc_s_seh-1.dll', 'libgcc'],
    ]);
    const packages = new Set(['dav1d']);
    const pending = new Set(fs.readdirSync(bin));
    for (const name of pending) {
      const imports = execFileSync(path.join(prefix, 'objdump.exe'), ['-p', path.join(bin, name)], {
        encoding: 'utf8', maxBuffer: 8 * 1024 * 1024,
      });
      for (const match of imports.matchAll(/DLL Name:\s+(\S+)/gi)) {
        const dep = match[1].toLowerCase();
        if (!libraries.has(dep) || pending.has(dep)) continue;
        fs.copyFileSync(path.join(prefix, dep), path.join(bin, dep));
        pending.add(dep);
        packages.add(libraries.get(dep));
      }
    }
    const licenses = path.join(prefix, '../share/licenses');
    for (const pkg of packages) {
      const aliases = { libwinpthread: 'winpthreads', libgcc: 'gcc-libs' };
      const dir = path.join(licenses, fs.existsSync(path.join(licenses, pkg)) ? pkg : aliases[pkg] || pkg);
      fs.cpSync(dir, path.join(bin, 'licenses', pkg), { recursive: true });
    }
  } else {
    for (const name of fs.readdirSync(bin)) {
      const file = path.join(bin, name);
      run('lipo', [file, '-verify_arch', cpu], bin);
      const relative = `@loader_path/${path.basename(decoder)}`;
      const deps = execFileSync('otool', ['-L',file],{encoding:'utf8'}).split('\n').slice(1);
      const original = deps.map(s => s.trim().split(' (compatibility')[0]).find(s => path.basename(s) === path.basename(decoder));
      if (original && original !== relative) {
        fs.chmodSync(file,0o755);
        run('install_name_tool', name === path.basename(decoder) ? ['-id',relative,file] : ['-change',original,relative,file], bin);
      }
      const links = execFileSync('otool', ['-L',file],{encoding:'utf8'}).split('\n').slice(1);
      if (links.some(l => l.trim() && !/^(@loader_path\/|\/usr\/lib\/|\/System\/Library\/)/.test(l.trim()))) throw new Error(`Unexpected dependency: ${links.join('\n')}`);
      run('codesign',['--force','--sign','-',file],bin);
    }
  }
  if (arch === process.arch) {
    // Match the Rust Host's clean environment so PATH cannot mask missing DLLs.
    const env = windows ? { SystemRoot: process.env.SystemRoot, PATH: '' } : process.env;
    for (const tool of ['ffmpeg', 'ffprobe']) {
      execFileSync(path.join(bin, tool + (windows ? '.exe' : '')), ['-version'], { cwd: bin, env });
    }
  }
  if (!windows) fs.copyFileSync(path.join(dav1d,'COPYING'),path.join(bin,'COPYING.dav1d'));
  fs.copyFileSync(path.join(dir,'COPYING.LGPLv2.1'),path.join(bin,'COPYING.LGPLv2.1'));
  fs.writeFileSync(path.join(bin,'BUILD.txt'), `FFmpeg ${version} (LGPL v2.1 or later)\nUnmodified source: ${source}\nSHA-256: ${digest}\nBuild: ./configure ${args.map(a=>JSON.stringify(a)).join(' ')} && make\n`);
  publishVideoTools(bin, out);
  fs.rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  return out;
}

// Windows can keep a just-launched executable's directory busy after exit.
// Keep publication atomic and never replace an existing cache on retry.
export function publishVideoTools(bin, out) {
  for (let attempt = 0; ; attempt++) {
    try {
      fs.renameSync(bin, out);
      return;
    } catch (error) {
      if (!windows || attempt >= 10 || !['EPERM', 'EACCES', 'EBUSY'].includes(error.code)
          || fs.existsSync(out)) throw error;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100 * (attempt + 1));
    }
  }
}
if (process.argv[1] && pathToFileURL(path.resolve(process.argv[1])).href === import.meta.url) console.log(videoTools(process.argv[2]));
