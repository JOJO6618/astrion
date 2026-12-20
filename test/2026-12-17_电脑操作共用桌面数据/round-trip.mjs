// Run local package copies with one synthetic desktop profile. Never launch the installed app.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, readFile, realpath, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { join, resolve, sep } from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { _electron } from 'playwright';
import { previewName } from '../../desktop-electron/src/computer-use/preview-profile.js';

const require = createRequire(import.meta.url);
const asar = require(require.resolve('@electron/asar', { paths: [resolve('desktop-electron')] }));
const root = await realpath(await mkdtemp(resolve('_experiments/cu-mac/shared-desktop-')));
const home = join(root, 'home');
const data = join(home, '.astrion/astrion-desktop');
const profile = join(home, 'Library/Application Support/astrion-desktop-electron');
const workspace = join(home, 'Astrion/Default');
const registry = join(data, 'config/host_workspaces.json');
const settings = join(home, '.astrion/rundata_settings.json');
const env = { ...process.env };
for (const key of Object.keys(env)) {
  if (
    /^(ASTRION_|AGENT_|OPENAI_|ELECTRON_|WEB_|DATA_DIR$|LOGS_DIR$|DEPLOY_CONFIG_DIR$|HOST_WORKSPACES_FILE$)/.test(
      key
    )
  )
    delete env[key];
}
Object.assign(env, {
  HOME: home,
  SHELL: '/bin/sh',
  ASTRION_DESKTOP_SETTINGS_FILE: settings,
  ASTRION_ELECTRON_USER_DATA: profile,
  ASTRION_QUICK_SETTINGS_FILE: join(home, '.astrion/quick-entry.json'),
  ASTRION_QUICK_DISCOVERY_FILE: join(home, '.astrion/quick-entry-gateway.json')
});

async function executable(bundle, name) {
  const app = await realpath(bundle);
  assert(app.startsWith((await realpath('.')) + sep));
  const archive = join(app, 'Contents/Resources/app.asar');
  const meta = JSON.parse(asar.extractFile(archive, 'package.json'));
  assert.equal(meta.productName || meta.name, 'astrion-desktop-electron');
  assert.equal(Boolean(meta.astrionComputerPreview), name === previewName);
  assert(
    asar.extractFile(archive, 'src/main.js').toString().includes('ASTRION_ELECTRON_USER_DATA')
  );
  if (name === previewName) {
    for (const file of ['src/desktop-product.js', 'src/computer-use/preview-profile.js']) {
      assert(
        asar.extractFile(archive, file).equals(await readFile(join('desktop-electron', file)))
      );
    }
  }
  return join(app, 'Contents/MacOS', name);
}

const ordinary = await executable(process.argv[2], 'Astrion');
const preview = await executable(process.argv[3], previewName);
for (const dir of [workspace, profile, join(data, 'config')]) await mkdir(dir, { recursive: true });
await writeFile(settings, JSON.stringify({ data_root: data }));
await writeFile(
  registry,
  JSON.stringify({
    default_workspace_id: 'default',
    workspaces: [{ workspace_id: 'default', path: workspace, label: 'Shared fixture' }]
  })
);
await writeFile(
  join(data, 'config/custom_models.json'),
  JSON.stringify({
    models: [
      {
        model_name: 'fixture',
        model_id: 'fixture',
        url: 'http://127.0.0.1:1/v1',
        apikey: 'fixture'
      }
    ]
  })
);

async function checkContention(other) {
  const child = spawn(other, [], { env, stdio: 'ignore' });
  try {
    const [code, signal] = await once(child, 'exit', { signal: AbortSignal.timeout(10000) });
    assert.equal(signal, null);
    assert.equal(code, 0);
  } finally {
    if (child.exitCode === null && !child.signalCode) child.kill('SIGTERM');
  }
}

async function run(executablePath, prior, contender) {
  const electron = await _electron.launch({ executablePath, env, timeout: 25000 });
  try {
    const identity = await electron.evaluate(({ app }) => ({
      name: app.getName(),
      profile: app.getPath('userData'),
      session: app.getPath('sessionData'),
      settings: process.env.ASTRION_DESKTOP_SETTINGS_FILE,
      override: Boolean(
        process.env.ASTRION_COMPUTER_PREVIEW_ROOT || process.env.ASTRION_DESKTOP_DATA_ROOT
      )
    }));
    assert.equal(identity.name, executablePath === preview ? previewName : 'Astrion');
    assert.equal(identity.profile, profile);
    assert.equal(identity.session, profile);
    assert.equal(identity.settings, settings);
    assert.equal(identity.override, false);
    const context = electron.context();
    let origin;
    for (let i = 0; i < 180 && !origin; i++) {
      const page = context
        .pages()
        .find((p) => /^http:\/\/127\.0\.0\.1:\d+\/(new|chrome|c\/)/.test(p.url()));
      if (page) origin = new URL(page.url()).origin;
      else await wait(100);
    }
    assert(origin, 'No managed page on the isolated desktop');
    const request = async (url, body) => {
      const options = { headers: { 'x-astrion-workspace-id': 'default' } };
      if (body) {
        const csrf = await (await context.request.get(origin + '/api/csrf-token')).json();
        Object.assign(options.headers, { origin, 'x-csrf-token': csrf.token });
        options.data = body;
      }
      const response = await context.request[body ? 'post' : 'get'](origin + url, options);
      const payload = await response.json();
      assert(response.ok(), `${url} ${response.status()} ${payload.error || ''}`);
      return payload.data || payload;
    };
    const catalog = await request('/api/host/workspaces');
    assert.equal(catalog.workspaces[0].path, workspace);
    if (contender) await checkContention(contender);
    for (const id of prior) {
      const info = await request(`/api/conversations/${id}/metadata?workspace_id=default`);
      assert.equal(info.id, id);
    }
    console.log(
      identity.name,
      'read previous conversations',
      prior.length,
      'contender rejected',
      !!contender
    );
    if (prior.length === 2) return;
    const created = await request('/api/conversations?workspace_id=default', {
      settings: {
        model_key: 'fixture',
        work_mode: 'execute',
        permission_mode: 'approval',
        execution_mode: 'sandbox',
        network_permission: 'restricted',
        run_mode: 'fast',
        thinking_mode: false,
        reasoning_effort: null
      }
    });
    assert(created.conversation_id);
    prior.push(created.conversation_id);
  } finally {
    await electron.close();
  }
}

const ids = [];
await run(ordinary, ids, preview);
await run(preview, ids, ordinary);
assert.equal(new Set(ids).size, 2);
await run(ordinary, ids);
console.log('Shared synthetic desktop round trip PASSED');
