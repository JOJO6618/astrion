(async () => {
  const code = location.hash.slice(1);
  const mount = location.pathname.replace(/\.astrion\/open$/, '');
  history.replaceState(null, '', location.pathname);
  try {
    if (!/^\/d\/[a-f0-9]{32}\/$/.test(mount) || !/^[A-Za-z0-9_-]{43}$/.test(code))
      throw new Error();
    const response = await fetch(mount + '.astrion/claim', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ code }),
      cache: 'no-store',
      credentials: 'same-origin'
    });
    if (!response.ok) throw new Error();
    const { view, resumed } = await response.json();
    try {
      sessionStorage.setItem('astrion.remote.resume.' + view, resumed ? '1' : '0');
    } catch {
      /* Storage is optional. */
    }
    location.replace(mount);
  } catch {
    document.querySelector('p').textContent = '访问凭据已失效，请回到设备列表重新打开。';
  }
})();
