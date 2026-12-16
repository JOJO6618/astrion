import { execFileSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const desktop = fileURLToPath(new URL('../', import.meta.url));
const cache = path.join(desktop, '.cache');
const run = (cmd, ...args) => execFileSync('/usr/bin/' + cmd, args, { cwd: desktop, stdio: 'inherit' });
export function buildSpeech() {
  if (process.platform !== 'darwin') return;
  mkdirSync(cache, { recursive: true });
  const binaries = [];
  for (const arch of ['arm64', 'x86_64']) {
    const target = `${arch}-apple-macosx12.0`;
    const obj = `.cache/speech-${arch}.o`;
    const lib = `.cache/speech-${arch}.node`;
    run('clang', '-target', target, '-O2', '-c', '-I', path.resolve(path.dirname(process.execPath), '../include/node'),
      'native/speech/bridge.c', '-o', obj);
    const audio = `.cache/speech-audio-${arch}.o`;
    run('clang', '-target', target, '-O2', '-fobjc-arc', '-c', 'native/speech/AudioCapture.m', '-o', audio);
    run('swiftc', '-swift-version', '5', '-target', target, '-O', '-emit-library', '-module-name', 'AstrionSpeech',
      '-import-objc-header', 'native/speech/AudioCapture.h', audio,
      '-module-cache-path', path.join(cache, 'speech-modules'), '-Xlinker', '-undefined', '-Xlinker', 'dynamic_lookup',
      'native/speech/Dictation.swift', 'native/speech/Transcript.swift', obj, '-o', lib);
    binaries.push(lib);
  }
  run('lipo', '-create', ...binaries, '-output', '.cache/speech.node');
  run('codesign', '--force', '--sign', '-', '.cache/speech.node');
}
if (process.argv[1] === fileURLToPath(import.meta.url)) buildSpeech();
