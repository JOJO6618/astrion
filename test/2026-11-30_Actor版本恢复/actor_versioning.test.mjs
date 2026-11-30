import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join } from 'node:path';
import test from 'node:test';
import {
  COMPLETED, closeServer, listenOnLoopback, startGatewayFixture, waitFor,
} from '../2026-11-24_Rust后端/gateway_harness.mjs';
import { seedDocument } from '../2026-11-27_Rust对话格式迁移/fixture.mjs';

const MODEL = 'actor-rewind-fixture';
const CHILD = 'fixture-child';
const MAIN_ONE = 'actor rewind main first';
const MAIN_TWO = 'actor rewind main second';
const MAIN_VERIFY = 'actor rewind main verification';
const CHILD_ONE = 'actor rewind child first';
const CHILD_TWO = 'actor rewind child second';
const CHILD_VERIFY = 'actor rewind child verification';
const CONVERSATION = 'conversation_only';
const WORKSPACE = 'workspace_and_conversation';
const ABSENT = { code: 'ENOENT' };

function tool(id, name, args) {
  return { id, type: 'function', function: { name, arguments: JSON.stringify(args) } };
}

function worktree(branch) {
  return { action: 'create', branch_name: branch, start_ref: 'HEAD', include_uncommitted: false };
}

function stream(response, reply) {
  response.writeHead(200, { 'content-type': 'text/event-stream' });
  const send = (delta, finish_reason = null) => response.write(`data: ${JSON.stringify({
    id: 'actor-fixture', model: MODEL, object: 'chat.completion.chunk',
    choices: [{ index: 0, delta, finish_reason }],
  })}\n\n`);
  send({ role: 'assistant' });
  if (typeof reply === 'string') {
    send({ content: reply });
    send({}, 'stop');
  } else {
    send({ tool_calls: [{ ...reply, index: 0 }] });
    send({}, 'tool_calls');
  }
  response.end('data: [DONE]\n\n');
}

async function startMock() {
  const errors = [];
  const requests = [];
  const roots = {};
  const firstChild = Promise.withResolvers();
  let childWaiting = false;
  let childVerified = false;
  const server = createServer(async (request, response) => {
    try {
      assert.equal(request.url, '/v1/chat/completions');
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const { messages, tools } = JSON.parse(Buffer.concat(chunks));
      const latest = messages.at(-1);
      requests.push(latest.tool_call_id ?? String(latest.content).slice(0, 180));
      const call = (id, name, args) => {
        assert(tools.some(item => item.function.name === name), `Missing model tool ${name}`);
        stream(response, tool(id, name, args));
      };
      if (latest.role === 'tool') {
        const result = JSON.parse(latest.content);
        if (latest.tool_call_id === 'main_tree_write') {
          assert.equal(result.return_code, 7, latest.content);
          assert.equal(result.versioning_error, undefined, latest.content);
        } else {
          assert.equal(result.success, true, latest.content);
        }
        switch (latest.tool_call_id) {
          case 'create_child':
            assert.equal(result.worktree?.mode, 'independent', latest.content);
            roots.child = result.worktree.directory;
            return call('late_background', 'run_command', {
              command: 'while [ ! -f release-background ]; do sleep 0.05; done; printf late > late.txt',
              timeout: 35, run_in_background: true, modified_files: ['late.txt'],
            });
          case 'late_background':
            assert.equal(result.background_task_created, true);
            return stream(response, 'Main first complete');
          case 'main_tree':
            roots.main = result.state.directory;
            return call('main_tree_write', 'run_command', {
              command: 'printf main-second > collision.txt; exit 7',
              timeout: 8, modified_files: ['collision.txt'],
            });
          case 'main_tree_write':
            return call('send_second', 'send_message_to_sub_agent', { name: CHILD, message: CHILD_TWO });
          case 'send_second':
            firstChild.resolve();
            return stream(response, 'Main second complete');
          case 'send_verify':
            return stream(response, 'Main verification dispatched');
          case 'child_first_write':
          case 'child_second_write':
          case 'child_verify_write':
            return stream(response, `${latest.tool_call_id} complete`);
          default:
            throw new Error(`Unexpected tool result ${latest.tool_call_id}`);
        }
      }
      const text = latest.content;
      if (text === MAIN_ONE) {
        return call('create_child', 'create_sub_agent', {
          name: CHILD, summary: 'Write isolated actor fixture files', task: CHILD_ONE,
          intelligence: 'same', access_level: 'workspace_write', worktree: worktree('fixture-child-tree'),
          timeout_seconds: 35,
        });
      }
      if (text === MAIN_TWO) {
        return call('main_tree', 'enter_worktree', { intent: 'Fixture worktree', target: worktree('fixture-main-tree') });
      }
      if (text === MAIN_VERIFY) {
        return call('send_verify', 'send_message_to_sub_agent', { name: CHILD, message: CHILD_VERIFY });
      }
      if (typeof text === 'string' && text.includes(`\n\n${CHILD_ONE}\n\n`)) {
        childWaiting = true;
        await firstChild.promise;
        return call('child_first_write', 'write_file', { file_path: 'child-first.txt', content: 'child-first' });
      }
      if (text === CHILD_TWO) {
        return call('child_second_write', 'run_command', {
          command: 'printf child-second > collision.txt', timeout: 8, modified_files: ['collision.txt'],
        });
      }
      if (text === CHILD_VERIFY) {
        assert(messages.some(message => typeof message.content === 'string' && message.content.includes(CHILD_ONE)));
        assert(!messages.some(message => message.content === CHILD_TWO), 'Child context must stop before its second instruction');
        childVerified = true;
        return call('child_verify_write', 'write_file', { file_path: 'child-verify.txt', content: 'child-verify' });
      }
      if (typeof text === 'string' && (text.includes('completion_report') || text.includes('background_command'))) {
        return stream(response, 'Fixture notice acknowledged');
      }
      throw new Error(`Unexpected model message ${JSON.stringify(latest)}`);
    } catch (error) {
      errors.push(error);
      if (!response.headersSent) response.writeHead(500, { 'content-type': 'application/json' });
      response.end(JSON.stringify({ error: { message: error.message } }));
    }
  });
  const port = await listenOnLoopback(server);
  return {
    endpoint: `http://127.0.0.1:${port}/v1/chat/completions`, roots, errors, requests,
    childWaiting: () => childWaiting, childVerified: () => childVerified,
    close() { firstChild.resolve(); return closeServer(server); },
  };
}

async function browser(gateway) {
  const origin = gateway.baseUrl;
  const request = (path, init) => fetch(origin + path, { signal: AbortSignal.timeout(5_000), ...init });
  const cookie = response => response.headers.get('set-cookie').split(';', 1)[0];
  const challenge = await request('/api/csrf-token');
  assert.equal(challenge.status, 200);
  const login = await request('/host-login', {
    method: 'POST', body: '{}', headers: {
      cookie: cookie(challenge), origin, 'content-type': 'application/json',
      'x-csrf-token': (await challenge.json()).token,
    },
  });
  assert.equal(login.status, 200);
  const session = cookie(login);
  const csrf = await request('/api/csrf-token', { headers: { cookie: session } });
  const { token } = await csrf.json();
  return async (path, { body, status = 200 } = {}) => {
    const response = await request(path, {
      method: body === undefined ? 'GET' : 'POST',
      headers: { cookie: session, origin, 'x-csrf-token': token, 'x-astrion-workspace-id': 'default',
        'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const payload = await response.json();
    const expected = Array.isArray(status) ? status : [status];
    assert(expected.includes(response.status), `${path} returned ${response.status}: ${JSON.stringify(payload)}`);
    assert.equal(payload.success, response.ok);
    return payload;
  };
}

function git(workspace, ...args) {
  return execFileSync('git', ['-c', 'core.hooksPath=/dev/null', ...args], {
    cwd: workspace, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'],
    env: { PATH: process.env.PATH, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
  }).trim();
}

async function prepare({ workspace, dataDir, mock }) {
  git(workspace, 'init', '--initial-branch=main', '--template=');
  await writeFile(join(workspace, 'base.txt'), 'fixture baseline');
  await writeFile(join(workspace, '.gitignore'), '.astrion/\n');
  git(workspace, 'add', '--', 'base.txt', '.gitignore');
  git(workspace, '-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.test', 'commit', '-m', 'fixture baseline');
  const config = join(dataDir, 'config');
  await mkdir(config);
  await writeFile(join(config, 'custom_models.json'), JSON.stringify({ models: [{
    model_name: MODEL, model_id: MODEL, url: new URL('/v1', mock.endpoint).href, apikey: 'fixture-only',
  }] }));
  await writeFile(join(dataDir, 'personalization.json'), JSON.stringify({
    auto_generate_title: false, git_worktree_enabled: true, versioning_enabled_by_default: true,
    auto_deep_compress_enabled: false, auto_shallow_compress_enabled: false,
  }));
}

function assertPaths(rows, expected) {
  assert.deepEqual(rows.map(row => [row.root, row.path]).sort(), expected.sort());
}

test('main and child keep their own instruction anchors when commands settle across turns and worktrees',
  { timeout: 65_000, skip: process.platform === 'win32' && 'Fixture commands use POSIX shell syntax' }, async t => {
  const { gateway, workspace, mock } = await startGatewayFixture(t, { model: MODEL, startMock, prepare, web: true });
  const api = await browser(gateway);
  async function run(message, conversationId = null) {
    const body = { message, conversation_id: conversationId, run_mode: 'fast', thinking_mode: false };
    if (conversationId === null) {
      body.conversation_settings = { model_key: MODEL, work_mode: 'execute', permission_mode: 'unrestricted', execution_mode: 'direct',
        network_permission: 'restricted', run_mode: 'fast', thinking_mode: false, reasoning_effort: null };
    }
    const { data } = await api('/api/tasks', { body, status: 202 });
    let lastPoll;
    try {
      await waitFor(`task ${message} to finish`, async () => {
        if (mock.errors.length) throw mock.errors[0];
        const { data: poll } = await api(`/api/tasks/${data.task_id}`);
        lastPoll = poll;
        if (COMPLETED.has(poll.status)) return true;
        assert.equal(poll.status, 'running', JSON.stringify(poll));
        return false;
      }, 15_000);
    } catch (error) {
      throw new Error(`Task ${message} stalled or failed. Provider requests ${JSON.stringify(mock.requests)}. Last poll ${JSON.stringify(lastPoll)}`, { cause: error });
    }
    return data.conversation_id;
  }

  const id = await run(MAIN_ONE);
  const base = `/api/conversations/${id}/versioning`;
  const query = actor => `?actor_id=${encodeURIComponent(actor)}`;
  const status = async () => (await api(base)).data;
  const list = async actor => (await api(`${base}/checkpoints${query(actor)}`)).data.items;
  const detail = async (actor, seq) => (await api(`${base}/checkpoints/${seq}${query(actor)}`)).data;
  const history = async () => (await api(`/api/conversations/${id}/messages`)).data.messages;
  const parentInputs = async () => (await history()).filter(message =>
    message.role === 'user' && [MAIN_ONE, MAIN_TWO, MAIN_VERIFY].includes(message.content));
  // The application polls running-status to dispatch queued completion notices.
  const settleNotices = () => waitFor('versioning restore gate to become idle', async () => {
    await api(`/api/conversations/${id}/running-status`);
    return (await status()).restore_available;
  });
  const restore = async (actor, seq, expected = 200) => {
    await settleNotices();
    return api(`${base}/restore`, { status: expected,
      body: { actor_id: actor, seq, mode: 'overwrite', tracking_mode: WORKSPACE },
    });
  };
  await waitFor('first child model turn to be held', mock.childWaiting);
  const started = await status();
  assert.equal(started.restore_available, false);
  assert.equal(started.actors.find(actor => actor.name === CHILD).status, 'running');
  await run(MAIN_TWO, id);
  const { child: childRoot, main: mainRoot } = mock.roots;
  assert.notEqual(childRoot, mainRoot);
  assert.notEqual(workspace, mainRoot);
  assert.notEqual(workspace, childRoot);
  assert.equal(git(mainRoot, 'branch', '--show-current'), 'fixture-main-tree');
  assert.equal(git(childRoot, 'branch', '--show-current'), 'fixture-child-tree');
  assert.equal(await readFile(join(mainRoot, 'collision.txt'), 'utf8'), 'main-second');
  await assert.rejects(readFile(join(workspace, 'late.txt')), ABSENT);

  const actor = await waitFor('child to finish both instructions', async () => {
    const row = (await status()).actors.find(item => item.name === CHILD);
    return row?.status === 'idle' && (await list(row.id)).length === 2 && row.id;
  });
  assert.deepEqual(mock.errors, []);
  const pending = (await list('main')).find(row => row.message === MAIN_TWO);
  assert(pending);
  assert.equal((await status()).restore_available, false);
  await api(`${base}/restore`, { status: 409, body: {
    actor_id: 'main', seq: pending.seq, mode: 'overwrite', tracking_mode: WORKSPACE,
  } });
  assert.equal(await readFile(join(mainRoot, 'collision.txt'), 'utf8'), 'main-second');
  await writeFile(join(workspace, 'release-background'), 'release');
  const [one, two] = await waitFor('early background command to settle under its original instruction', async () => {
    const items = await list('main');
    const first = items.find(row => row.message === MAIN_ONE);
    const second = items.find(row => row.message === MAIN_TWO);
    if (!first || !second) return undefined;
    const firstDetail = await detail('main', first.seq);
    return firstDetail.files.some(file => file.path === 'late.txt') && [firstDetail, await detail('main', second.seq)];
  });
  assert.equal(one.boundary, 'before');
  assert.equal(two.boundary, 'before');
  assert.notEqual(one.actor_anchor, two.actor_anchor);
  assertPaths(one.files, [[workspace, 'late.txt']]);
  assertPaths(two.files, [[mainRoot, 'collision.txt']]);
  assert.equal(one.files[0].worktree_root, null);
  assert.equal(two.files[0].worktree_root, mainRoot);
  assert.equal(await readFile(join(workspace, 'late.txt'), 'utf8'), 'late');
  const [childTwo, childOne] = await list(actor);
  assert.equal(childTwo.message, CHILD_TWO);
  assert.match(childOne.message, new RegExp(CHILD_ONE));
  assert.notEqual(childOne.actor_anchor, childTwo.actor_anchor);
  const childOneDetail = await detail(actor, childOne.seq);
  assertPaths(childOneDetail.files, [[childRoot, 'child-first.txt']]);
  assertPaths((await detail(actor, childTwo.seq)).files, [[childRoot, 'collision.txt']]);
  assert.equal(childOneDetail.files[0].worktree_root, childRoot);
  const parentBefore = await parentInputs();
  assert.deepEqual(parentBefore.map(message => message.content), [MAIN_ONE, MAIN_TWO]);

  const childFile = join(childRoot, 'collision.txt');
  await writeFile(childFile, 'external concurrent change');
  const blocked = await restore(actor, childTwo.seq, 409);
  assertPaths(blocked.files, [[childRoot, 'collision.txt']]);
  assert.equal(blocked.files[0].status, 'conflict');
  assert.equal(await readFile(childFile, 'utf8'), 'external concurrent change');
  assert.deepEqual(await parentInputs(), parentBefore);
  assert.deepEqual((await list(actor)).map(row => row.seq), [childTwo.seq, childOne.seq]);

  await writeFile(childFile, 'child-second');
  const childRestored = (await restore(actor, childTwo.seq)).data;
  assertPaths(childRestored.files, [[childRoot, 'collision.txt']]);
  assert.match(childRestored.report_path, /^\.astrion\/rewind\//);
  assertPaths(JSON.parse(await readFile(join(workspace, childRestored.report_path), 'utf8')).files,
    [[childRoot, 'collision.txt']]);
  await assert.rejects(readFile(childFile), ABSENT);
  assert.equal(await readFile(join(childRoot, 'child-first.txt'), 'utf8'), 'child-first');
  assert.equal(await readFile(join(mainRoot, 'collision.txt'), 'utf8'), 'main-second');
  assert.deepEqual(await parentInputs(), parentBefore);
  assert.deepEqual((await list(actor)).map(row => row.seq), [childOne.seq]);

  await settleNotices();
  await run(MAIN_VERIFY, id);
  const childHistory = await waitFor('child continuation after restore', async () => {
    if (mock.errors.length) throw mock.errors[0];
    const row = (await status()).actors.find(item => item.id === actor);
    if (row?.status !== 'idle') return undefined;
    const items = await list(actor);
    return items.some(row => row.message === CHILD_VERIFY) && items;
  }).catch(error => { throw new Error(`Child continuation failed. Provider requests ${JSON.stringify(mock.requests)}`, {cause:error}); });
  assert.equal(mock.childVerified(), true);
  assert.equal(await readFile(join(childRoot, 'child-verify.txt'), 'utf8'), 'child-verify');

  const mainRestored = (await restore('main', two.seq)).data;
  assertPaths(mainRestored.files, [[mainRoot, 'collision.txt']]);
  await assert.rejects(readFile(join(mainRoot, 'collision.txt')), ABSENT);
  assert.equal(await readFile(join(workspace, 'late.txt'), 'utf8'), 'late');
  const contents = (await history()).map(message => message.content);
  assert(contents.includes(MAIN_ONE));
  assert(!contents.includes(MAIN_TWO));
  assert(!contents.includes(MAIN_VERIFY));
  assert.deepEqual((await list(actor)).map(row => row.seq), childHistory.map(row => row.seq));
  assert.equal(await readFile(join(childRoot, 'child-verify.txt'), 'utf8'), 'child-verify');

  assertPaths((await restore('main', one.seq)).data.files, [[workspace, 'late.txt']]);
  await assert.rejects(readFile(join(workspace, 'late.txt')), ABSENT);
  assert.equal(await readFile(join(workspace, 'release-background'), 'utf8'), 'release');
  assert.equal(await readFile(join(childRoot, 'child-first.txt'), 'utf8'), 'child-first');
  assert.equal(await readFile(join(childRoot, 'child-verify.txt'), 'utf8'), 'child-verify');
  assert.equal(git(mainRoot, 'branch', '--show-current'), 'fixture-main-tree');
  assert.equal(git(childRoot, 'branch', '--show-current'), 'fixture-child-tree');
  assert.deepEqual(mock.errors, []);
});

test('retired deep checkpoints cannot restore files or conversation history', { timeout: 20_000 }, async t => {
  const id = 'conv_retired_deep_fixture';
  const seq = 7;
  const fileName = 'workspace.txt';
  const { gateway, workspace, dataDir } = await startGatewayFixture(t, { web: true,
    async prepare({ workspace, dataDir }) {
      await writeFile(join(workspace, fileName), 'current workspace');
      seedDocument(join(dataDir, 'conversations', 'default'), {
        id, title: 'Retired deep fixture', messages: [{ role: 'user', content: 'current conversation' }],
        metadata: { conversation_kind: 'agent', project_path: workspace,
          versioning: { enabled: true, backup_mode: 'full', tracking_mode: WORKSPACE } },
      });
      const record = join(dataDir, 'save', id);
      await mkdir(join(record, 'snapshots'), { recursive: true });
      await writeFile(join(record, 'snapshots', `${seq}.json`), JSON.stringify({
        messages: [{ role: 'user', content: 'old deep snapshot' }],
      }));
      await writeFile(join(record, 'inputs.jsonl'), JSON.stringify({ seq, tracking_mode: WORKSPACE,
        tree_hash: '1234567890abcdef1234567890abcdef12345678', snapshot_file: `snapshots/${seq}.json`,
      }) + '\n');
    },
  });
  const api = await browser(gateway);
  const base = `/api/conversations/${id}/versioning`;
  const historyPath = `/api/conversations/${id}/messages`;
  const inputs = join(dataDir, 'save', id, 'inputs.jsonl');
  const before = (await api(historyPath)).data.messages;
  const originalRows = await readFile(inputs);
  assert.equal((await api(base)).data.latest_seq, null);
  const list = (await api(`${base}/checkpoints?actor_id=main`)).data.items;
  assert(!list.some(row => row.seq === seq));
  await api(`${base}/checkpoints/${seq}?actor_id=main`, { status: 404 });
  for (const tracking_mode of [CONVERSATION, WORKSPACE]) {
    for (const mode of ['overwrite', 'copy']) {
      await api(`${base}/restore`, { status: [400, 404], body: { seq, actor_id: 'main', tracking_mode, mode } });
    }
  }
  assert.equal(await readFile(join(workspace, fileName), 'utf8'), 'current workspace');
  assert.deepEqual((await api(historyPath)).data.messages, before);
  assert.deepEqual(await readFile(inputs), originalRows);
});

test('legacy shallow history still rewinds binary files and the old conversation snapshot', { timeout: 20_000 }, async t => {
  const id = 'conv_legacy_shallow_fixture';
  const originalBytes = Buffer.from([0, 255, 18]);
  const oldMessage = { role: 'user', content: 'legacy shallow input', message_id: 'first' };
  const nextMessage = { role: 'user', content: 'later input', message_id: 'second' };
  const { gateway, workspace } = await startGatewayFixture(t, { web: true,
    async prepare({ workspace, dataDir }) {
      await writeFile(join(workspace, 'result.bin'), 'newer bytes');
      await writeFile(join(workspace, 'new.txt'), 'created later');
      await writeFile(join(workspace, 'untracked.txt'), 'outside the checkpoint');
      seedDocument(join(dataDir, 'conversations', 'default'), {
        id, title: 'Legacy shallow fixture', messages: [oldMessage, nextMessage],
        metadata: { conversation_kind: 'agent', project_path: workspace,
          work_mode: 'execute', permission_mode: 'approval',
          versioning: { enabled: true, backup_mode: 'shallow', tracking_mode: CONVERSATION } },
      });
      const record = join(dataDir, 'save', id);
      const archive = join(record, 'shallow_backups');
      await mkdir(archive, { recursive: true });
      await mkdir(join(record, 'snapshots'));
      const first = { seq: 1, message_index: 0, tracking_mode: CONVERSATION,
        workspace_path: workspace, snapshot_file: 'snapshots\\1.json' };
      const second = { seq: 2, message_index: 1, tracking_mode: CONVERSATION, shallow_message_id: 'second' };
      await writeFile(join(record, 'inputs.jsonl'), [first, second].map(row => JSON.stringify(row)).join('\n') + '\n');
      await writeFile(join(record, 'snapshots', '1.json'), JSON.stringify({
        messages: [oldMessage], shallow_message_id: oldMessage.message_id,
      }));
      await writeFile(join(archive, '1111111111111111@v1'), originalBytes);
      await writeFile(join(archive, 'state.jsonl'), [{ message_id: 'first', tracked_file_backups: {
        'result.bin': { backup_file_name: '1111111111111111@v1', version: 1 },
        'new.txt': { backup_file_name: null, version: 1 },
      } }, { message_id: 'second', tracked_file_backups: {} }].map(row => JSON.stringify(row)).join('\n') + '\n');
    },
  });
  const api = await browser(gateway);
  const base = `/api/conversations/${id}/versioning`;
  const restoreBody = { actor_id: 'main', seq: 1, tracking_mode: WORKSPACE, mode: 'overwrite' };
  const history = () => api(`/api/conversations/${id}/messages`);
  const before = (await history()).data.messages;
  await api('/api/permission-mode', { body: { conversation_id: id, mode: 'readonly' } });
  const denied = await api(`${base}/restore`, { body: restoreBody, status: 409 });
  assertPaths(denied.files, [[workspace, 'new.txt'], [workspace, 'result.bin']]);
  assert(denied.files.every(file => file.status === 'conflict' && /authorized/.test(file.reason)));
  assert.equal(await readFile(join(workspace, 'result.bin'), 'utf8'), 'newer bytes');
  assert.equal(await readFile(join(workspace, 'new.txt'), 'utf8'), 'created later');
  assert.deepEqual((await history()).data.messages, before);
  await api('/api/permission-mode', { body: { conversation_id: id, mode: 'approval' } });
  const restored = (await api(`${base}/restore`, { body: restoreBody })).data;
  assert.equal(restored.restored_seq, 1);
  assert.deepEqual(await readFile(join(workspace, 'result.bin')), originalBytes);
  await assert.rejects(readFile(join(workspace, 'new.txt')), ABSENT);
  assert.equal(await readFile(join(workspace, 'untracked.txt'), 'utf8'), 'outside the checkpoint');
  const { messages } = (await api(`/api/conversations/${id}/messages`)).data;
  assert.deepEqual(messages.map(message => message.content), [oldMessage.content]);
  const { items } = (await api(`${base}/checkpoints?actor_id=main`)).data;
  assert.deepEqual(items.map(row => row.seq), [1]);
});
