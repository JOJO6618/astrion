export interface ActorAppearance {
  material: number;
  palette: number;
  blush: boolean;
  seam: boolean;
}

export interface ActorFrame {
  width: number;
  height: number;
  rect: { left: number; top: number; width: number; height: number };
  pointer: { x: number; y: number; active: true } | null;
  appearance: ActorAppearance;
  state: string;
  poke: number;
  portrait: boolean;
}

export type ActorRequest = { type: 'render'; frame: ActorFrame } | { type: 'close' };
export type ActorReply = { type: 'ready' | 'unavailable' } | { type: 'frame'; bitmap: ImageBitmap };
