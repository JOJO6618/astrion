(() => {
  if (window !== window.top || !window.AstrionDocumentWriter) return;
  // The document picker receives bytes, never an address or a caller-selected file path.
  window.astrionSaveDocument = (name, bytes) => {
    if (!(bytes instanceof ArrayBuffer) || bytes.byteLength > 16 * 1024 * 1024) return;
    const safeName = String(name || 'download').replace(/[\\/\x00-\x1f\x7f]/g, '_').slice(0, 100);
    const label = new TextEncoder().encode(safeName);
    const packet = new Uint8Array(2 + label.length + bytes.byteLength);
    new DataView(packet.buffer).setUint16(0, label.length);
    packet.set(label, 2);
    packet.set(new Uint8Array(bytes), 2 + label.length);
    window.AstrionDocumentWriter.postMessage(packet.buffer);
  };
  document.addEventListener('click', async (event) => {
    const link = event.target.closest?.('a[download]');
    if (!link || !link.href.startsWith('blob:')) return;
    event.preventDefault();
    const result = await fetch(link.href);
    window.astrionSaveDocument(link.download, await result.arrayBuffer());
  }, true);
})();
