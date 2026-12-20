import { token } from './policy.js';
import { nativeTarget } from './windows.js';
import { isHostProcess } from './self-protection.js';
import { fail, check } from './platform.js';

// Capture identity is deliberately narrower than the input-coordinate version.
// Adding another display or moving this window doesn't change its pixels' source.
function captureKey(w) {
  return JSON.stringify([
    w.key,
    w.ref,
    w.bounds.width,
    w.bounds.height,
    w.screen?.scale,
    w.desktop?.version
  ]);
}

export class FloatingPreview {
  watchers = new Map();
  tracked = new WeakSet();
  waits = new Map();
  motion = new WeakMap();
  sequence = 0;

  constructor(platform, policy) {
    this.platform = platform;
    this.policy = policy;
  }
  watch(sender, s, visible) {
    if (!this.tracked.has(sender)) {
      this.tracked.add(sender);
      sender.once('destroyed', () => this.unwatch(sender));
    }
    let sub = this.watchers.get(sender);
    if (sub?.s !== s) {
      this.unwatch(sender);
      sub = { s, sender };
      this.watchers.set(sender, sub);
    }
    const resume = visible && !sub.visible;
    sub.visible = visible;
    this.sync(sub);
    const last = this.motion.get(s);
    if (resume && last && last.ref === sub.ref) this.push(sub, last);
  }
  unwatch(sender) {
    const sub = this.watchers.get(sender);
    this.watchers.delete(sender);
    sub?.stop?.();
    for (const entry of this.waits.values()) if (entry.sender === sender) entry.finish(false);
  }
  push(sub, data) {
    if (!sub.sender.isDestroyed() && this.watchers.get(sub.sender) === sub)
      sub.sender.send('computer:event', { key: sub.s.key, ...data });
  }
  update(s) {
    if (!this.policy.state(s.key).enabled || this.motion.get(s)?.ref !== s.current)
      this.motion.delete(s);
    for (const sub of this.watchers.values()) {
      if (sub.s !== s) continue;
      this.sync(sub);
      if (sub.visible) this.push(sub, { type: 'change' });
    }
  }
  sync(sub) {
    const { s, visible } = sub;
    const pref = this.policy.state(s.key);
    const source =
      pref.pip && pref.enabled && !isHostProcess(s.target?.app) && s.target?.pid !== process.pid
        ? (s.previewDesktop ?? s.target)
        : null;
    const next = visible && source ? captureKey(source) : null;
    const changed = sub.ref !== source?.ref;
    if (sub.capture === next && !changed) return;
    sub.stop?.();
    sub.stop = null;
    sub.capture = next;
    sub.ref = source?.ref;
    sub.frameId = sub.pending = null;
    const generation = ++this.sequence;
    sub.generation = generation;
    if (changed || source?.desktop) this.push(sub, { type: 'frame', frame: null, ref: sub.ref });
    for (const entry of this.waits.values()) {
      if (entry.sender !== sub.sender) continue;
      if (changed && source) entry.finish(false);
      else if (!visible || !source) entry.arrive();
    }
    if (!next) return;
    sub.stop = this.platform.stream(
      source.desktop?.params ?? nativeTarget(source),
      (frame, error, retrying) => {
        if (sub.generation !== generation || this.watchers.get(sub.sender) !== sub) return;
        if (!frame) {
          // Never keep the last screen image while input desktop access is lost.
          if (source.desktop) {
            retrying = false;
            s.desktopFrame = null;
            s.capture = null;
          }
          if (!retrying) sub.pending = sub.frameId = null;
          this.push(sub, { type: 'frame', ref: source.ref, frame: null, error, retrying });
          return;
        }
        // At most one IPC frame in flight, plus the newest pending frame. A
        // throttled renderer must never drain a backlog when it becomes visible.
        if (sub.frameId) sub.pending = frame;
        else this.sendFrame(sub, frame);
      }
    );
  }
  sendFrame(sub, frame) {
    sub.frameId = token('frame');
    this.push(sub, { type: 'frame', ref: sub.ref, frame, id: sub.frameId });
  }
  ack(sender, id) {
    const sub = this.watchers.get(sender);
    if (id && sub?.frameId === id) {
      const frame = sub.pending;
      sub.frameId = sub.pending = null;
      if (frame) this.sendFrame(sub, frame);
      return;
    }
    const entry = this.waits.get(id);
    if (entry?.sender === sender) entry.arrive();
  }
  packet(s, w, x, y, ms) {
    const previous = this.motion.get(s);
    const from = previous?.ref === w.ref ? previous : null;
    const packet = {
      type: 'motion',
      ref: w.ref,
      x,
      y,
      ms,
      seq: ++this.sequence,
      startedAt: Date.now(),
      fromX: from?.x ?? 0.5,
      fromY: from?.y ?? 0.5
    };
    this.motion.set(s, packet);
    return packet;
  }
  // Hover travels in Cua while the preview plays. No click or arrival barrier.
  hover(s, w, p, from, ms) {
    const packet = this.packet(s, w, p.fx, p.fy, ms);
    packet.fromX = (from.x - w.bounds.x) / w.bounds.width;
    packet.fromY = (from.y - w.bounds.y) / w.bounds.height;
    for (const sub of this.watchers.values())
      if (sub.s === s && sub.ref === w.ref && sub.visible) this.push(sub, packet);
  }
  async pointer(s, w, p, signal) {
    check(signal);
    const active = [...this.watchers.values()].filter(
      (sub) => sub.s === s && sub.ref === w.ref && sub.visible
    );
    const ms = this.policy.data.animation && active.length ? 175 : 0;
    const packet = this.packet(s, w, p.fx, p.fy, ms);
    if (!active.length) return;
    const recipients = active.map((sub) => [sub, sub.generation]);
    const id = token('motion');
    const ack = ms
      ? new Promise((resolve) => {
          let arrival;
          const finish = (ok) => {
            clearTimeout(timer);
            clearTimeout(arrival);
            signal.removeEventListener('abort', abort);
            this.waits.delete(id);
            resolve(ok);
          };
          const abort = () => finish(false);
          const timer = setTimeout(abort, 2500);
          const arrive = () => {
            if (arrival) return;
            const remaining = packet.startedAt + ms - Date.now();
            if (remaining > 0) arrival = setTimeout(() => finish(true), Math.min(remaining, ms));
            else finish(true);
          };
          signal.addEventListener('abort', abort, { once: true });
          this.waits.set(id, { sender: active[0].sender, finish, arrive });
        })
      : true;
    for (const sub of active) this.push(sub, { ...packet, id });
    if (!(await ack)) fail('pointer_interrupted');
    check(signal);

    // Only the caller that dispatched this input can publish its click. Never
    // store it with the position that watch() replays when a tab becomes visible.
    return (tap, startedAt, button = 'left', count = 1) => {
      if (signal.aborted || this.motion.get(s) !== packet || s.current !== packet.ref) return;
      const click = {
        type: 'click',
        ref: packet.ref,
        seq: packet.seq,
        tap,
        startedAt,
        clickEffect: this.policy.data.clickEffect,
        button,
        count
      };
      for (const [sub, generation] of recipients) {
        if (sub.generation !== generation || !sub.visible || sub.ref !== packet.ref) continue;
        try {
          this.push(sub, click);
        } catch {
          // A renderer closing after delivery must not turn a click into a retry.
        }
      }
    };
  }
  drag(s, w, p, end, ratio, ms = 0) {
    if (!this.policy.data.animation && ratio !== 1) return;
    const packet = this.packet(
      s,
      w,
      p.fx + (end.fx - p.fx) * ratio,
      p.fy + (end.fy - p.fy) * ratio,
      this.policy.data.animation ? ms : 0
    );
    for (const sub of this.watchers.values())
      if (sub.s === s && sub.ref === w.ref && sub.visible) this.push(sub, packet);
  }
}
