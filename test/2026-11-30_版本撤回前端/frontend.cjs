const assert = require('node:assert/strict');
const { test } = require('node:test');
const { compile, deferred, noop } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');

const base = '/api/conversations/conv_source/versioning';
const reportPath = '.astrion/rewind/conv_source/11111111111111111111111111111111.json';
const child = 'instance/with id';
const actors = [
  { id: 'main', name: 'Main' },
  { id: child, name: 'Reviewer' }
];
const success = (data) => ({ ok: true, json: async () => ({ success: true, data }) });

function fixture() {
  const requests = [];
  const responses = [];
  const confirms = [];
  const navigations = [];
  const refreshes = [];
  const session = compile('static/src/app/methods/conversation/session.ts');
  const auxiliary = compile('static/src/app/methods/auxiliaryOwnership.ts', {
    '../../stores/conversation': { useConversationStore: () => host },
    './conversation/session': session
  });
  const { versioningMethods } = compile(
    'static/src/app/methods/versioning.ts',
    {
      './auxiliaryOwnership': auxiliary,
      '@/locales': { t: (key, values) => (values ? `${key} ${JSON.stringify(values)}` : key) }
    },
    {
      fetch(url, options) {
        requests.push({ url, options });
        assert.ok(responses.length, `Unexpected request ${url}`);
        return Promise.resolve(responses.shift());
      }
    }
  );
  const host = {
    currentConversationId: 'conv_source',
    currentHostWorkspaceId: 'workspace',
    versioningEnabled: false,
    versioningRestoring: false,
    uiPushToast: noop,
    confirmAction(options) {
      confirms.push(options);
      return true;
    },
    handleSelectWorkspaceConversation(target) {
      navigations.push(target.conversationId);
    },
    refreshConversationSnapshot() {
      refreshes.push('conversation');
    },
    subAgentFetch() {
      refreshes.push('subagents');
    },
    loadConversationsList() {
      refreshes.push('sidebar');
    },
    ...versioningMethods
  };
  const status = (available) => success({ enabled: true, actors, restore_available: available });
  function open(available = true, checkpoint = { seq: 1 }) {
    responses.push(status(available), success({ items: [checkpoint] }));
    return host.openVersioningDialog();
  }
  async function select(actorId, checkpoint = { seq: 1 }) {
    if (actorId !== host.versioningActorId) {
      responses.push(success({ items: [checkpoint] }));
      await host.selectVersioningActor(actorId);
    }
    responses.push(success({ seq: checkpoint.seq, files: [] }));
    await host.selectVersioningCheckpoint(checkpoint.seq);
  }
  return { host, requests, responses, confirms, navigations, refreshes, status, open, select };
}

test('opens with the main actor and ignores a checkpoint detail from an earlier actor', async () => {
  const f = fixture();
  const opening = f.open();
  assert.equal(f.host.versioningActorId, 'main');
  assert.equal(f.host.versioningActors[0].id, 'main');
  await opening;
  assert.deepEqual(f.requests.map(({ url }) => url), [base, `${base}/checkpoints?actor_id=main`]);
  assert.equal(f.host.versioningCheckpoints[0].seq, 1);
  const oldDetail = deferred();
  f.responses.push(oldDetail.promise);
  const pending = f.host.selectVersioningCheckpoint(1);
  await f.select(child);
  oldDetail.resolve(success({ seq: 1, message_preview: 'old detail' }));
  await pending;
  assert.equal(f.host.versioningSelectedDetail.message_preview, undefined);
  assert.equal(f.host.versioningActorId, child);
  assert.deepEqual(f.requests.map(({ url }) => url).slice(1), [
    `${base}/checkpoints?actor_id=main`,
    `${base}/checkpoints/1?actor_id=main`,
    `${base}/checkpoints?actor_id=instance%2Fwith%20id`,
    `${base}/checkpoints/1?actor_id=instance%2Fwith%20id`
  ]);
  f.host.closeVersioningDialog();
  await f.open();
  assert.equal(f.host.versioningActorId, 'main');
  assert.equal(f.host.versioningSelectedDetail, null);
  assert.equal(f.requests.at(-1).url, `${base}/checkpoints?actor_id=main`);
});

test('blocks restore until the backend reports availability', async () => {
  const f = fixture();
  await f.open(false);
  await f.select('main');
  await f.host.confirmVersioningRestore();
  assert.equal(f.confirms.length, 0);
  assert.equal(f.requests.length, 3);
  f.responses.push(f.status(true), success({ items: [{ seq: 1 }] }), success({ seq: 1 }));
  await f.host.refreshVersioningDialog();
  assert.equal(f.host.versioningSelectedSeq, 1);
  assert.equal(f.host.versioningRestoreAvailable, true);
});

test('subagent overwrites its own checkpoint and preserves top-level conflict details', async () => {
  const f = fixture();
  await f.open();
  await f.select(child, { seq: 1, boundary: 'before' });
  f.host.versioningRestoreMode = 'copy';
  f.host.versioningTrackingMode = 'workspace_and_conversation';
  const files = [
    { path: 'changed.js', status: 'conflict', reason: 'changed externally', root: '/worktree' }
  ];
  f.responses.push(
    {
      ok: false,
      json: async () => ({ success: false, error: 'Conflict', files, report_path: reportPath })
    },
    f.status(true)
  );
  await f.host.confirmVersioningRestore();
  const request = f.requests.find(({ url }) => url === `${base}/restore`);
  assert.equal(request.options.method, 'POST');
  assert.deepEqual(JSON.parse(request.options.body), {
    seq: 1,
    actor_id: child,
    mode: 'overwrite',
    tracking_mode: 'workspace_and_conversation'
  });
  assert.match(f.confirms[0].message, /versioningRestoreBeforeConfirmMessage.*Reviewer/);
  assert.equal(f.host.versioningRestoreResult.message, 'Conflict');
  assert.equal(f.host.versioningRestoreResult.files, files);
  assert.equal(f.host.versioningRestoreResult.reportPath, reportPath);
  assert.equal(f.host.versioningRestoreResult.error, true);
  assert.equal(f.host.versioningDialogOpen, true);
  assert.equal(f.host.versioningSelectedSeq, 1);
});

test('main copy accepts a legacy checkpoint and keeps the report visible before navigation', async () => {
  const f = fixture();
  await f.open(true, { seq: '1' });
  await f.select('main', { seq: '1' });
  f.host.versioningRestoreMode = 'copy';
  f.responses.push(success({ conversation_id: 'conv_copy', files: [], report_path: null }));
  await f.host.confirmVersioningRestore();
  const request = f.requests.find(({ url }) => url === `${base}/restore`);
  assert.deepEqual(JSON.parse(request.options.body), {
    seq: 1,
    actor_id: 'main',
    mode: 'copy',
    tracking_mode: 'conversation_only'
  });
  assert.match(f.confirms[0].message, /versioningRestoreConfirmMessage/);
  assert.equal(f.host.versioningDialogOpen, false);
  assert.deepEqual(f.host.versioningRestoreResult.files, []);
  assert.equal(f.host.versioningRestoreResult.reportPath, '');
  assert.equal(f.host.versioningRestoreResult.error, false);
  assert.deepEqual(f.navigations, []);
  f.host.closeVersioningRestoreResult();
  assert.deepEqual(f.navigations, ['conv_copy']);
});

test('overwrite refreshes the current conversation, subagents and sidebar with results still visible', async () => {
  const f = fixture();
  await f.open();
  await f.select(child);
  f.host.versioningTrackingMode = 'workspace_and_conversation';
  const files = [{ path: 'changed.js', status: 'restored', root: '/worktree', reason: null }];
  f.responses.push(
    success({ conversation_id: 'conv_source', actor_id: child, files, report_path: reportPath })
  );
  await f.host.confirmVersioningRestore();
  assert.equal(f.host.versioningRestoreResult.files, files);
  assert.equal(f.host.versioningRestoreResult.reportPath, reportPath);
  assert.deepEqual(f.navigations, []);
  assert.deepEqual(f.refreshes, ['conversation', 'subagents', 'sidebar']);
});
