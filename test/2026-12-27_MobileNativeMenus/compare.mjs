// Produce a stand-alone viewer from two independent xcresult attachment exports.
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';

const [light,dark,destination] = process.argv.slice(2);
const labels = {
  top:'顶栏与输入框', options:'右上角菜单', plus:'添加附件',
  reply:'回复操作', sidebar:'侧栏背景', title:'长按对话标题',
  mode:'对话模式', message:'长按正文', typing:'输入与键盘',
  action:'聊天内查找', appearance:'外观', language:'语言',
};
function capture(dir) {
  const results = JSON.parse(readFileSync(join(dir,'manifest.json'),'utf8'));
  const frames = {};
  for (const row of results.flatMap(r => r.attachments)) {
    const key = row.suggestedHumanReadableName.split('_')[0];
    if (!Object.hasOwn(labels,key) || row.isAssociatedWithFailure) continue;
    assert.equal(frames[key],undefined);
    const png = readFileSync(join(dir,row.exportedFileName));
    assert.equal(png.subarray(1,4).toString(),'PNG');
    assert.equal(png.readUInt32BE(16),1206);
    assert.equal(png.readUInt32BE(20),2622);
    frames[key]='data:image/png;base64,'+png.toString('base64');
  }
  assert.deepEqual(Object.keys(frames).sort(),Object.keys(labels).sort());
  return frames;
}
const images=[capture(light),capture(dark)];
const html=`<!doctype html>
<html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Astrion Remote · iOS 核对</title>
<style>
:root{color-scheme:light dark;font:15px/1.5 -apple-system,BlinkMacSystemFont,sans-serif;background:light-dark(#f0f1f3,#262629);color:light-dark(#18191c,#f7f8fa)}
body{margin:0 auto;padding:30px 20px;max-width:1070px}
main{display:grid;grid-template-columns:220px 1fr;gap:20px}
h1{font-size:21px;letter-spacing:-.4px;margin:0}
p,figcaption{color:light-dark(#5a606b,#a7aab5);font-size:13px;margin:5px 0 14px}
nav{display:flex;flex-direction:column;gap:2px}
button{color:inherit;cursor:pointer;background:transparent;font:inherit;border:0;border-radius:10px;padding:10px 12px;text-align:left;white-space:nowrap}
button[aria-pressed=true]{background:light-dark(white,#454650);font-weight:600}
button:hover{box-shadow:inset 0 0 0 1px #8885}
section{display:flex;justify-content:center;gap:18px}
figure{margin:0;text-align:center;flex:0 1 50%;min-width:0}
img{width:100%;max-height:calc(100dvh - 115px);aspect-ratio:1206/2622;object-fit:contain;display:block;margin:auto}
figcaption{margin:0 0 10px}
@media(max-width:750px){main{display:block}nav{flex-direction:row;overflow:auto;padding-bottom:10px}section{gap:10px}body{padding:14px 10px}}
</style>
<main><header>
<h1>Astrion Remote</h1>
<p>1.1.2 · iOS 26 模拟器<br>浅色与深色对照</p>
<nav aria-label="场景"></nav>
<p>左右键切换场景。点击画面查看原尺寸截图。</p>
</header>
<section><figure><figcaption>浅色</figcaption><a download><img></a></figure>
<figure><figcaption>深色</figcaption><a download><img></a></figure></section></main>
<script>
const labels=${JSON.stringify(labels)}, images=${JSON.stringify(images)};
const keys=Object.keys(labels),nav=document.querySelector('nav');
let idx=0;
function select(i){
  idx=(i+keys.length)%keys.length;
  const key=keys[idx];
  [...nav.children].forEach((el,n)=>el.setAttribute('aria-pressed',n===idx));
  nav.children[idx].scrollIntoView({block:'nearest',inline:'nearest'});
  document.querySelectorAll('img').forEach((el,n)=>{
    el.src=el.parentElement.href=images[n][key];
    el.alt=labels[key]+(n?' · 深色':' · 浅色');
    el.parentElement.download=el.alt+'.png';
  });
}
keys.forEach((key,n)=>{
  const button=document.createElement('button');
  button.textContent=labels[key];button.onclick=()=>select(n);
  nav.append(button);
});
window.addEventListener('keydown',e=>{
  if(e.key==='ArrowLeft'||e.key==='ArrowRight'){e.preventDefault();select(idx+(e.key==='ArrowLeft'?-1:1));}
});
select(0);
</script></html>`;
new Function(html.split('<script>')[1].split('</script>')[0]);
writeFileSync(destination,html);
console.log('12 matching scenes, 24 original PNG frames.');
