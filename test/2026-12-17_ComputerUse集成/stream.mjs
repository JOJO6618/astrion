import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { resolve } from 'node:path';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
const p = new Platform(resolve('desktop-electron/.cache/computer-use'));
const fixture = spawn(
  resolve('_experiments/cu-mac/AstrionBenchTarget.app/Contents/MacOS/AstrionBenchTarget')
);
const lines = createInterface({ input: fixture.stdout })[Symbol.asyncIterator]();
let lease;
const procs = [];
try {
  const own = JSON.parse((await lines.next()).value);
  const app = (await p.native('inventory')).apps.find((a) => a.pid === fixture.pid);
  lease = await p.display(1280, 800, 2, 'Temp Astrion');
  const d = (await p.native('inventory')).screens.find(
    (x) => x.id === lease.id && x.serial === lease.serial
  );
  for (const [label, opt] of [
    ['window', { id: own.window, pid: fixture.pid, instance: app.instance }],
    ['screen', { screen: d.id, uuid: d.uuid }]
  ]) {
    const child = spawn(p.host, [], { env: { ...process.env, CU_STREAM_DIAGNOSTIC: '1' } });
    procs.push(child);
    let bytes = 0,
      samples = 0;
    child.stdout.on('data', (b) => {
      bytes += b.length;
      samples++;
      if (samples < 4) console.log(label, b.length, b.length < 100 ? b.toString() : 'frame');
    });
    child.stderr.on('data', (b) => console.log(label, 'diagnostic', b.toString().slice(0, 200)));
    child.on('exit', (status, signal) => console.log(label, status, signal, bytes));
    child.stdin.write(JSON.stringify({ op: 'stream', ...opt }) + '\n');
    await delay(700);
  }
  for (let i = 0; i < 12; i++) {
    await delay(240);
    fixture.stdin.write('increment\n');
  }
} finally {
  for (const child of procs) child.stdin.end();
  await delay(700);
  for (const child of procs) child.kill();
  await lease?.close();
  fixture.stdin.end('quit\n');
}
