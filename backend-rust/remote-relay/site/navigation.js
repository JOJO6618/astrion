(() => {
  const nav = document.getElementById('remote-navigation');
  const toggle = document.getElementById('remote-navigation-toggle');
  const actions = document.getElementById('remote-navigation-actions');
  const refresh = document.getElementById('remote-navigation-refresh');
  let open = false;
  let drag;
  let dragged = false;
  let position;
  const size = 48;
  const edge = 12;
  const viewport = () => ({
    left: window.visualViewport?.offsetLeft || 0,
    top: window.visualViewport?.offsetTop || 0,
    width: window.visualViewport?.width || window.innerWidth,
    height: window.visualViewport?.height || window.innerHeight
  });
  function place(x, y) {
    const view = viewport();
    const maxX = Math.max(edge, view.width - size - edge);
    const maxY = Math.max(edge, view.height - size - edge);
    x = Math.min(maxX, Math.max(edge, x));
    y = Math.min(maxY, Math.max(edge, y));
    position = { x, y };
    nav.style.left = `${x + view.left}px`;
    nav.style.top = `${y + view.top}px`;
    nav.dataset.side = x > (view.width - size) / 2 ? 'right' : 'left';
    nav.dataset.vertical = y < 136 ? 'down' : 'up';
  }
  function setOpen(value, focus = false) {
    open = value;
    nav.classList.toggle('is-open', open);
    toggle.setAttribute('aria-expanded', String(open));
    actions.inert = !open;
    actions.setAttribute('aria-hidden', String(!open));
    if (focus) (open ? actions.querySelector('a, button') : toggle)?.focus();
  }
  toggle.addEventListener('click', () => {
    if (dragged) {
      dragged = false;
      return;
    }
    setOpen(!open);
  });
  toggle.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || !event.isPrimary) return;
    dragged = false;
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY, start: position };
    toggle.setPointerCapture(event.pointerId);
  });
  toggle.addEventListener('pointermove', (event) => {
    if (!drag || event.pointerId !== drag.id) return;
    const dx = event.clientX - drag.x,
      dy = event.clientY - drag.y;
    if (!dragged && Math.hypot(dx, dy) < 7) return;
    dragged = true;
    setOpen(false);
    place(drag.start.x + dx, drag.start.y + dy);
  });
  function endDrag(event) {
    if (!drag || event.pointerId !== drag.id) return;
    drag = null;
    if (toggle.hasPointerCapture(event.pointerId)) toggle.releasePointerCapture(event.pointerId);
  }
  toggle.addEventListener('pointerup', endDrag);
  toggle.addEventListener('pointercancel', endDrag);
  toggle.addEventListener('lostpointercapture', () => {
    drag = null;
  });
  nav.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      setOpen(false, true);
    }
    if (event.key === 'ArrowDown' && event.target === toggle) {
      event.preventDefault();
      setOpen(true, true);
    }
  });
  document.addEventListener('pointerdown', (event) => {
    if (!nav.contains(event.target)) setOpen(false);
  });
  window.addEventListener('blur', () => setOpen(false));
  refresh.addEventListener('click', () => {
    setOpen(false, true);
    window.dispatchEvent(new Event('astrion.remote.refresh'));
  });
  const resize = () => {
    const view = viewport();
    place(position?.x ?? view.width - size - edge, position?.y ?? view.height * 0.42);
  };
  window.addEventListener('resize', resize);
  window.visualViewport?.addEventListener('resize', resize);
  window.visualViewport?.addEventListener('scroll', resize);
  resize();
})();
