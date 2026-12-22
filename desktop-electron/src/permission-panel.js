import { spawn } from 'node:child_process';
import { realpathSync } from 'node:fs';
import path from 'node:path';
import { createInterface } from 'node:readline';

const panes = new Map([
  ['inputPermission', 'ListenEvent'],
  ['screenPermission', 'ScreenCapture']
]);

// The renderer supplies localized labels only. Both processes verify the running .app.
export function createPermissionPanel(binary, openExternal, executable = process.execPath, launch = spawn) {
  const application = path.resolve(executable, '../../..');
  let current;
  function close(ticket = current) {
    if (!ticket || ticket !== current) return;
    current = undefined;
    ticket.sender.removeListener('destroyed', ticket.dismiss);
    ticket.sender.removeListener('did-start-navigation', ticket.dismiss);
    ticket.child.stdin.end();
    ticket.reject(new Error('Permission panel closed'));
  }
  async function open(sender, field, options) {
    const pane = panes.get(field);
    const { title, instruction, theme } = options ?? {};
    if (!pane || typeof title !== 'string' || !title || typeof instruction !== 'string' || !instruction ||
        sender.isDestroyed() || path.extname(application) !== '.app') throw new Error('Invalid permission panel request');
    close();
    const child = launch(binary, [], { stdio: ['pipe', 'pipe', 'ignore'] });
    const ticket = { sender, child, field, dismiss: () => close(ticket) };
    current = ticket;
    const lines = createInterface({ input: child.stdout });
    const ready = new Promise((resolve, reject) => {
      ticket.reject = reject;
      lines.once('line', resolve);
      child.once('error', reject);
      child.stdin.on('error', reject);
      child.once('exit', ticket.dismiss);
      sender.once('destroyed', ticket.dismiss);
      sender.once('did-start-navigation', ticket.dismiss);
      child.stdin.write(JSON.stringify({ title: title.slice(0, 60), instruction: instruction.slice(0, 200),
        theme: theme === 'dark' ? 'dark' : 'light' }) + '\n');
    });
    const timer = setTimeout(ticket.dismiss, 5000);
    try {
      const result = JSON.parse(await ready);
      clearTimeout(timer);
      if (ticket !== current || !result.ready || realpathSync(result.application) !== realpathSync(application)) {
        throw new Error('Permission panel did not identify the running app');
      }
      await openExternal(`x-apple.systempreferences:com.apple.preference.security?Privacy_${pane}`);
    } catch (error) {
      close(ticket);
      throw error;
    } finally {
      clearTimeout(timer);
      lines.close();
    }
  }
  return {
    open, close: () => close(),
    snapshot: () => current,
    checked(ticket, status) {
      if (ticket && status[ticket.field] === 'granted') close(ticket);
    }
  };
}
