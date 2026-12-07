# Remote default-switch UI acceptance evidence

Final real-Chrome run: **PASS** — 29/29 checks, conversation `conv_20261205_083350_116`, no static 404, no page errors.

- `ui_result.json` — sanitized final checks and API probes (no session/CSRF secret; no full personalization body)
- `run_summary.json` — final run exit 0 and check log tail
- `login_diagnostics.json` — login page pathname/action summary
- `01-settings-enabled.png` … `05-after-reload-retained-off.png` — five real-UI screenshots

The runner also writes ignored `.log` files locally. `run_summary.json` includes the relevant output.

Historical failures are separated under `failed/`:
- `failed/first-attempt-login.json` — static login selector mismatch
- `failed/second-attempt-chat-route.json` — `/chat/<id>` presentation 404 and opening overlay

Manifest evidence for the exact `static/dist` used by this run:
`../../ui_manifest_evidence.txt` (latest; previous version in `ui_manifest_evidence.pre-toolRenderers.txt`).
