import { onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue';
import { isViewVisible, onViewVisibilityChange } from '@/app/methods/ui/viewVisibility';
import { t } from '@/locales';
import { shortcutFor, shortcutLabel, type SpeechEvent, type SpeechTarget } from './speechBridge';

interface Options {
  identity: () => string;
  blocked: () => boolean;
  editor: () => HTMLElement | null | undefined;
  capture: () => SpeechTarget | null;
  notify: (message: string) => void;
}

export function useVoiceInput(options: Options) {
  const bridge = window.astrionSpeech;
  const enabled = ref(false),
    shortcut = ref('Fn');
  const phase = ref<'idle' | 'starting' | 'recording' | 'finishing'>('idle');
  const level = ref(0),
    seconds = ref(0),
    before = ref(''),
    after = ref(''),
    live = ref('');
  let target: SpeechTarget | null = null;
  let id = '',
    scope = '',
    holding = '',
    composing = false,
    disposed = false;
  let pressed = '',
    holdTimer = 0,
    ticker = 0,
    revision = 0;
  let unsubscribe: (() => void) | undefined, visibility: (() => void) | undefined;

  function complete(text = '', restore = true) {
    const selection = target;
    target = null;
    id = holding = '';
    phase.value = 'idle';
    window.clearInterval(ticker);
    seconds.value = level.value = 0;
    live.value = before.value = after.value = '';
    if (restore && !disposed && scope === options.identity()) selection?.apply(text);
  }
  function problem(code: string, text = '') {
    complete(text);
    if (code !== 'cancelled') options.notify(t(`speech.errors.${code}`));
  }
  async function command(type: 'start' | 'stop') {
    const token = id;
    try {
      const response = await bridge!.request(type, token);
      if (id === token && response.error) problem(response.error);
    } catch {
      if (id === token) {
        cancel(false);
        options.notify(t('speech.errors.unavailable'));
      }
    }
  }
  function start(key = '') {
    if (!bridge || !enabled.value || id || composing || options.blocked() || !isViewVisible())
      return;
    target = options.capture();
    if (!target) return;
    scope = options.identity();
    before.value = target.before;
    after.value = target.after;
    holding = key;
    id = crypto.randomUUID();
    phase.value = 'starting';
    void command('start');
  }
  function confirm() {
    if (phase.value !== 'recording') return;
    phase.value = 'finishing';
    window.clearInterval(ticker);
    void command('stop');
  }
  function cancel(restore = true) {
    window.clearTimeout(holdTimer);
    pressed = '';
    if (!id) return;
    const token = id;
    complete('', restore);
    void bridge?.request('cancel', token).catch(() => undefined);
  }
  function canHold() {
    const editor = options.editor();
    const focused = document.activeElement;
    return (
      editor?.isConnected &&
      editor.getClientRects().length &&
      document.hasFocus() &&
      !document.querySelector('[aria-modal="true"], dialog[open]') &&
      (!focused ||
        focused === document.body ||
        editor.contains(focused) ||
        !focused.matches('input,textarea,select,[contenteditable=true], [role=textbox]'))
    );
  }
  function press(key: string) {
    if (key !== shortcut.value || !enabled.value || pressed || id || !canHold()) return;
    if (composing || options.blocked() || !isViewVisible()) return;
    pressed = key;
    holdTimer = window.setTimeout(() => {
      if (pressed === key && canHold()) start(key);
    }, 350);
  }
  function release() {
    window.clearTimeout(holdTimer);
    pressed = '';
    if (!holding) return;
    holding = '';
    if (phase.value === 'starting') cancel(false);
    else confirm();
  }
  function receive(event: SpeechEvent) {
    if (disposed) return;
    if (event.type === 'preferences') {
      revision++;
      cancel(false);
      enabled.value = event.preferences.enabled;
      shortcut.value = event.preferences.shortcut;
      return;
    }
    if (event.type === 'fn-down') return press('Fn');
    if (event.type === 'fn-up' || event.type === 'fn-interrupt') {
      if (pressed === 'Fn') release();
      return;
    }
    if (!('id' in event) || !id || event.id !== id) return;
    if (scope !== options.identity() || options.blocked()) return cancel(false);
    switch (event.type) {
      case 'listening': {
        phase.value = 'recording';
        const began = performance.now();
        ticker = window.setInterval(() => {
          seconds.value = Math.min(60, Math.floor((performance.now() - began) / 1000));
          if (seconds.value === 60) confirm();
        }, 200);
        break;
      }
      case 'level':
        level.value = event.value;
        break;
      case 'partial':
        live.value = event.text;
        break;
      case 'finishing':
        phase.value = 'finishing';
        window.clearInterval(ticker);
        break;
      case 'cancelled':
        complete('', false);
        break;
      case 'final':
        complete(event.text);
        break;
      case 'error':
        problem(event.code, event.text || live.value);
        break;
    }
  }
  let consumed = '';
  function keydown(e: KeyboardEvent) {
    if (e.isComposing || composing || e.keyCode === 229) return;
    if ((id || (e.repeat && e.key === consumed)) && (e.key === 'Enter' || e.key === 'Escape')) {
      consumed = e.key;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (!e.repeat) {
        if (e.key === 'Escape' || (e.target as HTMLElement)?.closest?.('[data-voice-cancel]'))
          cancel();
        else confirm();
      }
      return;
    }
    if (!enabled.value || shortcut.value === 'Fn') return;
    const key = shortcutFor(e);
    if (key !== shortcut.value) {
      if (pressed && !holding) release();
      return;
    }
    if (!e.repeat) press(key);
    if (pressed && (key.includes('+') || /^F\d/.test(key))) {
      e.preventDefault();
      e.stopImmediatePropagation();
    }
  }
  function keyup(e: KeyboardEvent) {
    if (consumed === e.key) consumed = '';
    if (!pressed) return;
    const keys = pressed.split('+');
    if (keys.includes(e.code) || keys.includes(e.key === 'Control' ? 'Ctrl' : e.key)) release();
  }
  function imeStart() {
    composing = true;
  }
  function imeEnd() {
    composing = false;
  }
  function hide() {
    composing = false;
    cancel(false);
  }
  function blur() {
    consumed = '';
    composing = false;
    release();
  }
  const handlers = {
    keydown,
    keyup,
    compositionstart: imeStart,
    compositionend: imeEnd,
    pagehide: hide,
    blur
  };
  if (bridge) {
    watch([options.identity, options.blocked], hide, { flush: 'sync' });
    onMounted(() => {
      unsubscribe = bridge.listen(receive);
      visibility = onViewVisibilityChange((visible) => {
        if (!visible) hide();
      });
      void bridge
        .request('preferences')
        .then(({ preferences }) => {
          if (disposed || revision) return;
          enabled.value = preferences.enabled;
          shortcut.value = preferences.shortcut;
        })
        .catch(() => {
          enabled.value = false;
        });
      for (const [name, listener] of Object.entries(handlers))
        window.addEventListener(name, listener as EventListener, name !== 'blur');
    });
    onBeforeUnmount(() => {
      disposed = true;
      hide();
      unsubscribe?.();
      visibility?.();
      for (const [name, listener] of Object.entries(handlers))
        window.removeEventListener(name, listener as EventListener, name !== 'blur');
    });
  }
  return reactive({
    enabled,
    phase,
    live,
    level,
    before,
    after,
    get active() {
      return phase.value !== 'idle';
    },
    get shortcut() {
      return shortcutLabel(shortcut.value);
    },
    get disabled() {
      return options.blocked();
    },
    get time() {
      return seconds.value === 60 ? '01:00' : `00:${String(seconds.value).padStart(2, '0')}`;
    },
    start,
    confirm,
    cancel
  });
}
export type VoiceInput = ReturnType<typeof useVoiceInput>;
