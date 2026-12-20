import { realpathSync } from 'node:fs';
import path from 'node:path';
import { fail } from './platform.js';

const targets = new Map([
  ['ax', { pane: 'Accessibility', field: 'accessibility' }],
  ['screen', { pane: 'ScreenCapture', field: 'screen_recording' }]
]);

// Only the settings IPC can reach this object. The helper derives the drag URL
// from its parent process and we independently verify the returned bundle.
export class ComputerPermissions {
  constructor(platform, openExternal, executable = process.execPath) {
    this.platform = platform;
    this.openExternal = openExternal;
    this.application = path.resolve(executable, '../../..');
  }
  async check() {
    const current = this.current;
    const status = await this.platform.native('status');
    if (current && current === this.current && status[current.field] === true) this.close();
    return status;
  }
  close() {
    const current = this.current;
    if (!current) return;
    this.current = undefined;
    current.sender.removeListener('destroyed', current.dismiss);
    current.io.stop();
  }
  async open(sender, { kind, title, instruction, theme }) {
    const target = targets.get(kind);
    if (
      !target ||
      typeof title !== 'string' ||
      !title ||
      typeof instruction !== 'string' ||
      !instruction
    )
      fail('invalid_permission');
    this.close();
    const io = this.platform.permissionPanel();
    const dismiss = () => {
      if (this.current?.io === io) this.close();
    };
    this.current = { io, field: target.field, sender, dismiss };
    sender.once('destroyed', dismiss);
    io.child.once('exit', () => {
      sender.removeListener('destroyed', dismiss);
      if (this.current?.io === io) this.current = undefined;
    });
    try {
      io.send({
        title: title.slice(0, 60),
        instruction: instruction.slice(0, 200),
        theme: theme === 'dark' ? 'dark' : 'light'
      });
      const panel = await io.read(undefined, 5000);
      if (
        !panel.ready ||
        this.current?.io !== io ||
        !panel.application ||
        path.extname(this.application) !== '.app' ||
        realpathSync(panel.application) !== realpathSync(this.application)
      )
        fail('permission_application_unavailable');
      await this.openExternal(
        'x-apple.systempreferences:com.apple.preference.security?Privacy_' + target.pane
      );
      return { ok: true };
    } catch (error) {
      dismiss();
      throw error;
    }
  }
}
