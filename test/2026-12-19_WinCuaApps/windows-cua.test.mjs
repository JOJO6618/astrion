import test from 'node:test';
import assert from 'node:assert/strict';
import {deliver, observe} from './windows-cua.mjs';

const target = { pid: 456, window_id: 12, element_token: 's1:42' };
const rejected = (code='background_unavailable') => ({isError:true, structuredContent:{code,effect:'refused',escalation:{recommended:'foreground'},next_call:{arguments:{pid:9000}}}});
const host = result => ({
  calls:[], checks:[],
  async check(args,mode) {this.checks.push(mode);},
  async call(op,args) {this.calls.push({op,args});return result;},
  async delay() {}
});
for (const [op, code] of [['type_text','background_unavailable'],['click','background_occluded']]) {
  test(`${op} explicit refusal retries exactly once on the same target`,async()=>{
    const h=host(rejected(code));
    const out=await deliver(h,op,target);
    assert.equal(out.delivery,'foreground');
    assert.deepEqual(h.checks,['background','foreground']);
    assert.deepEqual(h.calls.map(c=>c.args),['background','foreground'].map(delivery_mode=>({...target,delivery_mode})));
  });
}
for (const mode of ['foreground','background']) {
  test(`honor explicit ${mode}`,async()=>{
    const h=host(rejected());
    await deliver(h,'type_text',target,mode);
    assert.deepEqual(h.checks,[mode]);
  });
}
for (const code of ['permission_denied','tool_invocation_failed','user_busy','target_occluded','window_changed']) {
  test(`never repeat ${code}`,async()=>{
    const h=host(rejected(code));
    await deliver(h,'click',target);
    assert.equal(h.calls.length,1);
  });
}
test('takeover between requests stops dispatch',async()=>{
  const h=host(rejected());
  h.check=async (_,mode)=>{if(mode==='foreground') throw Error('taken_over');};
  await assert.rejects(deliver(h,'type_text',target),/taken_over/);
  assert.equal(h.calls.length,1);
});
test('unconfirmed action never replayed',async()=>{
  const r=rejected();
  r.structuredContent.effect='unverifiable';
  const h=host(r);
  await deliver(h,'click',target);
  assert.equal(h.calls.length,1);
});
test('bounded re-observation of a cold Chromium tree',async()=>{
  const h=host({structuredContent:{...target,elements_complete:true,elements:[{role:'Document'}]}});
  await observe(h,{...target,screenshot_format:'png'},true);
  assert.equal(h.calls.length,2);
  assert.ok(h.calls.every(c=>!('screenshot_format' in c.args)));
});
test('more time only for incomplete observations',async()=>{
  const h=host({structuredContent:{...target,degraded:true,elements:[],elements_complete:false}});
  await observe(h,target,false);
  assert.deepEqual(h.calls.map(c=>c.args.timeout_ms),[undefined,7500]);
});
test('reject changed identity before a second observation',async()=>{
  const h=host({structuredContent:{...target,pid:999}});
  await assert.rejects(observe(h,target,true),/invalid_snapshot/);
  assert.equal(h.calls.length,1);
});
