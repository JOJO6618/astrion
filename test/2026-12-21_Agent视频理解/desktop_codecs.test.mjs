import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

// The full system encoder is used only to prepare test clips. Decode exclusively
// with the packaged binaries, using the same inherited file handle as the Host.
const tools = process.env.ASTRION_TEST_VIDEO_TOOLS;
const windows = process.platform === 'win32';
const formats = [
  ['h264', 'libx264', 'mp4'],
  ['hevc', 'libx265', 'mov', '-x265-params', 'log-level=error:pools=2'],
  ['vp8', 'libvpx', 'webm'],
  ['vp9', 'libvpx-vp9', 'mkv'],
  ['mpeg4', 'mpeg4', 'avi'],
  ['av1', 'libsvtav1', 'mp4', '-preset', '10'],
];

function decode(program, clip, args) {
  const file = fs.openSync(clip, 'r');
  try {
    const executable = path.resolve(tools, program + (windows ? '.exe' : ''));
    return execFileSync(executable, [
      '-v', 'error', '-threads', '2', '-protocol_whitelist', 'fd',
      '-format_whitelist', 'mov,matroska,webm,avi', ...args,
    ], {
      stdio: [file, 'pipe', 'pipe'], timeout: 30000,
      env: windows ? { SystemRoot: process.env.SystemRoot } : {},
    });
  } finally {
    fs.closeSync(file);
  }
}

for (const [codec, encoder, container, ...options] of formats) {
  test(`desktop video ${codec}/${container}`, { skip: !tools }, t => {
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-video-'));
    t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
    const clip = path.join(folder, `sample.${container}`);
    const audio = codec === 'h264';
    execFileSync('ffmpeg', [
      '-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=320x180:rate=12:duration=1',
      ...(audio ? ['-f', 'lavfi', '-i', 'sine=duration=1', '-c:a', 'aac'] : []),
      '-c:v', encoder, '-threads', '2', ...options, clip,
    ], { timeout: 30000, env: { ...process.env, SVT_LOG: '1' } });
    const probe = decode('ffprobe', clip, ['-show_entries', 'stream=codec_name', '-of', 'json', 'fd:']);
    assert.equal(JSON.parse(probe).streams[0].codec_name, codec);
    const input = ['-nostdin', '-filter_threads', '2', '-ss', '0.25', '-i', 'fd:'];
    const png = decode('ffmpeg', clip, [
      ...input, '-map', '0:V:0', '-frames:v', '1', '-vf', 'scale=160:90,setsar=1',
      '-threads', '1', '-pix_fmt', 'rgb24', '-c:v', 'png', '-f', 'image2pipe', 'pipe:1',
    ]);
    assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [160, 90]);
    if (audio) {
      const pcm = decode('ffmpeg', clip, [
        ...input, '-map', '0:a:0', '-t', '0.5', '-ac', '1', '-ar', '24000',
        '-c:a', 'pcm_s16le', '-f', 's16le', 'pipe:1',
      ]);
      assert.equal(pcm.length, 24000);
      assert.ok(pcm.some(byte => byte !== 0));
    }
  });
}
