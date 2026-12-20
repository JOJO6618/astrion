// The test never registers a start menu entry. Only a freshly compiled test exe is launchable.
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { Platform } from '../../desktop-electron/src/computer-use/platform.js';
import { Controller } from '../../desktop-electron/src/computer-use/controller.js';
import { Policy, identity } from '../../desktop-electron/src/computer-use/policy.js';
import { buildCatalog } from '../../desktop-electron/src/computer-use/windows-apps.js';

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'astrion-launch-'));
const program = path.join(dir, 'Test Entry.exe');
const link = path.join(dir, 'Sample.lnk');
const info = { workspace: 'launch-test', conversation: 'isolated', readonly: false };
const key = identity(info);
const platform = new Platform(
  path.resolve(process.argv[2] || 'desktop-electron/.cache/computer-use')
);
const policy = new Policy(path.join(dir, 'policy.json'), async (target) =>
  target.path.toLowerCase() === fs.realpathSync.native(program).toLowerCase() ? 1 : 0
);
policy.data.sessions[key] = { enabled: true };
const d = new Controller(platform, policy, { update() {} });
const s = d.get(key);
try {
  const src = path.join(dir, 'Marker.cs');
  fs.writeFileSync(
    src,
    `using System;
using System.IO;
using System.Windows.Forms;
class Marker {
 [STAThread] static void Main(string[] args) {
   string root=AppDomain.CurrentDomain.BaseDirectory;
   File.WriteAllText(Path.Combine(root,"result.txt"),String.Join(" ",args)+"\\n"+Environment.CurrentDirectory);
   var form=new Form {Text="Astrion isolated launch test"};
   var timer=new Timer {Interval=10000};
   timer.Tick+=delegate {form.Close();};timer.Start();Application.Run(form);
 }
}`
  );
  execFileSync('C:/Windows/Microsoft.NET/Framework64/v4.0.30319/csc.exe', [
    '/nologo',
    '/target:winexe',
    '/r:System.Windows.Forms.dll',
    '/out:' + program,
    src
  ]);
  execFileSync('python', [
    '-B',
    '-c',
    `import win32com.client as c,sys
l=c.Dispatch('WScript.Shell').CreateShortcut(sys.argv[1]);l.TargetPath=sys.argv[2];l.WorkingDirectory=sys.argv[3];l.Arguments='--entry=two';l.Save()`,
    link,
    program,
    dir
  ]);
  const real = fs.realpathSync.native(program);
  const links = [
    {
      link,
      source: 'fixture',
      exists: true,
      name: 'Sample',
      path: real,
      cwd: path.dirname(real),
      args: '--entry=two'
    }
  ];
  const rows = buildCatalog([], { links }, { apps: [] });
  assert.ok(rows[0].launchable);
  s.catalog = { rows, until: Date.now() + 90000, errors: [], cursors: new Map() };
  const launch = async () =>
    d.call({
      ...info,
      id: 'launch',
      request: { action: 'launch_app', arguments: { launch_ref: rows[0].launch_ref } }
    });
  const result = await launch();
  assert.ok(
    result.success && result.verified && result.windows.length,
    `${result.code} ${result.reason} ${result.error}`
  );
  const [arg, cwd] = fs.readFileSync(path.join(dir, 'result.txt'), 'utf8').split('\n');
  assert.equal(arg, '--entry=two');
  assert.equal(fs.realpathSync.native(cwd), fs.realpathSync.native(dir));
  fs.appendFileSync(link, 'changed');
  assert.equal((await launch()).code, 'launch_entry_changed');
  console.log('verified arguments, working directory, real window, replaced link refusal');
  const w = result.windows[0];
  const closed = await d.call({
    ...info,
    id: 'close',
    request: {
      action: 'control_window',
      arguments: { window_ref: w.window_ref, operation: 'close' }
    }
  });
  assert.ok(closed.success);
} finally {
  platform.close(key);
  fs.rmSync(dir, { recursive: true, force: true, maxRetries: 15, retryDelay: 100 });
}
