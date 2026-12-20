import test from 'node:test';
import assert from 'node:assert/strict';
import {catalog, packagedId, search, stillMatches} from './catalog.mjs';

const raw = {name:'Windows 记事本', bundle_id:'Example_abc', launch_path:'shell:AppsFolder\\Example_abc!Editor'};
const item = {id:'Example_abc!Editor', name:'记事本', exe:'Notepad.exe'};
const link = {name:'游戏', path:'C:\\One\\launch.exe', link:'C:\\Links\\game.lnk', args:'--game', cwd:'C:\\One',
  source:'Programs', exists:true, fileId:'1', targetId:'2'};
const build = (links=[], start=[item], manifest=start) => catalog([raw], {links, start, folder:[], manifest});

test('search by localized name, exe and full AUMID without running windows', () => {
  const rows = build();
  const refs = ['记事本','notepad','NOTEPAD.EXE',item.id].map((q) => search(rows,q).page[0].ref);
  assert.equal(new Set(refs).size, 1);
  assert.equal(search(rows,'notepad').page[0].eligible, true);
});
test('package family and shell route must agree', () => {
  for (const launch_path of ['shell:AppsFolder\\Other!Editor',raw.launch_path+' /arg','cmd.exe']) {
    assert.equal(packagedId({...raw,launch_path}), null);
  }
  assert.equal(search(build([],[],[item]),'记事本').page[0].eligible, false);
  assert.equal(search(build([],[item],[]),'记事本').page[0].eligible, false);
});
test('application IDs in one package remain distinct', () => {
  assert.equal(search(build([], [item, {...item,id:'Example_abc!Print'}]),'example_abc').total, 2);
});
test('distinct shortcuts and duplicate executable names are independently addressable', () => {
  const rows = build([link, {...link, link:'C:\\Links\\b.lnk',args:'--editor'},
    {...link, link:'C:\\Links\\c.lnk',path:'D:\\Two\\launch.exe'}]);
  const result = search(rows,'launch.exe');
  assert.equal(new Set(result.page.map((x) => x.ref)).size, 3);
  assert.doesNotMatch(JSON.stringify(result),/--game|--editor|Links/);
  assert.equal(search(rows,'launch.exe',0,2).next, 2);
  assert.equal(search(rows,'launch.exe',2,2).next, null);
});
test('maintenance and stale shortcuts are separate from normal candidates', () => {
  const rows = build([{...link,link:'u',name:'卸载游戏'}, {...link,link:'s',exists:false}, link]);
  const page = search(rows,'游戏').page;
  assert.deepEqual(page.map((x) => x.eligible), [true,false,false]);
  assert.equal(page[2].kind, 'maintenance');
});
test('re-resolve every bound field, including replacement at the same path', () => {
  assert.ok(stillMatches(link,{...link}));
  for (const k of ['fileId','targetId','args','cwd','path','link','source']) {
    assert.equal(stillMatches(link,{...link,[k]:'changed'}),false);
  }
  assert.equal(stillMatches(link,{...link,exists:false}),false);
  assert.equal(stillMatches(link,null),false);
});
test('a new inventory does not silently reuse a previous reference', () => {
  assert.notEqual(search(build(),'记事本').page[0].ref,search(build(),'记事本').page[0].ref);
});
