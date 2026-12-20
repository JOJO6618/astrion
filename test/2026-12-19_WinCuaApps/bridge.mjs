import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { deliver, observe } from './windows-cua.mjs';
const lines = createInterface({input: process.stdin, crlfDelay: Infinity})[Symbol.asyncIterator]();
const send = obj => process.stdout.write(JSON.stringify(obj)+'\n');
const host = {
  delay,
  check: (target) => {
    if (!target.pid || !target.window_id) throw Error('missing_target');
  },
  async call(op, args) {
    send({op,args});
    const row = await lines.next();
    if (row.done) throw Error('closed');
    const result = JSON.parse(row.value);
    if (result.stop) throw Error(result.stop);
    return result;
  }
};
for (;;) {
  const next = await lines.next();
  if (next.done) break;
  const {op,args,chromium,delivery} = JSON.parse(next.value);
  try {
    const out = op==='get_window_state' ? {result: await observe(host,args,chromium)} : await deliver(host,op,args,delivery);
    send({done:true,error:!!out.result.isError,delivery:out.delivery,reason:out.reason});
  } catch (e) {send({done:true,error:true,reason:e.message});}
}
