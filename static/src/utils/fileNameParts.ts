/// <reference lib="es2022.intl" />

const graphemes = typeof Intl.Segmenter === 'function' ? new Intl.Segmenter() : null;
const compoundExtension = /\.(?:tar\.(?:gz|bz2|xz|zst|lz|lzma|br)|d\.[cm]?ts)$/i;

/** Keep the original text intact. Only the leading span is allowed to ellipsize. */
export function fileNameParts(value: string) {
  const start = Math.max(value.lastIndexOf('/'), value.lastIndexOf('\\')) + 1;
  const name = value.slice(start);
  const dot = name.match(compoundExtension)?.index ?? name.lastIndexOf('.');
  const end = dot > 0 && dot < name.length - 1 ? dot : name.length;
  const stem = name.slice(0, end);
  const units = graphemes
    ? Array.from(graphemes.segment(stem), (part) => part.segment)
    : Array.from(stem);
  const tail = units.slice(-3).join('');
  return { head: value.slice(0, start + end - tail.length), tail, extension: name.slice(end) };
}
