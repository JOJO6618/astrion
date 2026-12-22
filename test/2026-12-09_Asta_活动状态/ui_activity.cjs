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
    window.astaEntrances = [];
    window.astaReveals = [];
    window.astaReplyHandoffs = new WeakMap();
    document.addEventListener('animationstart', event => {
      if (event.animationName !== 'asta-message-enter') return;
      const element = event.target;
      const kind = element.matches('.asta-card') ? 'card' : element.matches('.asta-media-row')
        ? (element.querySelector('video') ? 'video' : 'image')
        : element.closest('.is-user') ? 'user' : 'assistant';
      window.astaEntrances.push(kind);
    });
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (frames, options) {
      if (this.matches('[data-stream-reveal]') && this.closest('.asta-bubble')) {
        window.astaReveals.push({ text: this.textContent, duration: options.duration, frames });
      }
      return animate.call(this, frames, options);
    };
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
      const element = document.querySelector('.asta-bubble[data-phase="activity"] [role="status"]');
      if (element && records.some(record => element.contains(record.target) || record.target.contains(element))) {
        window.activityLabels.push({ text: element.textContent, at: performance.now() });
      }
      // Capture the DOM in the same update that switches the bubble to content.
      for (const { type, target } of records) {
        if (type !== 'attributes' || !target.matches('.asta-bubble[data-phase="content"]')) continue;
        const content = target.querySelector('.asta-bubble-content');
        window.astaReplyHandoffs.set(target, {
          status: target.querySelector('[role="status"]')?.textContent ?? null,
          visible: getComputedStyle(content).display !== 'none'
        });
      }
    }).observe(document, { childList: true, characterData: true, subtree: true, attributes: true, attributeFilter: ['data-phase'] });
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

async function checkScroll({ page, send, snapshot }) {
  const shell = page.locator('.asta-shell');
  const scroller = page.locator('.asta-scroll');
  const scroll = () => scroller.evaluate(el => ({ top: el.scrollTop, remaining: el.scrollHeight - el.clientHeight - el.scrollTop }));
  const round = await send('Scroll fixture');
  const reply = round.tool('send_message_to_user');
  const first = Array.from({ length: 24 }, (_, index) => `Initial line ${index}.`).join('\n');
  const tail = Array.from({ length: 16 }, (_, index) => `Additional line ${index}.`).join('\n');
  const args = { intent: '发送长回复', type: 'text', text: `${first}\n${tail}` };
  const encoded = JSON.stringify(args);
  const split = encoded.indexOf('Additional line');
  reply.delta(encoded.slice(0, split));
  await expect(page.getByText(/Initial line 23/)).toBeVisible();
  await expect.poll(async () => (await scroll()).remaining).toBeLessThan(2);
  await expect(shell).toHaveAttribute('data-follow-state', 'locked');
  await scroller.hover();
  await page.mouse.wheel(0, -220);
  await expect(shell).toHaveAttribute('data-follow-state', 'escaped');
  await expect.poll(async () => (await scroll()).remaining).toBeGreaterThan(150);
  const top = (await scroll()).top;
  reply.delta(encoded.slice(split));
  await expect(page.getByText(/Additional line 15/)).toBeVisible();
  await expect(shell).toHaveAttribute('data-follow-state', 'escaped');
  assert.ok(Math.abs((await scroll()).top - top) <= 2);
  await page.mouse.wheel(0, 100000);
  await expect(shell).toHaveAttribute('data-follow-state', 'locked');
  await expect.poll(async () => (await scroll()).remaining).toBeLessThan(2);
  reply.done(args);
  round.tool('end_turn').done({});
  round.complete();
  await expect.poll(async () => (await snapshot()).running).toBe(false);
}

async function exercise({ page, context, origin, snapshot, composer, model, extra }) {
  const status = page.locator('.asta-bubble[data-phase="activity"] [role="status"]');
  const think = '正在思考…';
  const wait = '等待模型响应…';
  const send = async message => {
    await composer.fill(message);
    await page.getByRole('button', { name: '发送', exact: true }).click();
    return model.next();
  };
  const workspaces = '核对可用工作区';
  const list = round => round.tool('list_workspaces').done({ intent: workspaces });
  await page.setViewportSize({ width: 390, height: 844 });
  await checkPokes(page);
  await expect(page.locator('.asta-person').getByRole('status')).toHaveCount(0);
  model.enable();

  const first = await send('Activity fixture');
  await expect(status).toHaveCount(0);
  first.event('response.reasoning_summary_text.delta', { item_id: 'first', delta: '' });
  first.event('response.reasoning_summary_text.delta', { item_id: 'first', delta: 'First native fragment' });
  await expect(status).toHaveText(think);
  await status.evaluate(element => { window.originalActivityBubble = element.closest('.asta-bubble'); });
  const tool = first.tool('list_workspaces');
  await expect(status).toHaveText(think);
  const beforeLate = await page.evaluate(() => window.activityFrames.length);
  first.event('response.reasoning_summary_text.done', { item_id: 'first', text: 'Late native summary' });
  tool.done({ intent: workspaces });
  first.complete();
  const second = await model.next();
  await expect(status).toHaveText(workspaces);
  await expect.poll(() => page.evaluate(index => window.activityFrames.slice(index).at(-1)?.activity?.state, beforeLate)).toBe('wait');
  await page.clock.runFor(2400);
  await expect(status).toHaveText(workspaces);
  assert.ok(await status.evaluate(element => element.closest('.asta-bubble') === window.originalActivityBubble));
  const phases = await page.evaluate(index => window.activityFrames.slice(index).map(frame => frame.activity?.state), beforeLate);
  assert.ok(!phases.includes('think'), JSON.stringify(phases));

  second.event('response.reasoning_summary_text.done', { item_id: 'done-only', text: 'Done-only summary' });
  await expect(status).toHaveText(think);
  list(second);
  second.complete();
  const third = await model.next();
  await expect(status).toHaveText(workspaces);
  const reply = third.tool('send_message_to_user');
  const prefix = 'Activity fixture';
  const args = { intent: '发送测试结果', type: 'text', text: `${prefix} reply` };
  const encoded = JSON.stringify(args);
  const cut = encoded.indexOf(prefix) + prefix.length;
  const replyContent = page.locator('.asta-message-row:not(.is-user)[data-message-id] .asta-bubble-content')
    .filter({ hasText: /^Activity fixture(?: reply)?$/ });
  reply.delta(encoded.slice(0, cut));
  await expect(replyContent).toHaveText(prefix);
  assert.ok(await replyContent.evaluate(element => element.closest('.asta-bubble') === window.originalActivityBubble));
  assert.deepEqual(await page.evaluate(() => window.astaReplyHandoffs.get(window.originalActivityBubble)), { status: null, visible: true });
  reply.delta(encoded.slice(cut));
  await expect(replyContent).toHaveText(args.text);
  const reveals = await page.evaluate(() => window.astaReveals.slice(-2));
  assert.deepEqual(reveals.map(entry => entry.text), [prefix, ' reply']);
  for (const entry of reveals) {
    assert.equal(entry.duration, 120);
    assert.deepEqual(entry.frames, [{ opacity: 0.35 }, { opacity: 1 }]);
  }
  third.event('response.reasoning_summary_text.delta', { item_id: 'late-reply', delta: 'Late fragment during reply' });
  third.event('response.reasoning_summary_text.done', { item_id: 'late-reply', text: 'Late done during reply' });
  reply.done(args);
  third.tool('end_turn').done({});
  third.complete();
  await expect(status).toHaveCount(0);
  await expect(replyContent).toBeVisible();
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  const frames = await page.evaluate(() => window.activityFrames);
  const replying = frames.findLastIndex(frame => frame.activity?.state === 'reply');
  assert.ok(replying >= 0);
  assert.ok(frames.slice(replying).some(frame => frame.activity?.intent === '发送测试结果'));
  assert.ok(!frames.slice(replying).some(frame => frame.activity?.state === 'think'));
  assert.deepEqual(frames.at(-1).activity, null);
  assert.deepEqual(frames.at(-1).task_id, null);
  assert.ok(!(await page.evaluate(() => window.activityLabels.map(entry => entry.text))).includes(wait));

  const fast = await send('Fast reply fixture');
  fast.event('response.reasoning_summary_text.delta', { item_id: 'fast', delta: 'Preparing a quick reply' });
  await expect(status).toHaveText(think);
  await status.evaluate(element => { window.fastActivityBubble = element.closest('.asta-bubble'); });
  let unblock;
  const blocked = new Promise(resolve => { unblock = resolve; });
  const changes = url => url.pathname === '/api/asta/changes';
  await page.route(changes, async route => { await blocked; await route.continue(); });
  const fastReply = page.getByText('Fast reply after terminal event', { exact: true });
  try {
    fast.tool('send_message_to_user').done({ intent: '提交快速回复', type: 'text', text: 'Fast reply after terminal event' });
    fast.tool('end_turn').done({});
    fast.complete();
    await expect.poll(() => page.evaluate(() => window.activityFrames.at(-1)?.task_id)).toBeNull();
    await expect(status).toHaveText('提交快速回复');
    unblock();
    await expect(fastReply).toBeVisible();
    assert.ok(await fastReply.evaluate(element => element.closest('.asta-bubble') === window.fastActivityBubble));
    assert.deepEqual(await page.evaluate(() => window.astaReplyHandoffs.get(window.fastActivityBubble)), { status: null, visible: true });
  } finally {
    unblock();
    await page.unrouteAll({ behavior: 'wait' });
  }

  const media = await send('Motion media fixture');
  for (const args of extra.calls.slice(1, 3)) media.tool('send_message_to_user').done(args);
  media.tool('send_message_to_user').done({ intent: '展示形象卡片', type: 'card', card: { type: 'avatar' } });
  media.tool('end_turn').done({});
  media.complete();
  await expect.poll(() => page.evaluate(() => [...new Set(window.astaEntrances)].sort())).toEqual(['assistant', 'card', 'image', 'user', 'video']);
  await expect.poll(async () => (await snapshot()).running).toBe(false);
  await checkScroll({ page, send, snapshot });

  const stopped = await send('Stop activity fixture');
  list(stopped);
  stopped.complete();
  await model.next();
  await expect(status).toHaveText(workspaces);
  const token = (await (await context.request.get(`${origin}/api/csrf-token`)).json()).token;
  const disabled = await context.request.patch(`${origin}/api/asta`, { headers: { 'X-CSRF-Token': token }, data: { enabled: false } });
  assert.equal(disabled.status(), 200);
  await expect(status).toHaveCount(0, { timeout: 1800 });
  await page.clock.fastForward(2200);
  await expect(status).toHaveCount(0);
  console.log('Asta wait text, in-place streamed reply, media entrances, scroll follow, and WebGL poke checks passed.');
}

module.exports = { controlledModel, instrument, exercise };
