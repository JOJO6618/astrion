import { fail } from './platform.js';

// Ownership comes from the native host's instance snapshot. A second process
// can run the exact same .app with a separate Electron profile.
export function isHostProcess(app) {
  return app?.pid === process.pid || app?.ownedByHost === true;
}

export function requireExternal(app) {
  if (isHostProcess(app))
    fail('self_window', 'Computer Use cannot inspect or control its own Astrion instance.');
}
