const assert = require('node:assert/strict');
const test = require('node:test');
const { compile, locale, noop } = require('../2026-10-07_运行对话快照/ts_fixture.cjs');
const base = 'static/src/app/methods/';

function fixture() {
  const input = compile('static/src/stores/input.ts', {
    pinia: { defineStore: (_, options) => ({ ...options.state(), ...options.actions }) }
  }).useInputStore;
  const shared = {
    '@/locales': locale,
    './shared': { extractSkillRefsFromMessage: () => [] },
    '../../../stores/policy': { usePolicyStore: () => ({}) },
    '../../../stores/asta': {},
    '../../../stores/model': { useModelStore: () => ({ currentModel: { key: 'text' } }) }
  };
  const { sendMethods } = compile(base + 'message/send.ts', {
    ...shared,
    '../common': {}, './ownership': {}, './controls': {}, '../conversation/session': {},
    '../ui/newConversation': { captureNewConversationSettings: () => ({ model_key: 'text' }) },
    '../../../stores/preview': { usePreviewStore: () => ({ resetAutoOpen: noop }) },
    './firstMessage': { sendFirstMessage: (_, session, draft, text, images, videos) => ({images, videos}) }
  });
  return {
    ...input,
    ...sendMethods,
    ...compile(base + 'upload/drag.ts', shared).dragMethods,
    ...compile(base + 'upload/process.ts', shared).processMethods,
    isConnected: true,
    captureComposerDraftSubmission: noop,
    uiPushToast: (toast) => assert.fail(JSON.stringify(toast)),
    inputAddSelectedImage: input.addSelectedImage,
    inputAddSelectedVideo: input.addSelectedVideo,
    uploadBatchFiles: async files => files.map(file => ({path: file.name}))
  };
}

test('mixed drag, repeated picker and first submission retain all media on a text model', async () => {
  const host = fixture();
  const pictures = Array.from({length: 10}, (_, i) => ({name: `${i}.png`}));
  await host.processDroppedFiles([{name:'first.mp4'}, ...pictures, {name:'second.mov'}]);
  await host.handleLocalVideoFiles([{name:'third.webm'}, {name:'fourth.mp4'}]);
  const {images, videos} = await host.sendMessageInSession({}, {});
  host.clearSelectedImages();
  host.clearSelectedVideos();
  assert.deepEqual([...images], pictures.map(f => f.name));
  assert.deepEqual([...videos], ['first.mp4', 'second.mov', 'third.webm', 'fourth.mp4']);
  host.setSelectedImages(images);
  host.setSelectedVideos(videos);
  assert.equal(host.selectedImages.length, 10);
  assert.equal(host.selectedVideos.length, 4);
});
