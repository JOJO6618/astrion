import assert from 'node:assert/strict';
import test from 'node:test';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { writeFile, readFile } from 'node:fs/promises';
import { startGatewayFixture, listenOnLoopback, closeServer, createTask, trackTask } from '../2026-11-24_Rust后端/gateway_harness.mjs';
import { startAppRuntimeFixture } from '../2026-11-26_Rust提问计划审批/app_runtime_fixture.mjs';

const model = 'compression-fixture';
const summary = 'Saved fixture summary: the user asked to process the isolated note.';
const original = 'Initial fixture turn: read the isolated note repeatedly.';
async function startMock() {
  const requests = [];
  let gate;
  function pauseNext(){
    const started=Promise.withResolvers(), release=Promise.withResolvers();
    gate={started,release};
    return {arrived:started.promise,resume:()=>release.resolve()};
  }
  const server = createServer(async (req, res) => {
    const bytes = [];
    for await (const b of req) bytes.push(b);
    const body = JSON.parse(Buffer.concat(bytes));
    const messages = body.messages;
    const count = messages.filter(m => m.role === 'tool').length;
    const last = messages.at(-1);
    const summarizing = last.role === 'user' && last.content?.includes?.('对用户最新输入的响应进度');
    requests.push({ body, at: Date.now(), summarizing });
    if(gate){
      const current=gate;
      gate=null;
      current.started.resolve();
      await current.release.promise;
    }
    const tool = !summarizing && messages.some(m=>m.content===original) && last.content !== 'after compression' && count < 10;
    const delta = tool ? { tool_calls: [{ index:0,id:'call_fixture_'+count,type:'function',function:{name:'read_file',arguments:JSON.stringify({path:'note.txt', type:'read'})}}]} :
      {content:summarizing?summary:last.content==='after compression'?'Resumed the summary.':'Completed ten file reads.'};
    res.writeHead(200,{'content-type':'text/event-stream'});
    const send = (delta,finish_reason) => res.write('data: '+JSON.stringify({id:'fixture',model,object:'chat.completion.chunk',choices:[{index:0,delta,finish_reason}]})+'\n\n');
    send(delta,null);
    send({},tool?'tool_calls':'stop');
    res.end('data: [DONE]\n\n');
  });
  const port=await listenOnLoopback(server);
  return {endpoint:'http://127.0.0.1:'+port+'/v1/chat/completions',requests,pauseNext,close:()=>closeServer(server)};
}

test('a long Agent tool run completes, compresses in place, and continues from its summary', {timeout:90000}, async t=>{
  const options={model,startMock,workspaceIds:['default'],web:true,async prepare({workspace,dataDir}){
    await writeFile(join(workspace,'note.txt'),'isolated file contents');
    await writeFile(join(dataDir,'personalization.json'),JSON.stringify({default_work_mode:'execute',default_permission_mode:'approval',auto_generate_title:false}));
  }};
  const app=process.env.ASTRION_RUNTIME_TEST_APP;
  const f=app?await startAppRuntimeFixture(t,app,options):await startGatewayFixture(t,options);
  const {gateway,mock}=f;
  const task=await createTask(gateway,null,original);
  await task.until('ten tool calls',row=>row.status==='succeeded');
  assert.equal(mock.requests.length,11);
  const reads = mock.requests[10].body.messages.filter(message => message.role === 'tool');
  assert.equal(reads.length, 10);
  for (const result of reads) assert.match(result.content, /isolated file contents/);
  const base=gateway.baseUrl;
  const challenge=await fetch(base+'/api/csrf-token');
  const first=challenge.headers.get('set-cookie').split(';')[0];
  const login=await fetch(base+'/host-login',{method:'POST',headers:{cookie:first,origin:base,'x-csrf-token':(await challenge.json()).token,'content-type':'application/json'},body:'{}'});
  assert.equal(login.status,200);
  const cookie=login.headers.get('set-cookie').split(';')[0];
  const csrf=await (await fetch(base+'/api/csrf-token',{headers:{cookie}})).json();
  const headers={cookie,origin:base,'content-type':'application/json','x-csrf-token':csrf.token,'x-astrion-workspace-id':'default'};
  const prefix='/api/conversations/'+task.conversationId;
  const run=await fetch(base+prefix+'/compress',{method:'POST',headers,body:'{}'});
  const result=await run.json();
  assert.equal(run.status,202,JSON.stringify(result));
  const poll=trackTask(gateway,result.data.task_id,task.conversationId);
  await poll.until('compression',row=>row.status==='succeeded');
  const event=poll.events.find(e=>e.type==='compression_finished');
  assert.equal(event.data.guide_inserted,true);
  assert.equal(result.data.compression.stage, 'queued');
  assert.equal(result.data.compression.summary_id, event.data.summary_id);
  const summaryRequest=mock.requests.find(entry=>entry.summarizing);
  assert.deepEqual(summaryRequest.body.tools,mock.requests[10].body.tools);
  assert.ok((await readFile(join(f.workspace,event.data.compact_file),'utf8')).includes(original));
  const status=await (await fetch(base+prefix+'/compression_status',{headers})).json();
  assert.equal(status.data.compression_count,1);
  assert.equal(status.data.compression_in_progress,false);
  const again=await createTask(gateway,task.conversationId,'after compression');
  await again.until('resumed final answer',row=>row.status==='succeeded');
  const last=mock.requests.at(-1).body.messages;
  assert.ok(last.some(m=>m.content?.includes?.(summary)));
  assert.ok(!last.some(m=>m.content===original || m.role==='tool'));
  const gate=mock.pauseNext();
  const queued=await createTask(gateway,task.conversationId,'Queue compression before the final answer.');
  await gate.arrived;
  const bootstrap = async () => (await (await fetch(base+prefix+'/bootstrap',{headers})).json()).data;
  const snapshot = async () => (await bootstrap()).messages;
  const waiting = await bootstrap();
  const active = waiting.messages.find(m => m.content === 'Queue compression before the final answer.');
  assert.equal(active.metadata.work_timer.status, 'working');
  assert.equal(waiting.display.messages.length, 1);
  assert.equal(waiting.display.messages[0].awaitingFirstContent, true);
  assert.equal(waiting.display.messages[0].taskId, queued.taskId);
  const queuedReply=await fetch(base+prefix+'/compress',{method:'POST',headers,body:'{}'});
  assert.equal(queuedReply.status,202);
  const acknowledgement = (await queuedReply.json()).data;
  assert.equal(acknowledgement.queued, true);
  assert.equal(acknowledgement.compression.stage, 'waiting_for_tools');
  assert.notEqual(acknowledgement.compression.summary_id, event.data.summary_id);
  const summaryGate = mock.pauseNext();
  gate.resume();
  await summaryGate.arrived;
  const resumed = mock.pauseNext();
  summaryGate.resume();
  await resumed.arrived;
  try {
    const during = await snapshot();
    assert.deepEqual(during.find(m => m.message_id === active.message_id).metadata.work_timer, active.metadata.work_timer);
    assert.equal(during.filter(m => m.metadata?.work_timer?.status === 'working').length, 1);
  } finally {
    resumed.resume();
  }
  await queued.until('queued summary and resumed reply',row=>row.status==='succeeded');
  const finished = (await snapshot()).find(m => m.message_id === active.message_id).metadata.work_timer;
  assert.equal(finished.started_at, active.metadata.work_timer.started_at);
  assert.equal(finished.status, 'completed');
  assert.equal(finished.duration_ms, Date.parse(finished.finished_at) - Date.parse(finished.started_at));
  assert.deepEqual(queued.events.filter(e=>e.type==='work_timer_completed').map(e=>[e.data.message_id,e.data.work_timer]),
    [[active.message_id, finished]]);
  assert.deepEqual(queued.events.filter(e=>e.type==='compression_state').map(e=>[e.data.stage,e.data.mode]),[
    ['waiting_for_tools','requested'],['generating_summary','requested'],
  ]);
  assert.equal(queued.events.filter(e=>e.type==='compression_finished').length,1);
  const handoff = mock.requests.at(-1).body.messages.at(-1);
  assert.equal(handoff.role, 'user');
  assert.ok(handoff.content.includes(`<conversation_summary>\n${summary}\n</conversation_summary>`));
  assert.match(handoff.content, /<astrion_notice source="runtime_state">\n压缩记录文件：\.astrion\/compact_result\//);
  for (const run of [poll, queued]) {
    const end = run.events.find(e => e.type === 'compression_finished').data;
    const chunks = run.events.filter(e => e.type === 'compression_delta');
    assert.equal(chunks.map(e => e.data.text).join(''), summary);
    assert.ok(end.summary_id && chunks.every(e => e.data.summary_id === end.summary_id));
    assert.equal(end.summary_text, summary);
  }
  assert.equal(mock.requests.at(-1).summarizing,false);
  const countBefore=mock.requests.length;
  const cancelGate=mock.pauseNext();
  const started=await (await fetch(base+prefix+'/compress',{method:'POST',headers,body:'{}'})).json();
  await cancelGate.arrived;
  assert.equal((await fetch(base+prefix+'/compression_cancel',{method:'POST',headers,body:'{}'})).status,200);
  cancelGate.resume();
  await trackTask(gateway,started.data.task_id,task.conversationId).until('canceled manual compression',row=>row.status==='stopped');
  const canceled=await(await fetch(base+prefix+'/compression_status',{headers})).json();
  assert.equal(canceled.data.compression_count,2);
  assert.equal(canceled.data.compression_in_progress,false);
  t.diagnostic('10 real file reads, manual and queued summaries, resumed model request and canceled summary; '+countBefore+' SSE requests before cancellation.');
});
