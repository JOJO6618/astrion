const assert = require('node:assert/strict');
const { compile, deferred, pinia, locale } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const tests = [];
const test = (name, run) => tests.push([name, run]);
const plain = (value) => JSON.parse(JSON.stringify(value));
const response = (data, ok = true) => ({ ok, json: async () => data });
const state = (directory = '/workspace/tree', branch = 'task') => ({ directory, branch, active: true });
const remoteSummary = (id, extra = {}) => ({
  has_git: true, branch: `branch-${id}`, project_name: `device-${id}`, project_path: `/remote/${id}`,
  remote: { id, device: `device-${id}`, workspace: `workspace-${id}` }, ...extra
});
const remoteDiff = (id, extra = {}) => ({
  has_git: true, branch: `branch-${id}`, files: [],
  remote: { id, device: `device-${id}`, workspace: `workspace-${id}` }, ...extra
});
const localSummary = (extra = {}) => ({ has_git: true, branch: 'main', project_name: 'local',
  project_path: '/workspace/local', ...extra });
const localDiff = (extra = {}) => ({ has_git: true, branch: 'main', files: [], ...extra });
const tick = () => new Promise((resolve) => setImmediate(resolve));
function fixture() {
  const requests = [];
  const fetch = (url, options) => {
    const pending = deferred();
    requests.push({ url, options, ...pending });
    return pending.promise;
  };
  const { useGitWorktreeStore } = compile('static/src/stores/gitWorktree.ts', { pinia }, { fetch });
  const store = useGitWorktreeStore();
  store.hydrate({ git_worktree_enabled: true, git_worktree: state() }, 'A', 'ws');
  return { requests, store, fetch, useGitWorktreeStore };
}

function gitHost(f, overrides = {}) {
  // Keep the production request-scope module and production Git methods in the
  // module graph; only the transport is deferred by the fixture.
  const requestScope = compile('static/src/app/methods/workspaceRequestScope.ts', {}, { fetch: f.fetch });
  const { gitMethods } = compile('static/src/app/methods/ui/git.ts', {
    '@/locales': locale,
    '../conversation/session': { conversationViewEpoch: (host) => host.epoch },
    '@/stores/gitWorktree': { useGitWorktreeStore: f.useGitWorktreeStore },
    '../workspaceRequestScope': requestScope
  }, { fetch: f.fetch, URLSearchParams });
  return {
    ...gitMethods,
    epoch: 1,
    currentConversationId: 'conv-same',
    currentHostWorkspaceId: 'ws',
    gitChangesPanelOpen: true,
    gitChangesContext: 3,
    projectGitSummary: remoteSummary('B'),
    gitChangesDiff: remoteDiff('B'),
    refreshConversationSnapshot: async () => {},
    uiPushToast: () => {},
    ...overrides
  };
}

test('disabled and old conversations issue no worktree query', async () => {
  const f = fixture();
  f.store.hydrate({}, 'old', 'ws');
  await f.store.refresh('old', 'ws');
  assert.equal(f.requests.length, 0);
  assert.equal(f.store.enabled, false);
});

test('new page selection is captured without creating a conversation or worktree', async () => {
  const f = fixture();
  f.store.hydrate({ git_worktree_enabled: true }, null, 'ws');
  const target = { action: 'create', branch_name: 'feature/task', start_ref: 'v1', include_uncommitted: false };
  assert.equal(await f.store.select(target, null, 'ws'), true);
  assert.equal(f.requests.length, 0);
  const module = compile('static/src/app/methods/ui/newConversation.ts', {
    '@/locales': locale, '../conversation/session': {},
    '@/stores/browserTools': { useBrowserToolsStore: () => ({ draft: false }) },
    '@/stores/gitWorktree': { useGitWorktreeStore: f.useGitWorktreeStore }
  }, { fetch: f.fetch });
  const captured = module.captureNewConversationSettings({ newConversationRestoreModes: {} });
  assert.deepEqual(plain(captured.git_worktree_target), target);
});

test('late query cannot overwrite a different conversation', async () => {
  const f = fixture();
  const pending = f.store.refresh('A', 'ws');
  f.store.hydrate({ git_worktree_enabled: true, git_worktree: state('/other', 'other') }, 'B', 'ws');
  f.requests[0].resolve(response({ success: true, data: { ...state('/old', 'old'), worktrees: [], refs: [] } }));
  await pending;
  assert.equal(f.store.directory, '/other');
  assert.equal(f.store.scope, 'ws:B');
});

test('late selection cannot change the newly selected workspace', async () => {
  const f = fixture();
  const pending = f.store.select({ action: 'enter', branch_name: 'next' }, 'A', 'ws');
  f.store.hydrate({ git_worktree_enabled: true }, 'B', 'other-ws');
  f.requests[0].resolve(response({ success: true, state: state('/old', 'old') }));
  assert.equal(await pending, false);
  assert.equal(f.store.scope, 'other-ws:B');
  assert.equal(f.store.directory, '');
  assert.equal(f.store.busy, false);
});

test('query during selection does not invalidate its generation or busy state', async () => {
  const f = fixture();
  const pending = f.store.select({ action: 'enter', branch_name: 'next' }, 'A', 'ws');
  const generation = f.store.generation;
  await f.store.refresh('A', 'ws');
  assert.equal(f.requests.length, 1);
  assert.equal(f.store.generation, generation);
  f.requests[0].resolve(response({ success: true, state: state('/next', 'next') }));
  assert.equal(await pending, true);
  assert.equal(f.store.busy, false);
  assert.equal(f.store.directory, '/next');
});

test('failed switch retains actual root and exposes the server error', async () => {
  const f = fixture();
  const pending = f.store.select(null, 'A', 'ws');
  f.requests[0].resolve(response({ success: false, error: 'main is running' }, false));
  assert.equal(await pending, false);
  assert.equal(f.store.directory, '/workspace/tree');
  assert.equal(f.store.error, 'main is running');
  assert.equal(f.store.busy, false);
});

test('missing binding is displayed while the valid exit choice remains available', async () => {
  const f = fixture();
  const pending = f.store.refresh('A', 'ws');
  f.requests[0].resolve(response({ success: true, data: { ...state('/missing'), unavailable: 'missing directory',
    worktrees: [{ directory: '/workspace', branch: 'main', is_main: true }], refs: ['main'] } }));
  await pending;
  assert.equal(f.store.error, 'missing directory');
  assert.equal(f.store.directory, '/missing');
  assert.equal(f.store.worktrees[0].is_main, true);
});

for (const kind of ['summary', 'diff']) {
  test(`late Git ${kind} cannot overwrite a newer worktree`, async () => {
    const f = fixture();
    const { gitMethods } = compile('static/src/app/methods/ui/git.ts', {
      '@/locales': locale,
      '../conversation/session': { conversationViewEpoch: (host) => host.epoch },
      '@/stores/gitWorktree': { useGitWorktreeStore: f.useGitWorktreeStore }
    }, { fetch: f.fetch, URLSearchParams });
    const host = { ...gitMethods, epoch: 1, currentConversationId: 'A', currentHostWorkspaceId: 'ws',
      gitChangesPanelOpen: kind === 'diff', projectGitSummary: { branch: 'initial' },
      gitChangesDiff: { has_git: true, marker: 'initial' } };
    const pending = kind === 'summary' ? host.refreshProjectGitSummary() : host.loadGitChangesDiff();
    assert.match(f.requests[0].url, /conversation_id=A/);
    f.store.generation++;
    f.requests[0].resolve(response({ success: true, data: { branch: 'late', marker: 'late', has_git: true } }));
    await pending;
    assert.equal(host.projectGitSummary.branch, 'initial');
    assert.equal(host.gitChangesDiff.marker, 'initial');
  });
}

test('new worktree generation supersedes an in-flight summary and owns its finalizer', async () => {
  const f = fixture();
  const { gitMethods } = compile('static/src/app/methods/ui/git.ts', {
    '@/locales': locale,
    '../conversation/session': { conversationViewEpoch: (host) => host.epoch },
    '@/stores/gitWorktree': { useGitWorktreeStore: f.useGitWorktreeStore }
  }, { fetch: f.fetch, URLSearchParams });
  const host = { ...gitMethods, epoch: 1, currentConversationId: 'A', currentHostWorkspaceId: 'ws' };
  const old = host.refreshProjectGitSummary();
  f.store.generation++;
  const current = host.refreshProjectGitSummary();
  assert.equal(f.requests.length, 2);
  f.requests[0].resolve(response({ success: true, data: state('/old', 'old') }));
  await old;
  assert.equal(host.projectGitSummaryRefreshing, true);
  assert.equal(host.projectGitSummary, undefined);
  f.requests[1].resolve(response({ success: true, data: { has_git: true, branch: 'task',
    project_path: '/missing', git_worktree: state('/missing'), binding_error: 'missing' } }));
  await current;
  assert.equal(host.projectGitSummaryRefreshing, false);
  assert.equal(host.projectGitSummary.has_git, true);
  assert.equal(host.projectGitSummary.binding_error, 'missing');
  assert.equal(f.store.directory, '/missing');
  assert.equal(f.store.active, true);
});

test('draft branch selection survives an earlier worktree query', async () => {
  const f = fixture();
  f.store.hydrate({ git_worktree_enabled: true }, null, 'ws');
  const pending = f.store.refresh(null, 'ws');
  await f.store.select({ action: 'create', branch_name: 'draft/task', start_ref: 'HEAD', include_uncommitted: false }, null, 'ws');
  f.requests[0].resolve(response({ success: true, data: { ...state('/workspace', 'main'), refs: ['main'], worktrees: [] } }));
  await pending;
  assert.equal(f.store.branch, 'draft/task');
  assert.equal(f.store.draftTarget.branch_name, 'draft/task');
});

test('same-conversation remote B to C starts a new summary request and late B cannot win', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: remoteSummary('B'), gitChangesDiff: remoteDiff('B') });
  const oldRequest = host.refreshProjectGitSummary();
  assert.equal(f.requests.length, 1);

  // The same conversation switches remote binding B -> C without a worktree
  // generation bump. The visible summary now identifies C.
  host.projectGitSummary = remoteSummary('C');
  host.gitChangesDiff = remoteDiff('C');
  const currentRequest = host.refreshProjectGitSummary();
  assert.equal(f.requests.length, 2, 'a binding change must not be deduplicated as the same request scope');

  f.requests[0].resolve(response({ success: true, data: remoteSummary('B', { marker: 'late-B' }) }));
  await oldRequest;
  assert.equal(host.projectGitSummary.remote.id, 'C', 'late B summary must not overwrite C');

  f.requests[1].resolve(response({ success: true, data: remoteSummary('C', { marker: 'C' }) }));
  await currentRequest;
  assert.equal(host.projectGitSummary.remote.id, 'C');
});

test('late B diff cannot apply after same-conversation switch to C', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: remoteSummary('B'), gitChangesDiff: remoteDiff('B') });
  const oldRequest = host.loadGitChangesDiff();
  assert.equal(f.requests.length, 1);

  // C's summary invalidated the B diff while B's request was still in flight.
  host.projectGitSummary = remoteSummary('C');
  host.gitChangesDiff = null;
  f.requests[0].resolve(response({ success: true, data: remoteDiff('B', { marker: 'late-B' }) }));
  await oldRequest;
  assert.equal(host.gitChangesDiff, null, 'late B diff must not repopulate the diff after the switch to C');
});

test('manual disconnect ignores late summary and diff from the old remote binding', async () => {
  const f = fixture();
  const host = gitHost(f, {
    projectGitSummary: remoteSummary('B'),
    gitChangesDiff: remoteDiff('B'),
    gitChangesPanelOpen: true
  });
  const oldDiff = host.loadGitChangesDiff();
  const oldSummary = host.refreshProjectGitSummary();
  const disconnect = host.disconnectRemoteWorkspace('B');
  assert.equal(f.requests.length, 3);

  f.requests[2].resolve(response({ success: true }));
  await tick();
  assert.equal(f.requests.length, 4, 'disconnect should refresh the summary after success');

  // Both old responses arrive after disconnect but before the replacement summary.
  f.requests[1].resolve(response({ success: true, data: remoteSummary('B', { marker: 'old-summary' }) }));
  f.requests[0].resolve(response({ success: true, data: remoteDiff('B', { marker: 'old-diff' }) }));
  await Promise.all([oldSummary, oldDiff]);
  assert.equal(host.projectGitSummary, null, 'late old summary must not restore the removed remote binding');
  assert.equal(host.gitChangesDiff, null, 'late old diff must not restore the removed remote binding');

  f.requests[3].resolve(response({ success: true, data: { has_git: false } }));
  await disconnect;
});

test('remote summary unavailable clears the stale remote diff', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: remoteSummary('B'), gitChangesDiff: remoteDiff('B') });
  const pending = host.refreshProjectGitSummary();
  f.requests[0].resolve(response({ success: true, data: {
    has_git: false, binding_error: 'remote unavailable', remote: remoteSummary('B').remote
  } }));
  await pending;
  assert.equal(host.projectGitSummary.binding_error, 'remote unavailable');
  assert.equal(host.gitChangesDiff, null, 'an unavailable remote summary must invalidate its old diff');
});

test('remote summary request failure clears summary and diff', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: remoteSummary('B'), gitChangesDiff: remoteDiff('B') });
  const pending = host.refreshProjectGitSummary();
  f.requests[0].resolve(response({ success: false, error: 'summary failed' }, false));
  await pending;
  assert.equal(host.projectGitSummary, null);
  assert.equal(host.gitChangesDiff, null);
});

test('remote diff source mismatch must not be applied', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: remoteSummary('C'), gitChangesDiff: remoteDiff('C') });
  const pending = host.loadGitChangesDiff();
  f.requests[0].resolve(response({ success: true, data: remoteDiff('B', { marker: 'wrong-source' }) }));
  await pending;
  assert.notEqual(host.gitChangesDiff?.remote?.id, 'B', 'a diff from a different remote binding must not replace C');
});

test('remote diff request failure clears the previously loaded remote diff', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: remoteSummary('B'), gitChangesDiff: remoteDiff('B') });
  const pending = host.loadGitChangesDiff();
  f.requests[0].resolve(response({ success: false, error: 'remote diff failed' }, false));
  await pending;
  assert.equal(host.gitChangesError, 'remote diff failed');
  assert.equal(host.gitChangesDiff, null, 'a failed remote diff must not leave the old remote result on screen');
  assert.equal(host.gitChangesLoading, false);
});

test('local diff request failure preserves the previously loaded local diff', async () => {
  const f = fixture();
  const host = gitHost(f, { projectGitSummary: localSummary(), gitChangesDiff: localDiff({ marker: 'local-old' }) });
  const pending = host.loadGitChangesDiff();
  f.requests[0].resolve(response({ success: false, error: 'diff failed' }, false));
  await pending;
  assert.equal(host.gitChangesError, 'diff failed');
  assert.equal(host.gitChangesDiff.marker, 'local-old');
  assert.equal(host.gitChangesLoading, false);
});

test('local summary and diff still apply without remote source fields', async () => {
  const f = fixture();
  const host = gitHost(f, {
    projectGitSummary: null,
    gitChangesDiff: null,
    gitChangesPanelOpen: false
  });
  const summaryRequest = host.refreshProjectGitSummary();
  f.requests[0].resolve(response({ success: true, data: localSummary({ marker: 'local-summary' }) }));
  await summaryRequest;
  assert.equal(host.projectGitSummary.marker, 'local-summary');

  host.gitChangesPanelOpen = true;
  const diffRequest = host.loadGitChangesDiff();
  f.requests[1].resolve(response({ success: true, data: localDiff({ marker: 'local-diff' }) }));
  await diffRequest;
  assert.equal(host.gitChangesDiff.marker, 'local-diff');
});

(async () => {
  for (const [name, run] of tests) {
    await run();
    console.log(`PASS ${name}`);
  }
  console.log(`${tests.length} frontend worktree tests passed`);
})().catch((error) => { console.error(error); process.exitCode = 1; });
