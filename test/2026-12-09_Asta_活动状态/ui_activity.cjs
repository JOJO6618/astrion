const assert = require('node:assert/strict');
const { expect } = require('playwright/test');

function controlledModel() {
  const responses = [];
  let enabled = false;
  let index = 0;
  return {
    enable() { enabled = true; },
    intercept(response) {
      if (!enabled) return false;
      response.writeHead(200, { 'content-type': 'text/event-stream' });
      response.write(': fixture ready\n\n');
      responses.push(response);
      return true;
    },
    async next() {
      await expect.poll(() => responses.length).toBeGreaterThan(0);
      const response = responses.shift();
      const event = (type, fields) => response.write(`data: ${JSON.stringify({ type, ...fields })}\n\n`);
      return {
        event,
        tool(name) {
          const item = { type: 'function_call', id: `${name}-${++index}`, call_id: `call-${name}-${index}`, name, arguments: '' };
          event('response.output_item.added', { item });
          return {
            delta(delta) { event('response.function_call_arguments.delta', { item_id: item.id, delta }); },
            done(args) { event('response.output_item.done', { item: { ...item, arguments: JSON.stringify(args), status: 'completed' } }); },
          };
        },
        complete() {
          event('response.completed', { response: { status: 'completed', output: [] } });
          response.end();
        },
      };
    },
  };
}

async function instrument(page) {
  await page.clock.install();
  await page.addInitScript(() => {
    window.activityFrames = [];
    window.activityLabels = [];
    const EventSource = window.EventSource;
    window.EventSource = class extends EventSource {
      constructor(...args) {
        super(...args);
        if (args[0] === '/api/asta/activity') {
          this.addEventListener('open', () => { window.activityStreamClosed = false; });
          this.addEventListener('error', () => { window.activityStreamClosed = true; });
          this.addEventListener('message', event => {
            window.activityFrames.push({ ...JSON.parse(event.data), at: performance.now() });
          });
        }
      }
    };
    new MutationObserver(records => {
      const element = document.querySelector('.asta-activity');
      if (element && records.some(record => element.contains(record.target))) {
        window.activityLabels.push({ text: element.textContent, at: performance.now() });
      }
    }).observe(document, { childList: true, characterData: true, subtree: true });
    const uniforms = new WeakMap();
    const gl = WebGL2RenderingContext.prototype;
    const getLocation = gl.getUniformLocation;
    const setVector = gl.uniform4fv;
    const setScale = gl.uniform3f;
    const isHeaderActor = canvas => canvas.matches('.asta-person .asta-actor');
    gl.getUniformLocation = function (program, name) {
      const location = getLocation.call(this, program, name);
      if (location) uniforms.set(location, name);
      return location;
    };
    gl.uniform4fv = function (location, vector, ...rest) {
      if (uniforms.get(location) === 'uGly' && isHeaderActor(this.canvas)) window.actorEyes = [vector[4], vector[12]];
      return setVector.call(this, location, vector, ...rest);
    };
    gl.uniform3f = function (location, x, y, z) {
      if (uniforms.get(location) === 'uBodyScl' && isHeaderActor(this.canvas)) window.actorScale = y;
      return setScale.call(this, location, x, y, z);
    };
  });
}

async function checkPokes(page) {
  await page.clock.pauseAt(await page.evaluate(() => Date.now() + 300));
  await page.clock.runFor(1400);
  const actor = page.locator('.asta-person .asta-actor');
  const readPose = () => page.evaluate(() => ({ fold: window.actorEyes[0], rightFold: window.actorEyes[1], scale: window.actorScale }));
  const poke = () => actor.dispatchEvent('click');
  assert.equal((await readPose()).fold, 0);
  await poke();
  await page.clock.runFor(600);
  const recovering = await readPose();
  assert.ok(recovering.fold > 0.2 && recovering.fold < 0.5, JSON.stringify(recovering));
  await poke();
  await page.clock.runFor(18);
  const retriggered = await readPose();
  assert.ok(retriggered.fold >= recovering.fold - 0.05 && retriggered.fold < 0.52, JSON.stringify(retriggered));
  assert.ok(Math.abs(retriggered.rightFold + retriggered.fold) < 0.01);
  await page.clock.runFor(100);
  const folded = await readPose();
  assert.ok(folded.fold > 0.58);
  await page.clock.runFor(260);
  await poke();
  await page.clock.runFor(70);
  const extended = await readPose();
  assert.ok(extended.fold > 0.58 && Math.abs(extended.scale - folded.scale) > 0.03, JSON.stringify({ folded, extended }));
  await page.clock.runFor(1450);
  assert.equal((await readPose()).fold, 0);
  await poke();
  await page.clock.runFor(18);
  assert.ok((await readPose()).fold < 0.15);
  await page.clock.resume();
}

async function exercise({ page, context, origin, snapshot, composer, model }) {
  const status = page.locator('.asta-person').getByRole('status');
  const wait = '等待模型响应…';
  const think = '正在思考…';
  const send = async message => {
    await composer.fill(message);
    await page.getByRole('button', { name: '发送', exact: true }).click();
    return model.next();
  };
  const workspaces = '核对可用工作区';
  const list = round => round.tool('list_workspaces').done({ intent: workspaces });
  await page.setViewportSize({ width: 390, height: 844 });
  await checkPokes(page);
  const idleBox = await status.boundingBox();
  const actorBox = await page.locator('.asta-person .asta-actor').boundingBox();
  assert.ok(idleBox.y + idleBox.height <= actorBox.y);
  model.enable();

  const first = await send('Activity fixture');
  await expect(status).toHaveText(wait);
  first.event('response.reasoning_summary_text.delta', { item_id: 'first', delta: '' });
  first.event('response.reasoning_summary_text.delta', { item_id: 'first', delta: 'First native fragment' });
  await expect(status).toHaveText(think); // Model is still waiting to send done.
  assert.equal((await status.boundingBox()).height, idleBox.height);
  const tool = first.tool('list_workspaces');
  await expect(status).toBeEmpty(); // Preparing arguments precedes execution.
  const beforeLate = await page.evaluate(() => window.activityFrames.length);
  first.event('response.reasoning_summary_text.done', { item_id: 'first', text: 'Late native summary' });
  tool.done({ intent: workspaces });
  first.complete();
  const second = await model.next();
  await expect(status).toHaveText(workspaces);
  await expect(status).toHaveText(wait, { timeout: 4500 });
  const timing = await page.evaluate(({ wait, beforeLate }) => {
    const frames = window.activityFrames.slice(beforeLate);
    const startedWaiting = frames.find(frame => frame.activity?.state === 'wait').at;
    const shown = window.activityLabels.find(row => row.text === wait && row.at >= startedWaiting).at;
    return { delay: shown - startedWaiting, phases: frames.map(frame => frame.activity?.state) };
  }, { wait, beforeLate });
  assert.ok(timing.delay >= 1950 && timing.delay < 3000, JSON.stringify(timing));
  assert.ok(!timing.phases.includes('think'), JSON.stringify(timing));

  second.event('response.reasoning_summary_text.done', { item_id: 'done-only', text: 'Done-only summary' });
  await expect(status).toHaveText(think);
  list(second);
  second.complete();
  const third = await model.next();
  await expect(status).toHaveText(workspaces);
  const reply = third.tool('send_message_to_user');
  const args = { intent: '发送测试结果', type: 'text', text: 'Activity fixture reply', end_turn: true };
  reply.delta(JSON.stringify(args));
  await expect(status).toHaveText('正在回复…', { timeout: 1500 });
  third.event('response.reasoning_summary_text.delta', { item_id: 'late-reply', delta: 'Late fragment during reply' });
  third.event('response.reasoning_summary_text.done', { item_id: 'late-reply', text: 'Late done during reply' });
  reply.done(args);
  third.complete();
  await expect(status).toBeEmpty();
  await expect(page.getByText(args.text, { exact: true })).toBeVisible();
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  const frames = await page.evaluate(() => window.activityFrames);
  const replying = frames.findLastIndex(frame => frame.activity?.state === 'reply');
  assert.ok(replying >= 0);
  assert.ok(frames.slice(replying).some(frame => frame.activity?.intent === '发送测试结果'));
  assert.ok(!frames.slice(replying).some(frame => frame.activity?.state === 'think'));
  assert.deepEqual(frames.at(-1).activity, null);
  assert.deepEqual(frames.at(-1).task_id, null);

  const stopped = await send('Stop activity fixture');
  list(stopped);
  stopped.complete();
  await model.next();
  await expect(status).toHaveText(workspaces);
  const token = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
  const disabled = await context.request.patch(`${origin}/api/asta`, { headers: { 'X-CSRF-Token': token }, data: { enabled: false } });
  assert.equal(disabled.status(), 200);
  await expect(status).toBeEmpty({ timeout: 1200 });
  await page.clock.fastForward(2200);
  await expect(status).toBeEmpty();
  console.log(`Asta activity and WebGL poke checks passed. Tool hold ${Math.round(timing.delay)} ms.`);
}

module.exports = { controlledModel, instrument, exercise };
