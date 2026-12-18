const { ipcRenderer } = require('electron');
for (const name of ['dragover', 'drop', 'paste', 'contextmenu', 'wheel'])
  window.addEventListener(name, (e) => e.preventDefault(), { passive: false });
window.addEventListener('DOMContentLoaded', () => {
  const image = document.querySelector('img');
  const status = document.querySelector('output');
  const zh = navigator.language.startsWith('zh');
  const connecting = zh ? '正在连接虚拟屏…' : 'Connecting to display…';
  status.textContent = connecting;
  ipcRenderer.on('computer:screen', (_, packet) => {
    if (packet.frame) {
      image.src = 'data:image/jpeg;base64,' + packet.frame;
      image.hidden = false;
      status.textContent = '';
    } else if (packet.retrying) {
      // Keep the same source's last frame through a system interruption.
      if (image.hidden) status.textContent = connecting;
    } else {
      image.hidden = true;
      image.removeAttribute('src');
      status.textContent = zh ? '预览已停止' : 'Preview stopped';
    }
  });
});
