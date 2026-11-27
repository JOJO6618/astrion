const DEFAULT_SIZE = { width: 1280, height: 800 };
const MINIMUM_SIZE = { width: 600, height: 600 };

function minimumSize(area) {
  return [Math.min(MINIMUM_SIZE.width, area.width), Math.min(MINIMUM_SIZE.height, area.height)];
}

export function fitWindowToWorkArea(bounds, area) {
  const [minWidth, minHeight] = minimumSize(area);
  const width = Math.min(area.width, Math.max(minWidth, bounds.width));
  const height = Math.min(area.height, Math.max(minHeight, bounds.height));
  return {
    x: Math.max(area.x, Math.min(bounds.x, area.x + area.width - width)),
    y: Math.max(area.y, Math.min(bounds.y, area.y + area.height - height)),
    width,
    height
  };
}

export function initialMainWindowBounds(area) {
  const [minWidth, minHeight] = minimumSize(area);
  const width = Math.min(DEFAULT_SIZE.width, area.width);
  const height = Math.min(DEFAULT_SIZE.height, area.height);
  return {
    x: area.x + Math.floor((area.width - width) / 2),
    y: area.y + Math.floor((area.height - height) / 2),
    width,
    height,
    minWidth,
    minHeight
  };
}

export function watchMainWindowWorkArea(window, screen) {
  let displayId = screen.getDisplayMatching(window.getBounds()).id;

  function fitToDisplay(onlyAfterMove = false) {
    if (window.isDestroyed() || window.isFullScreen() || window.isMaximized() || window.isMinimized()) return;
    const bounds = window.getBounds();
    const { id, workArea } = screen.getDisplayMatching(bounds);
    if (onlyAfterMove && id === displayId) return;
    displayId = id;

    const next = fitWindowToWorkArea(bounds, workArea);
    const [minWidth, minHeight] = minimumSize(workArea);
    const [currentMinWidth, currentMinHeight] = window.getMinimumSize();
    if (minWidth !== currentMinWidth || minHeight !== currentMinHeight) window.setMinimumSize(minWidth, minHeight);
    if (Object.keys(next).some(key => next[key] !== bounds[key])) window.setBounds(next);
  }

  const fit = () => fitToDisplay();
  window.on('moved', () => fitToDisplay(true));
  for (const event of ['restore', 'unmaximize', 'leave-full-screen']) window.on(event, fit);
  screen.on('display-metrics-changed', fit);
  screen.on('display-removed', fit);
  window.once('closed', () => {
    screen.off('display-metrics-changed', fit);
    screen.off('display-removed', fit);
  });
}
