// ScreenCaptureKit may stop a second stream when its neighbour exits (-3821).
// Only startup is shared. A subscription owns its process, timer and retries.
const terminal = new Set([
  'window_changed',
  'self_window',
  'invalid_capture_size',
  'display_changed',
  'application_changed',
  'screen_recording_required',
  'stream_stopped_-3801',
  'stream_stopped_-3803',
  'stream_stopped_-3817'
]);

function finish(io) {
  const child = io?.child;
  if (!child || child.exitCode !== null || child.signalCode) return;
  // Host reads EOF and awaits SCStream.stopCapture(). A stuck helper is the
  // only case where we need to send a signal.
  const limit = setTimeout(() => io.stop(), 1500);
  limit.unref();
  child.once('exit', () => clearTimeout(limit));
  child.stdin.end();
}

export function captureStream(platform, open, args, emit) {
  let closed = false;
  let current;
  let retry;
  let delay = 180;
  let queued = false;
  let lastRead = 0;

  function failed(io, error) {
    if (closed || io !== current) return;
    current = null;
    finish(io);
    const code = error?.code || 'stream_stopped';
    if (terminal.has(code)) {
      emit(null, code, false);
      return;
    }
    retry = setTimeout(queue, delay);
    delay = Math.min(delay * 2, 4000);
    emit(null, code, true);
  }

  async function read(io, first) {
    const deadline = Date.now() + 6000;
    while (!closed && current === io) {
      const timeout = first ? deadline - Date.now() : 8500;
      if (timeout <= 0) throw Error('no_first_frame');
      const row = await io.read(null, timeout);
      if (closed || current !== io) return;
      lastRead = Date.now();
      if (row.clear) emit(null);
      if (!row.frame) continue;
      delay = 180;
      emit(row.frame);
      if (first) return;
    }
  }

  async function begin() {
    queued = false;
    if (closed) return;
    let io = current;
    try {
      io = open();
      current = io;
      lastRead = Date.now();
      io.send({ op: 'stream', ...args });
      await read(io, true);
      if (!closed && io === current) void read(io, false).catch((error) => failed(io, error));
    } catch (error) {
      failed(io, error);
    }
  }

  function queue() {
    clearTimeout(retry);
    if (closed || queued || current) return;
    queued = true;
    // The SDK rejects simultaneous starts (-3805). Release the queue after
    // the first real frame or a failed attempt, never after the whole stream.
    platform.starting = (platform.starting || Promise.resolve()).then(begin, begin);
  }

  function stop() {
    if (closed) return;
    closed = true;
    clearTimeout(retry);
    finish(current);
    current = null;
  }
  stop.ensure = () => {
    if (closed) return;
    if (current && Date.now() - lastRead > 8500) {
      finish(current);
      current = null;
    }
    if (!current) queue();
  };
  queue();
  return stop;
}
