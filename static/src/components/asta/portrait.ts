import { createActor } from './actor/renderer';
import type { AstaAppearance } from '@/stores/asta';
const cache = new Map<string, string>();
// Index == uMat in the shader: 0 fabric, 1 clay, 2 gloss, 3 plush.
const materials = ['fabric', 'clay', 'gloss', 'plush'];
const palettes = ['apricot', 'cream', 'lilac', 'mint', 'sky', 'ink'];
/** Render once per appearance; cards and tabs never keep an animation loop alive. */
export function portraitFor(appearance: AstaAppearance): string {
  const key = JSON.stringify(appearance);
  const saved = cache.get(key);
  if (saved) return saved;
  const canvas = document.createElement('canvas');
  Object.assign(canvas.style, { position: 'absolute', left: '-10000px', width: '156px', height: '100px', visibility: 'hidden', pointerEvents: 'none' });
  document.body.append(canvas);
  let actor: ReturnType<typeof createActor> | undefined;
  try {
    actor = createActor(canvas);
    if (!actor) return '';
    const palette = palettes.indexOf(appearance.palette);
    const uri = actor.capture('idle', 4, palette, { mat: materials.indexOf(appearance.material), pal: palette, blush: appearance.blush, seam: appearance.seams });
    cache.set(key, uri);
    return uri;
  } finally { actor?.dispose(); canvas.remove(); }
}
