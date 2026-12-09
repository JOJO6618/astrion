// @ts-nocheck
// Sample just the rows crossing the header edge. The avatar can animate independently
// without invalidating this bitmap, including on a Retina display.
export function installHeaderEdge(scroller, list, canvas) {
  const scale = 0.25;
  const sample = document.createElement('canvas');
  const ctx = sample.getContext('2d', { alpha: false, willReadFrequently: true });
  const out = canvas.getContext('2d', { alpha: false, willReadFrequently: true });
  const range = document.createRange();
  let frame = 0;
  let band;
  let playingVideo = null;
  let videoFrame = 0;

  const intersects = (r) => r.bottom > band.top && r.top < band.bottom && r.width > 0;

  // A text node can wrap across lines. Split only the parts crossing our narrow band.
  function paintText(node, start, end) {
    range.setStart(node, start);
    range.setEnd(node, end);
    const rect = range.getBoundingClientRect();
    if (!intersects(rect)) return;
    if (end - start > 1 && range.getClientRects().length > 1) {
      const mid = start + Math.floor((end - start) / 2);
      paintText(node, start, mid);
      paintText(node, mid, end);
      return;
    }
    ctx.fillText(node.data.slice(start, end), rect.left, (rect.top + rect.bottom) / 2);
  }

  function paintElement(node) {
    const rect = node.getBoundingClientRect();
    if (!intersects(rect)) return;
    const style = getComputedStyle(node);
    if (style.backgroundColor !== 'rgba(0, 0, 0, 0)') {
      ctx.fillStyle = style.backgroundColor;
      ctx.beginPath();
      ctx.roundRect(
        rect.left,
        rect.top,
        rect.width,
        rect.height,
        parseFloat(style.borderTopLeftRadius) || 0
      );
      ctx.fill();
    }
    if (
      (node instanceof HTMLImageElement && node.naturalWidth) ||
      (node instanceof HTMLVideoElement && node.readyState >= 2)
    ) {
      ctx.drawImage(node, rect.left, rect.top, rect.width, rect.height);
      if (node instanceof HTMLVideoElement && !node.paused) playingVideo = node;
      return;
    }
    for (const child of node.childNodes) {
      if (child.nodeType === Node.ELEMENT_NODE) paintElement(child);
      else if (child.nodeType === Node.TEXT_NODE && child.data.trim()) {
        ctx.fillStyle = style.color;
        ctx.font = `${style.fontStyle} ${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
        paintText(child, 0, child.length);
      }
    }
  }

  function paint() {
    frame = 0;
    if (playingVideo && videoFrame) playingVideo.cancelVideoFrameCallback(videoFrame);
    playingVideo = null;
    videoFrame = 0;
    if (document.hidden || !canvas.clientWidth) return;
    band = canvas.getBoundingClientRect();
    const width = Math.ceil(band.width * scale),
      height = Math.ceil(band.height * scale);
    if (canvas.width !== width || canvas.height !== height) {
      sample.width = canvas.width = width;
      sample.height = canvas.height = height;
    }
    const base = getComputedStyle(canvas).getPropertyValue('--surface-panel').trim();
    ctx.resetTransform();
    ctx.fillStyle = base;
    ctx.fillRect(0, 0, width, height);
    ctx.setTransform(scale, 0, 0, scale, -band.left * scale, -band.top * scale);
    ctx.textBaseline = 'middle';
    const rows = list.children;
    let lo = 0,
      hi = rows.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (rows[mid].getBoundingClientRect().bottom <= band.top) lo = mid + 1;
      else hi = mid;
    }
    for (let i = lo; i < rows.length && rows[i].getBoundingClientRect().top < band.bottom; i++)
      paintElement(rows[i]);
    out.filter = 'none';
    out.fillStyle = base;
    out.fillRect(0, 0, width, height);
    out.filter = 'blur(1px)';
    out.drawImage(sample, 0, 0);
    if (playingVideo?.requestVideoFrameCallback)
      videoFrame = playingVideo.requestVideoFrameCallback(invalidate);
  }
  function invalidate() {
    if (!frame) frame = requestAnimationFrame(paint);
  }
  scroller.addEventListener('scroll', invalidate, { passive: true });
  for (const type of ['load', 'loadeddata', 'play', 'seeked'])
    list.addEventListener(type, invalidate, true);
  const resize=new ResizeObserver(invalidate);resize.observe(canvas);resize.observe(list);
  const messages=new MutationObserver(invalidate);messages.observe(list, {
    childList: true,
    subtree: true,
    characterData: true,
    attributes: true
  });
  const theme=new MutationObserver(invalidate);theme.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['data-theme']
  });
  document.addEventListener('visibilitychange', invalidate);
  invalidate();
  return () => {
    cancelAnimationFrame(frame); if (playingVideo && videoFrame) playingVideo.cancelVideoFrameCallback(videoFrame);
    resize.disconnect(); messages.disconnect(); theme.disconnect();
    scroller.removeEventListener('scroll',invalidate);
    for(const type of ['load','loadeddata','play','seeked']) list.removeEventListener(type,invalidate,true);
    document.removeEventListener('visibilitychange',invalidate);
  };
}
