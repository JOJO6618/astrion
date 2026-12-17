import type { ObjectDirective } from 'vue';

// A changing paragraph or list can contain completed cards. Compare the two sanitized
// sources, since the live DOM already contains mounted Vue apps, iframes and KaTeX.
const durable =
  'show_image,show_file,show_html,img,pre,table,.math-inline,.math-block,.md-citation-chip,a[data-download]';

function parse(html: string) {
  const template = document.createElement('template');
  template.innerHTML = html;
  return template.content;
}

function sameShell(a: Element, b: Element) {
  return (
    a.localName === b.localName &&
    a.namespaceURI === b.namespaceURI &&
    a.attributes.length === b.attributes.length &&
    Array.from(a.attributes).every((attr) => b.getAttribute(attr.name) === attr.value)
  );
}

/** Keep the unchanged prefix in place, including inside a still-growing ancestor.
 * Moving even an identical iframe through a fragment would reload its document. */
function patchTail(live: Element, before: ParentNode, after: ParentNode) {
  const oldNodes = Array.from(before.childNodes);
  const newNodes = Array.from(after.childNodes);
  // Stream reveal splits text nodes into temporary spans. Only original elements
  // are reliable anchors for cutting the live suffix.
  const elements = Array.from(live.children).filter((el) => !el.hasAttribute('data-stream-reveal'));
  let index = 0;
  let start = 0;
  let anchor: Element | undefined;
  for (let i = 0; i < oldNodes.length && i < newNodes.length; i++) {
    const old = oldNodes[i];
    const next = newNodes[i];
    if (!(old instanceof Element) || !(next instanceof Element)) {
      if (!old.isEqualNode(next)) break;
      continue;
    }
    const child = elements[index++];
    if (!child || child.localName !== old.localName || !sameShell(old, next)) break;
    if (!old.isEqualNode(next)) {
      if (old.matches(durable) || !old.querySelector(durable)) break;
      patchTail(child, old, next);
    }
    anchor = child;
    start = i + 1;
  }
  while (live.lastChild && live.lastChild !== anchor) live.lastChild.remove();
  for (let i = start; i < newNodes.length; i++) live.appendChild(newNodes[i]);
}

/** Only for sanitized output of the Markdown pipeline. Never pass raw model text. */
export const vMarkdownHtml: ObjectDirective<HTMLElement, string> = {
  beforeMount(el, { value }) {
    el.innerHTML = value;
  },
  beforeUpdate(el, { value, oldValue }) {
    if (value === oldValue) return;
    if (oldValue && el.querySelector(durable)) {
      patchTail(el, parse(oldValue), parse(value));
    } else {
      el.innerHTML = value;
    }
  }
};
