# Remote default-switch UI acceptance — failure diagnostics

These are historical failures from the fixture iteration, kept separately from the final pass data.

- `first-attempt-login.json`: static login page selector mismatch (`#submit` vs `.auth-button`).
- `second-attempt-chat-route.json`: using `/chat/<id>` hit an unavailable chat-mode presentation endpoint and the failed opening overlay blocked the click.

The final passing run is in the parent directory (`ui_result.json`, `run_summary.json`, screenshots).
