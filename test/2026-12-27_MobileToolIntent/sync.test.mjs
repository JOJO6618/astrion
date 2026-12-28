import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

// Checks the entire generated table against the desktop mapping and both
// locale sources, including the desktop browser groups and special cases.
test('mobile waiting text matches the current desktop sources', () => {
  const root = fileURLToPath(new URL('../../', import.meta.url));
  execFileSync(process.execPath, ['mobile/tool/sync_tool_status.mjs', '--check'], {
    cwd: root,
    stdio: 'pipe',
  });
});
