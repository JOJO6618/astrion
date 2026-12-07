#!/usr/bin/env python3
"""Start an isolated real Host and run the Playwright UI acceptance."""
from __future__ import annotations

import json
import os
import re
import tempfile
import signal
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
RUN_ROOT = Path(tempfile.mkdtemp(prefix="remote-default-ui-", dir=ROOT / "backend-rust" / "target"))
ARTIFACTS = HERE / "artifacts"
HOST_LOG = RUN_ROOT / "host.log"


def write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def prepare() -> tuple[dict[str, str], Path, Path]:
    ARTIFACTS.mkdir(parents=True, exist_ok=True)
    for name in ("home", "config", "workspace"):
        (RUN_ROOT / name).mkdir()
    workspace = RUN_ROOT / "workspace"
    data = RUN_ROOT / "data"
    data.mkdir()
    (RUN_ROOT / "tmp").mkdir()
    write_json(RUN_ROOT / "config" / "custom_models.json", {
        "models": [{
            "model_name": "ui-default",
            "model_id": "ui-default",
            "url": "http://127.0.0.1:9/v1",
            "apikey": "fixture-only",
        }]
    })
    write_json(RUN_ROOT / "config" / "host_workspaces.json", {
        "default_workspace_id": "default",
        "workspaces": [{
            "workspace_id": "default",
            "label": "Remote default switch UI",
            "path": str(workspace),
        }],
    })
    write_json(data / "personalization.json", {"auto_generate_title": False})
    env = {
        "PATH": os.defpath,
        "HOME": str(RUN_ROOT / "home"),
        "USERPROFILE": str(RUN_ROOT / "home"),
        "ASTRION_IGNORE_DOTENV": "1",
        "ASTRION_DATA_ROOT": str(RUN_ROOT / "astrion"),
        "ASTRION_RESOURCE_ROOT": str(ROOT),
        "ASTRION_DESKTOP_STOP_STDIN": "1",
        "DEPLOY_CONFIG_DIR": str(RUN_ROOT / "config"),
        "HOST_WORKSPACES_FILE": str(RUN_ROOT / "config" / "host_workspaces.json"),
        "DEFAULT_PROJECT_PATH": str(workspace),
        "HOST_PROJECT_PATH": str(workspace),
        "DATA_DIR": str(data),
        "LOGS_DIR": str(RUN_ROOT / "logs"),
        "TERMINAL_SANDBOX_MODE": "host",
        "WEB_SECRET_KEY": "isolated-ui-default-switch",
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }
    return env, data, workspace


def start_host(env: dict[str, str], data: Path, workspace: Path) -> tuple[subprocess.Popen, str]:
    binary = Path(os.environ.get("ASTRION_HEADLESS_BIN", ROOT / "backend-rust" / "target" / "debug" / "astrion-headless")).resolve(strict=True)
    args = [
        str(binary),
        "--port", "0",
        "--bind", "127.0.0.1",
        "--workspace", str(workspace),
        "--data-dir", str(data),
        "--web",
        "--static-root", str(ROOT / "static"),
        "--endpoint", "http://127.0.0.1:9/v1/chat/completions",
        "--model", "ui-default",
    ]
    output = HOST_LOG.open("wb")
    process = subprocess.Popen(
        args,
        env=env,
        cwd=workspace,
        stdin=subprocess.PIPE,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
    for _ in range(800):
        text = HOST_LOG.read_text(errors="replace") if HOST_LOG.exists() else ""
        if process.poll() is not None:
            raise RuntimeError(f"Host exited early:\n{text[-4000:]}")
        match = re.search(r"Astrion Rust server listening on (127\.0\.0\.1:\d+)", text)
        if match:
            return process, "http://" + match.group(1)
        time.sleep(0.025)
    process.kill()
    raise RuntimeError(f"Host did not start:\n{HOST_LOG.read_text(errors='replace')[-4000:]}")


def main() -> int:
    env, data, workspace = prepare()
    process, base = start_host(env, data, workspace)
    browser_tmp = RUN_ROOT / "tmp"
    node_env = {
        **os.environ,
        "NO_PROXY": "localhost,127.0.0.1,::1",
        "TMPDIR": str(browser_tmp),
        "TMP": str(browser_tmp),
        "TEMP": str(browser_tmp),
    }
    try:
        print(f"HOST={base}", flush=True)
        result = subprocess.run(
            ["node", str(HERE / "ui_acceptance.mjs"), base, str(ARTIFACTS)],
            cwd=ROOT,
            env=node_env,
            text=True,
            capture_output=True,
            timeout=180,
        )
        (ARTIFACTS / "ui_stdout.log").write_text(result.stdout, encoding="utf-8")
        (ARTIFACTS / "ui_stderr.log").write_text(result.stderr, encoding="utf-8")
        summary = {
            "host": base,
            "node_exit": result.returncode,
            "stdout_tail": result.stdout[-2000:],
            "stderr_tail": result.stderr[-4000:],
            "host_log": str(HOST_LOG),
        }
        write_json(ARTIFACTS / "run_summary.json", summary)
        print(result.stdout, end="")
        print(result.stderr, end="", file=sys.stderr)
        return result.returncode
    finally:
        try:
            assert process.stdin is not None
            process.stdin.close()
        except Exception:
            pass
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            process.send_signal(signal.SIGTERM)
            process.wait(timeout=10)


if __name__ == "__main__":
    raise SystemExit(main())
