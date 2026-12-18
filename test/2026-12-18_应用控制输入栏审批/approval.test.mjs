import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { runInNewContext } from 'node:vm';
import { parse } from '@vue/compiler-sfc';
import ts from 'typescript';
import * as vue from 'vue';

const source = (file) =>
  readFileSync(new URL(`../../static/src/components/${file}`, import.meta.url), 'utf8');
function load(code, scope = {}) {
  const { outputText } = ts.transpileModule(code, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  });
  const exports = {};
  runInNewContext(outputText, { exports, ...scope });
  return exports;
}

// Run the actual computed expressions, including the normal tool approval predicate.
function composerCode(file, end, results) {
  const script = parse(source(file)).descriptor.scriptSetup.content;
  const start = script.indexOf('const appPermission = ');
  const stop = script.indexOf(`const ${end} = `, start);
  assert(start !== -1 && stop > start, file);
  return `${script.slice(start, stop)}\nexport { appPermission, application, ${results} };`;
}
const agentCode = composerCode(
  'input/InputComposer.vue',
  'showComposerAvatar',
  'dockCollapsed, approvalExpanded, approvalRestoreVisible, floatingStatusVisible, toggleApprovalPanel'
);
const astaCode = composerCode('asta/AstaComposer.vue', 'menuItems', 'collapsed, approvalVisible');
const { needsHumanDecision } = load(source('input/approvalModel.ts'));
const makeRequest = (id) => ({ id, name: 'Fixture', bundle: 'test.fixture', path: '/Fixture.app' });

function fixture(asta = false) {
  const calls = [];
  const computer = vue.reactive({
    available: true,
    workspace: 'ws',
    conversation: 'c1',
    info: { enabled: true, approval: makeRequest('one') },
    async act(op, { id, choice, ...rest }) {
      assert.deepEqual(Object.keys(rest), []);
      calls.push([op, id, choice]);
    }
  });
  const { useComputerApproval } = load(source('computer-use/useComputerApproval.ts'), {
    require(name) {
      if (name === 'vue') return vue;
      if (name === '@/stores/computerUse') return { useComputerStore: () => computer };
      throw Error(`Unexpected dependency ${name}`);
    }
  });
  const props = vue.reactive({
    currentHostWorkspaceId: 'ws',
    currentConversationId: 'c1',
    toolApprovals: [],
    approvalPanelCollapsed: true
  });
  const state = {
    props,
    needsHumanDecision,
    useComputerApproval,
    emit: (event) => calls.push(event),
    ref: vue.ref,
    computed: vue.computed,
    skillSlashMenuOpen: vue.ref(false),
    fileAtOpen: vue.ref(false),
    asta: vue.reactive({ snapshot: { workspace_id: 'ws', conversation_id: 'c1' } }),
    slash: vue.ref({ open: false }),
    menu: vue.ref(false)
  };
  const view = load(asta ? astaCode : agentCode, state);
  return { ...state, ...view, computer, calls, ...view.appPermission };
}

test('collapse belongs to the request, survives refresh and never submits a decision', async () => {
  const f = fixture();
  assert.equal(f.approvalExpanded.value, true);
  assert.equal(f.floatingStatusVisible.value, false);
  f.collapse();
  f.computer.info.approval = makeRequest('one');
  assert.equal(f.approvalExpanded.value, false);
  assert.equal(f.approvalRestoreVisible.value, true);
  assert.equal(f.floatingStatusVisible.value, true);
  await f.decide({ id: 'one', choice: 1 });
  assert.deepEqual(f.calls, []);
  f.restore();
  assert.equal(f.application.value.id, 'one');
  assert.equal(f.approvalExpanded.value, true);
  f.collapse();
  f.computer.info.approval = makeRequest('two');
  assert.equal(f.approvalExpanded.value, true);
  assert.equal(f.approvalRestoreVisible.value, false);
  await f.decide({ id: 'one', choice: 2 });
  assert.deepEqual(f.calls, []);
});

test('wrong owner, unavailable, disabled, cancelled, remote and Chat all invalidate old clicks', async () => {
  for (const invalidate of [
    (f) => {
      f.props.currentHostWorkspaceId = 'elsewhere';
    },
    (f) => {
      f.props.currentConversationId = 'c2';
    },
    (f) => {
      f.props.currentConversationId = null;
    },
    (f) => {
      f.computer.available = false;
    },
    (f) => {
      f.computer.info.enabled = false;
    },
    (f) => {
      delete f.computer.info.approval;
    },
    (f) => {
      f.props.projectGitSummary = { remote: true };
    },
    (f) => {
      f.props.chatMode = true;
    }
  ]) {
    const f = fixture();
    f.collapse();
    assert.equal(f.approvalRestoreVisible.value, true);
    invalidate(f);
    assert.equal(f.application.value, null);
    assert.equal(f.approvalRestoreVisible.value, false);
    f.restore();
    assert.equal(f.approvalExpanded.value, false);
    await f.decide({ id: 'one', choice: 2 });
    assert.deepEqual(f.calls, []);
  }
});

test('all three decisions send just the original ID and choice to the desktop', async () => {
  for (const choice of [0, 1, 2]) {
    const f = fixture();
    await f.decide({ id: f.application.value.id, choice });
    assert.deepEqual(f.calls, [['decide', 'one', choice]]);
  }
});

test('duplicate clicks and a late completion cannot override a new pending decision', async () => {
  const f = fixture();
  const pending = [];
  f.computer.act = () => new Promise((resolve) => pending.push(resolve));
  const first = f.decide({ id: 'one', choice: 0 });
  assert.equal(f.application.value.deciding, true);
  await f.decide({ id: 'one', choice: 2 });
  assert.equal(pending.length, 1);
  f.computer.info.approval = makeRequest('two');
  assert.equal(f.application.value.deciding, false);
  const second = f.decide({ id: 'two', choice: 1 });
  assert.equal(pending.length, 2);
  pending[0]();
  await first;
  assert.equal(f.application.value.deciding, true);
  pending[1]();
  await second;
  assert.equal(f.application.value.deciding, false);
});

test('manual approval yields to the app only on collapse or completion and remains reachable', async () => {
  const f = fixture();
  f.props.toolApprovals = [{ approval_id: 'manual', status: 'pending' }];
  f.props.approvalPanelCollapsed = false;
  assert.equal(f.application.value, null);
  assert.equal(f.approvalExpanded.value, true);
  await f.decide({ id: 'one', choice: 1 });
  assert.deepEqual(f.calls, []);
  f.props.approvalPanelCollapsed = true;
  assert.equal(f.application.value.id, 'one');
  f.toggleApprovalPanel();
  assert.equal(f.approvalRestoreVisible.value, true);
  f.toggleApprovalPanel();
  assert.equal(f.approvalExpanded.value, true);
  await f.decide({ id: 'one', choice: 0 });
  delete f.computer.info.approval;
  assert.equal(f.approvalRestoreVisible.value, true);
  f.toggleApprovalPanel();
  assert.deepEqual(f.calls, [['decide', 'one', 0], 'toggle-approval-panel']);
  f.props.approvalPanelCollapsed = false;
  f.computer.info.approval = makeRequest('two');
  assert.equal(f.application.value, null);
  f.props.toolApprovals = [];
  assert.equal(f.application.value.id, 'two');
});

test('automatic review and read-only history are preserved behind application consent', () => {
  const f = fixture();
  f.props.approvalPanelCollapsed = false;
  f.props.toolApprovals = [{ approval_id: 'auto', human_approval_required: false }];
  assert.equal(f.application.value.id, 'one');
  f.props.toolApprovals[0] = { approval_id: 'both', human_decision: 'approved' };
  assert.equal(f.application.value.id, 'one');
  f.props.toolApprovals = [];
  f.props.approvalReviewRecords = [{ id: 'history' }];
  assert.equal(f.application.value.id, 'one');
  delete f.computer.info.approval;
  assert.equal(f.approvalExpanded.value, true);
  assert.equal(f.props.approvalReviewRecords[0].id, 'history');
  f.props.approvalPanelCollapsed = true;
  assert.equal(f.approvalRestoreVisible.value, false);
});

test('Agent quick, slash and file menus release the slot back to the same request', () => {
  const f = fixture();
  for (const [object, key] of [
    [f.props, 'quickMenuOpen'],
    [f.skillSlashMenuOpen, 'value'],
    [f.fileAtOpen, 'value']
  ]) {
    object[key] = true;
    assert.equal(f.approvalExpanded.value, false);
    assert.equal(f.floatingStatusVisible.value, false);
    object[key] = false;
    assert.equal(f.approvalExpanded.value, true);
    assert.equal(f.application.value.id, 'one');
  }
  assert.deepEqual(f.calls, []);
});

test('Asta respects its own conversation, menu, slash picker and pending request', async () => {
  const f = fixture(true);
  assert.equal(f.approvalVisible.value, true);
  f.menu.value = true;
  assert.equal(f.approvalVisible.value, false);
  f.menu.value = false;
  f.collapse();
  f.slash.value.open = true;
  assert.equal(f.approvalVisible.value, false);
  f.slash.value.open = false;
  assert.equal(f.approvalVisible.value && f.collapsed.value, true);
  f.restore();
  f.asta.snapshot.conversation_id = 'other';
  assert.equal(f.approvalVisible.value, false);
  await f.decide({ id: 'one', choice: 1 });
  assert.deepEqual(f.calls, []);
});
