import assert from 'node:assert/strict';
import test from 'node:test';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { parse, compileScript } from '@vue/compiler-sfc';
import ts from 'typescript';
import * as vue from 'vue';

// Use Vue's renderer with an in-memory host. Decode and device playback are
// measured separately from component visibility, selection and cancellation.
test('desktop video waits for visibility, reads only cover, then plays the selected source', async () => {
  const filename = 'static/src/components/ui/VideoAttachment.vue';
  const { descriptor } = parse(readFileSync(filename, 'utf8'), { filename });
  const script = compileScript(descriptor, { id: 'attachment', inlineTemplate: true });
  const js = ts.transpileModule(script.content, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 }
  }).outputText;
  const exports = {};
  const requests = [];
  let reveal;
  runInNewContext(js, {
    exports,
    AbortController,
    require: (id) => (id === 'vue' ? vue : { default: () => null }),
    IntersectionObserver: class {
      constructor(callback) {
        reveal = () => callback([{ isIntersecting: true }]);
      }
      observe() {}
      disconnect() {}
    },
    fetch: async (src, options) => {
      requests.push({ src, ...options });
      return Response.json({ seconds: 65, jpeg: 'AQID' });
    }
  });
  const nodes = [];
  function node(tag) {
    const item = {
      tag,
      style: {},
      children: [],
      showModal() {
        this.open = true;
      },
      close() {
        this.open = false;
      },
      pause() {
        this.playing = false;
      },
      load() {},
      async play() {
        this.playing = true;
      },
      removeAttribute(key) {
        delete this[key];
      }
    };
    nodes.push(item);
    return item;
  }
  const body = node('body');
  const renderer = vue.createRenderer({
    createElement: node,
    createText: () => node('text'),
    createComment: () => node('comment'),
    setText: (n, text) => {
      n.text = text;
    },
    setElementText: (n, text) => {
      n.text = text;
    },
    insert: (n, parent, anchor) => {
      n.parent = parent;
      const i = parent.children.indexOf(anchor);
      parent.children.splice(i < 0 ? parent.children.length : i, 0, n);
    },
    remove: (n) => {
      n.parent.children = n.parent.children.filter((child) => child !== n);
    },
    parentNode: (n) => n.parent,
    nextSibling: (n) => n.parent.children[n.parent.children.indexOf(n) + 1] ?? null,
    querySelector: () => body,
    patchProp: (n, name, old, value) => {
      n[name] = value;
    }
  });
  const source = vue.ref('/api/chat/media/one');
  const app = renderer.createApp({ render: () => vue.h(exports.default, { src: source.value }) });
  app.config.globalProperties.$t = (key) => key;
  app.mount(node('root'));
  await vue.nextTick();
  const player = nodes.find((n) => n.tag === 'video');
  const dialog = nodes.find((n) => n.tag === 'dialog');
  assert.equal(requests.length, 0);
  await reveal();
  await vue.nextTick();
  assert.equal(requests.length, 1);
  assert.equal(requests[0].headers.Range, 'bytes=0-0');
  assert.equal(requests[0].headers['X-Requested-With'], 'Astrion-Video-Cover-1');
  assert.equal(player.src, undefined);
  assert.equal(nodes.find((n) => n.tag === 'img').src, 'data:image/jpeg;base64,AQID');
  assert.ok(nodes.some((n) => n.text === '1:05'));
  nodes.find((n) => n.class === 'video-tile').onClick({ stopPropagation() {} });
  assert.equal(dialog.open, true);
  assert.equal(player.src, source.value);
  assert.equal(player.playing, true);
  source.value = '/api/conversations/media/two?workspace_id=two';
  await vue.nextTick();
  assert.equal(requests[0].signal.aborted, true);
  assert.equal(player.playing, false);
  assert.equal(player.src, undefined);
  assert.equal(dialog.open, false);
  await reveal();
  assert.equal(requests[1].src, source.value);
  app.unmount();
});
