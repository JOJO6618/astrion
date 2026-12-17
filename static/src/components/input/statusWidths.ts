const shrinkOrder = ['other', 'branch', 'approval', 'stats'] as const;
export type StatusPriority = (typeof shrinkOrder)[number];

export interface StatusItem {
  width: number;
  priority: StatusPriority;
}

/** The caller has already reserved the gaps. Keep a reachable part of each control. */
export function statusWidths(items: StatusItem[], available: number): number[] {
  if (!items.length) return [];
  const widths = items.map(({ width }) => width);
  const floor = Math.min(32, Math.max(0, available) / items.length);
  let deficit = widths.reduce((sum, width) => sum + width, 0) - available;
  for (const priority of shrinkOrder) {
    if (deficit <= 0) break;
    const room = items.map((item) =>
      item.priority === priority ? Math.max(0, item.width - floor) : 0
    );
    const capacity = room.reduce((sum, width) => sum + width, 0);
    if (!capacity) continue;
    const fraction = Math.min(1, deficit / capacity);
    room.forEach((width, index) => {
      widths[index] -= width * fraction;
    });
    deficit -= capacity * fraction;
  }
  return widths;
}
