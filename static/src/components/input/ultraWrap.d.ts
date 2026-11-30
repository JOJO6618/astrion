export class UltraWrap {
  constructor(zone: HTMLElement, svg: SVGSVGElement, knob: HTMLElement, selected: boolean);
  position(width: number, x: number): void;
  onPull(distance: number, progress: number, armed: boolean, dx: number): void;
  onArm(armed: boolean): void;
  onCommit(selected: boolean): void;
  onCancel(): void;
  destroy(): void;
}
