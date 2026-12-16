import { nextTick } from 'vue';
import type { Editor } from '@tiptap/vue-3';
import type { SpeechTarget } from '@/composables/speechBridge';

/** Keep the original document and mention nodes intact throughout dictation. */
export function richTextTarget(instance: Editor, restoreFocus: () => void): SpeechTarget {
  const { doc, selection } = instance.state;
  const { from, to } = selection;
  const preview = (start: number, end: number) =>
    doc.textBetween(start, end, '\n', (node) =>
      node.type.name === 'hardBreak' ? '\n' : String(node.attrs.label || node.attrs.id || '')
    );
  return {
    before: preview(0, from),
    after: preview(to, doc.content.size),
    apply(text) {
      if (instance.isDestroyed || !instance.isEditable || !instance.state.doc.eq(doc)) return;
      const tr = instance.state.tr;
      tr.setSelection(selection.map(tr.doc, tr.mapping));
      if (text) tr.insertText(text);
      instance.view.dispatch(tr);
      void nextTick(restoreFocus);
    }
  };
}
