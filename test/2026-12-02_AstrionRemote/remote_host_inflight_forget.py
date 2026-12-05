#!/usr/bin/env python3
"""Deterministic isolation regression for RemoteHost directory requests.

The Host is paired with an in-process fake Relay over the same loopback TLS
fixture used by the existing mobile acceptance.  No Relay account, production
domain, or external network service is involved.

The fake Relay holds ``POST /device/directory`` open.  While that request is in
flight the test forgets the Device and, in the stronger variant, immediately
pairs a replacement identity.  Releasing the old directory response must never
let it consume a listing after the pairing changed; the Host route must return
409 and the old response must not become a cached list for the new identity.

Run with the debug Host already built::

    python3 -B test/2026-12-02_AstrionRemote/remote_host_inflight_forget.py
    python3 -B test/2026-12-02_AstrionRemote/remote_host_inflight_forget.py --keep
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402

PASSWORD = "inflight-forget-" + secrets.token_urlsafe(18)
HOST_NAME = "inflight-forget-host"
TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
MANIFEST_PATH = "/.well-known/astrion-remote"


def token43() -> str:
    return base64.urlsafe_b64encode(secrets.token_bytes(32)).decode().rstrip("=")


def fingerprint(public_key: bytes) -> str:
    return base64.urlsafe_b64encode(hashlib.sha256(public_key).digest()).decode().rstrip("=")


class FakeRelay:
    """A loopback Relay protocol fixture with a controllable directory gate."""

    def __init__(self) -> None:
        self.httpd = ThreadingHTTPServer(("127.0.0.1", 0), _FakeRelayHandler)
        self.httpd.relay = self
        self.httpd.daemon_threads = True
        self.port = self.httpd.server_address[1]
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.enrollments: list[dict] = []
        self.directory_started = threading.Event()
        self.directory_release = threading.Event()
        self.heartbeat_seen = threading.Event()
        self.lock = threading.Lock()
        self.directory_workspaces = [
            {
                "device": "peer-device",
                "fingerprint": "peer-key",
                "share": "peer-share",
                "device_name": "Synthetic peer",
                "name": "Synthetic workspace",
            }
        ]

    def start(self) -> None:
        self.thread.start()

    def close(self) -> None:
        self.directory_release.set()
        try:
            self.httpd.shutdown()
        except Exception:
            pass
        try:
            self.httpd.server_close()
        except Exception:
            pass

    def record_enrollment(self, public_key: bytes) -> dict:
        device_id = secrets.token_hex(16)
        item = {
            "id": device_id,
            "fingerprint": fingerprint(public_key),
            "public_key": public_key,
        }
        with self.lock:
            self.enrollments.append(item)
        return item


class _FakeRelayHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args) -> None:
        pass

    def _json(self, status: int, value) -> None:
        data = json.dumps(value, separators=(",", ":")).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def _body(self) -> bytes:
        length = int(self.headers.get("Content-Length") or "0")
        return self.rfile.read(length) if length else b""

    def do_GET(self) -> None:
        if urlsplit(self.path).path == MANIFEST_PATH:
            self._json(200, {"product": "astrion", "role": "relay", "protocol": 1})
        else:
            self._json(404, {"error": "not found"})

    def do_POST(self) -> None:
        relay = self.server.relay
        path = urlsplit(self.path).path
        body = self._body()
        try:
            payload = json.loads(body) if body else {}
        except json.JSONDecodeError:
            self._json(400, {"error": "invalid json"})
            return

        if path == "/device/enroll":
            key_text = payload.get("public_key", "")
            try:
                public_key = base64.urlsafe_b64decode(key_text + "=" * (-len(key_text) % 4))
            except Exception:
                self._json(400, {"error": "invalid public key"})
                return
            enrollment = relay.record_enrollment(public_key)
            self._json(200, {"id": enrollment["id"], "fingerprint": enrollment["fingerprint"]})
        elif path == "/device/challenge":
            self._json(200, {"challenge": token43()})
        elif path == "/device/prove":
            self._json(200, {"token": token43()})
        elif path == "/device/heartbeat":
            relay.heartbeat_seen.set()
            self._json(200, {"success": True})
        elif path == "/device/directory":
            relay.directory_started.set()
            # The Host request timeout is 30 seconds.  The test releases this
            # gate immediately after pairing changes, well inside that budget.
            relay.directory_release.wait(20)
            self._json(200, {"workspaces": relay.directory_workspaces})
        elif path == "/device/web/pull":
            # The real Relay long-polls this endpoint.  Keep the fixture from
            # spinning the Host's browser-request loop at full speed.
            time.sleep(0.25)
            self._json(200, {"request": None})
        elif path == "/device/web/done":
            self._json(200, {"success": True})
        else:
            self._json(404, {"error": "not found"})


def write_catalog(path: Path, workspace: Path, label: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    base.write_json(
        path,
        {
            "default_workspace_id": "default",
            "workspaces": [
                {"workspace_id": "default", "label": label, "path": str(workspace)}
            ],
        },
    )


def launch_host(root: Path, host_binary: Path) -> tuple[subprocess.Popen, Path, base.Client, str]:
    env = base.fixture_environment(root)
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "ASTRION_REMOTE_CA_FILE": str(root / "tls" / "ca.pem"),
            "ASTRION_DESKTOP_STOP_STDIN": "1",
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    for key in base.DESKTOP_ENV_KEYS:
        env.pop(key, None)
    workspace = root / "workspace"
    write_catalog(root / "config" / "host_workspaces.json", workspace, "Inflight forget fixture")

    data = root / "data"
    data.mkdir(parents=True, exist_ok=True)
    configured = subprocess.run(
        [str(host_binary), "host-password", "--data-dir", str(data), "--password", PASSWORD],
        env=env,
        cwd=root,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert configured.returncode == 0, configured.stdout + configured.stderr

    port = base.free_port()
    log = root / "host.log"
    with log.open("wb") as output:
        process = subprocess.Popen(
            [
                str(host_binary),
                "--port",
                str(port),
                "--bind",
                "127.0.0.1",
                "--workspace",
                str(workspace),
                "--data-dir",
                str(data),
                "--web",
                "--static-root",
                str(ROOT / "static"),
                "--endpoint",
                "http://127.0.0.1:9/v1/chat/completions",
                "--model",
                "inflight-forget",
            ],
            env=env,
            cwd=root,
            stdin=subprocess.PIPE,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    try:
        base.wait_port(port, process, log)
    except Exception:
        base.stop_process(process, log, "Host")
        raise
    client = base.Client(
        https=False,
        port=port,
        host=f"127.0.0.1:{port}",
        origin=f"http://127.0.0.1:{port}",
    )
    csrf = base.browser_login(client, PASSWORD, reject_empty=True, label="inflight Host")
    return process, log, client, csrf


def pair(client: base.Client, csrf: str, relay_origin: str) -> str:
    code = token43()
    result = client.request(
        "POST",
        "/api/remote/device/pair",
        {"relay": relay_origin, "name": HOST_NAME, "code": code},
        headers={"X-CSRF-Token": csrf},
    ).json()
    assert result.get("success") is True, result
    device = result.get("device") or {}
    device_id = device.get("id")
    assert isinstance(device_id, str) and len(device_id) == 32, device
    assert device.get("role") == "host" and device.get("name") == HOST_NAME, device
    return device_id


def begin_directory(client: base.Client, fake: FakeRelay):
    """Start the directory request and wait until the fake Relay sees it."""
    fake.directory_started.clear()
    fake.directory_release.clear()
    directory_client = base.Client(
        https=False,
        port=client.port,
        host=client.host,
        origin=client.origin,
        jar=client.jar.copy(),
    )
    pool = ThreadPoolExecutor(max_workers=1)
    future = pool.submit(
        directory_client.request,
        "GET",
        "/api/remote/workspaces",
        None,
        expected=(200, 409),
    )
    if not fake.directory_started.wait(10):
        fake.directory_release.set()
        pool.shutdown(wait=True)
        raise AssertionError("fake Relay did not receive /device/directory")
    return pool, future


def release_directory(pool: ThreadPoolExecutor, future, fake: FakeRelay) -> base.Response:
    fake.directory_release.set()
    try:
        return future.result(timeout=10)
    finally:
        pool.shutdown(wait=True)


def run(root: Path) -> None:
    host_binary = base.locate_binary("ASTRION_HEADLESS_BIN", "astrion-headless").resolve()
    base.step(f"Host binary: {host_binary}")
    assert (ROOT / "static" / "index.html").is_file(), "built frontend is missing"

    fake = FakeRelay()
    fake.start()
    tls = base.TlsAuthority(root / "tls")
    proxy = base.TlsProxy(tls, fake.port)
    proxy.start()
    relay_origin = f"https://localhost:{proxy.port}"
    process = None
    log = root / "host.log"
    try:
        process, log, client, csrf = launch_host(root, host_binary)
        base.step("Host started with its own temporary catalog and password")

        first_id = pair(client, csrf, relay_origin)
        assert base.wait_for("fake Relay heartbeat after first pairing", fake.heartbeat_seen.is_set, timeout=10)
        base.step(f"First synthetic device paired: {first_id}")

        # A directory request is now blocked inside the fake Relay.  Forget the
        # first identity and pair a replacement before releasing the old reply.
        pool, future = begin_directory(client, fake)
        forgotten = client.request(
            "POST",
            "/api/remote/device/forget",
            {"id": first_id},
            headers={"X-CSRF-Token": csrf},
        ).json()
        assert forgotten.get("device") is None, forgotten
        base.step("First device forgotten while its directory request was in flight")

        second_id = pair(client, csrf, relay_origin)
        fake.heartbeat_seen.clear()
        assert base.wait_for("fake Relay heartbeat after replacement pairing", fake.heartbeat_seen.is_set, timeout=10)
        assert second_id != first_id
        base.step(f"Replacement synthetic device paired: {second_id}")

        stale = release_directory(pool, future, fake)
        stale_text = stale.body.decode("utf-8", "replace")
        assert stale.status == 409, (
            "a stale directory response was accepted after re-pairing",
            stale.status,
            stale_text[:500],
        )
        assert "pairing changed" in stale_text.lower(), stale_text[:500]
        snapshot = client.request("GET", "/api/remote/device").json()
        assert snapshot["device"]["id"] == second_id, snapshot
        assert snapshot["grants"] == [], snapshot
        base.step("Old directory response was rejected with 409 after re-pairing")

        # The same check with a pure unbind: block a request for the current
        # identity, forget it, then release.  No new identity is needed here.
        pool, future = begin_directory(client, fake)
        forgotten = client.request(
            "POST",
            "/api/remote/device/forget",
            {"id": second_id},
            headers={"X-CSRF-Token": csrf},
        ).json()
        assert forgotten.get("device") is None, forgotten
        stale = release_directory(pool, future, fake)
        stale_text = stale.body.decode("utf-8", "replace")
        assert stale.status == 409, (
            "a directory response was accepted after unbinding",
            stale.status,
            stale_text[:500],
        )
        assert "pairing changed" in stale_text.lower(), stale_text[:500]
        snapshot = client.request("GET", "/api/remote/device").json()
        assert snapshot["device"] is None and snapshot["grants"] == [], snapshot
        after = client.request("GET", "/api/remote/workspaces", expected=(409,)).json()
        assert after.get("success") is False, after
        base.step("Unbound directory response was rejected; no stale device or grant remained")
    finally:
        if process is not None:
            base.stop_process(process, log, "Host")
        # Release the fake Relay gate before tearing down its proxy so a
        # failed assertion cannot leave a blocked handler or worker behind.
        fake.close()
        proxy.close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true", help="keep the temporary fixture root")
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="remote-host-inflight-forget-", dir=TMP_ROOT))
    print(f"fixture root: {root}", flush=True)
    passed = False
    try:
        run(root)
        passed = True
        print("\nREMOTE HOST INFLIGHT FORGET REGRESSION PASSED", flush=True)
        return 0
    except Exception:
        traceback.print_exc()
        print(f"\nfixture kept for inspection: {root}", flush=True)
        return 1
    finally:
        if passed and not args.keep:
            shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
