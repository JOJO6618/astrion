# Sidebar remote sharing + remembered grants acceptance

This fixture mounts the real `ConversationSidebar` and the real
`RemoteDeviceSettings` component against a synthetic same-origin `/api`.
It does not start a Relay, Host, pairing flow, or use any real account/device.

## Run

From the repository root:

```bash
node test/2026-12-02_AstrionRemote_04_share_grants/run.mjs
```

Playwright Chromium must be available. If the default browser is unavailable,
pass an explicit Chromium executable with:

```bash
FIXTURE_CHROMIUM="/path/to/chrome" node test/2026-12-02_AstrionRemote_04_share_grants/run.mjs
```

The test must run in a normal (non-Astrion-sandboxed) shell: GUI/browser
processes currently abort before page load inside the subagent sandbox.

## What is covered

- Sidebar workspace group `⋯` menu: initial sharing GET failure → `重试` →
  share, reopen, verify state.
- Embedded `WorkspaceSwitcher` opened from the sidebar workspace button:
  reads the state written by the group menu, shares a second workspace,
  unshares the first, and the group menu sees that change.
- Settings `RemoteDeviceSettings`: initial read failure → retry, loads two
  synthetic remembered grants.
- Grant revoke failure: error remains visible and both rows remain.
- Retrying the revoke removes only the selected grant; the other row stays.
- Page reload: one remaining grant and both workspace sharing states persist.

## Output

`artifacts/evidence.json` contains the pass/fail checks, request log,
console errors, external request block list, and final fixture state.
Screenshots `artifacts/01-...png` through `09-...png` capture each stage.

All request bodies, workspace IDs, names, and grants are synthetic. External
HTTP(S) requests are aborted; only the local Vite origin is allowed.
