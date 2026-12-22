import { nextTick } from 'vue';

export interface SpeechPreferences {
  enabled: boolean;
  local: boolean;
  language: string;
  shortcut: string;
}
export interface SpeechInfo {
  preferences: SpeechPreferences;
  languages: string[];
  system: string;
  local: boolean;
  speech: number;
  microphone: number;
  declared: boolean;
  error?: string;
}
export type SpeechEvent =
  | { type: 'preferences'; preferences: SpeechPreferences }
  | { type: 'fn-down' | 'fn-up' | 'fn-interrupt' }
  | { id: string; type: 'listening' | 'finishing' | 'cancelled' }
  | { id: string; type: 'level'; value: number }
  | { id: string; type: 'partial' | 'final'; text: string }
  | { id: string; type: 'error'; code: string; text: string };
interface SpeechBridge {
  request(type: 'preferences'): Promise<{ preferences: SpeechPreferences }>;
  request(type: 'info' | 'configure', patch?: Partial<SpeechPreferences>): Promise<SpeechInfo>;
  request(type: 'start' | 'stop' | 'cancel', id: string): Promise<{ error?: string }>;
  request(type: 'privacy', value: 'microphone' | 'speech'): Promise<void>;
  request(type: 'authorize', value: 'microphone' | 'speech'): Promise<{ error?: string }>;
  listen(listener: (event: SpeechEvent) => void): () => void;
}
declare global {
  interface Window {
    astrionSpeech?: SpeechBridge;
  }
}

export function shortcutFor(e: KeyboardEvent): string {
  if (/^(Alt|Control|Meta|Shift)(Left|Right)$/.test(e.code)) return e.code;
  if (/^F([1-9]|1[0-9]|20)$/.test(e.code)) return e.code;
  if (!(e.altKey || e.ctrlKey || e.metaKey) || !/^(Key[A-Z]|Digit[0-9]|Space)$/.test(e.code))
    return '';
  return [
    e.ctrlKey && 'Ctrl',
    e.altKey && 'Alt',
    e.shiftKey && 'Shift',
    e.metaKey && 'Meta',
    e.code
  ]
    .filter(Boolean)
    .join('+');
}
export function shortcutLabel(key: string): string {
  return key
    .replace('Control', 'Ctrl')
    .replace('Meta', '⌘')
    .replace('Alt', '⌥')
    .replace('Shift', '⇧')
    .replace('Ctrl', '⌃')
    .replace('Right', ' R')
    .replace('Left', ' L')
    .replace(/Key|Digit/g, '')
    .replace(/\+/g, ' ');
}

export interface SpeechTarget {
  before: string;
  after: string;
  apply: (text: string) => void;
}

// The live transcript never touches the saved draft. Commit once to the original selection.
export function textareaTarget(
  input: HTMLTextAreaElement | undefined,
  read: () => string,
  write: (text: string) => void
): SpeechTarget | null {
  if (!input || input.disabled || input.value !== read()) return null;
  const { selectionStart: from, selectionEnd: to, value } = input;
  const before = value.slice(0, from),
    after = value.slice(to);
  return {
    before,
    after,
    apply(text) {
      if (!input.isConnected || read() !== value) return;
      const updated = text ? before + text + after : value;
      if (text) write(updated);
      void nextTick(() => {
        if (!input.isConnected || input.value !== updated) return;
        input.focus({ preventScroll: true });
        input.setSelectionRange(text ? from + text.length : from, text ? from + text.length : to);
      });
    }
  };
}
