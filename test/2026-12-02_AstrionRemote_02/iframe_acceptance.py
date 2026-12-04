#!/usr/bin/env python3
"""Astrion Remote path/iframe acceptance fixture.

This is the test-only orchestrator for the new remote presentation contract:

    https://relay.example/d/<device-id>/<Host route>
    + iframe#device-frame containing the real Host UI
      (the frame's own route is normal /login, /new, ...)

It deliberately reuses the existing, already-reviewed fixture plumbing from
``test/2026-12-02_AstrionRemote/mobile_web_e2e.py``: throwaway CA/TLS,
Host-preserving loopback TLS proxy, HTTP client with pinned SNI, isolated
HOME/data/config/workspace, fake SSE model, and Host direct CSRF login.

The new part is the acceptance shape:

* one fresh Relay account registered through the real browser UI;
* two independently paired Hosts, each with its own data root and workspace;
* one Agent conversation and one Chat conversation per Host, each with
  distinct exact text;
* a persistent Chromium profile used for registration, normal password login,
  two device tabs, Host password login, Settings, refresh, new tab, and a full
  browser-process close/reopen;
* every HTTP(S) request in the browser must stay on the Relay main origin;
  requests inside the device frame must stay under that device's /d/<id>/.

No product file is modified.  No online Relay, online Host, user profile,
desktop app, or cross-machine agent is started.

Run (from the repository root, with a Python 3.10+ interpreter):

    /opt/homebrew/bin/python3.12 -B test/2026-12-02_AstrionRemote_02/iframe_acceptance.py
    /opt/homebrew/bin/python3.12 -B test/2026-12-02_AstrionRemote_02/iframe_acceptance.py --self-check
    /opt/homebrew/bin/python3.12 -B test/2026-12-02_AstrionRemote_02/iframe_acceptance.py --keep

The final run is intentionally not attempted until the Relay binary for the
new presentation exists.  ``--self-check`` only checks imports, JS syntax,
Chromium/Playwright availability, OpenSSL, and the old fixture's TLS helper.
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import os
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Optional
from urllib.parse import urlsplit

HERE = Path(__file__).resolve()
ROOT = HERE.parents[2]
BROWSER_SCRIPT = HERE.with_name("iframe_browser.mjs")
OLD_FIXTURE = ROOT / "test" / "2026-12-02_AstrionRemote" / "mobile_web_e2e.py"
DEFAULT_TEMP_ROOT = ROOT / "backend-rust" / "target" / "e2e-tmp"

MODEL_KEY = "iframe-e2e"
ACCOUNT = "iframe-e2e-owner"
HOST_NAMES = ("iframe-e2e-host-a", "iframe-e2e-host-b")
PASSWORDS = ("iframe-e2e-host-pw-a-" + secrets.token_urlsafe(8),
             "iframe-e2e-host-pw-b-" + secrets.token_urlsafe(8))
RELAY_PASSWORD = "iframe-e2e-relay-pw-" + secrets.token_urlsafe(12)

# Keep the fixture's own expectations conservative.  The old fixture uses the
# same long timeout for the deliberately slow debug scrypt implementation.
BROWSER_TIMEOUT = 420.0


def step(message: str) -> None:
    print(f"[{time.strftime('%H:%M:%S')}] {message}", flush=True)


def load_old_fixture():
    if not OLD_FIXTURE.is_file():
        raise RuntimeError(f"old fixture not found: {OLD_FIXTURE}")
    spec = importlib.util.spec_from_file_location("astrion_remote_20261202_old", OLD_FIXTURE)
    if spec is None or spec.loader is None:
        raise RuntimeError("could not load old fixture module")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


OLD = load_old_fixture()
write_json = OLD.write_json
wait_for = OLD.wait_for


@dataclass
class HostCase:
    slot: str
    name: str
    password: str
    message: str
    reply: str
    root: Path
    env: dict[str, str] = field(default_factory=dict)
    process: Optional[subprocess.Popen] = None
    log: Optional[Path] = None
    origin: str = ""
    token: str = ""
    device_id: str = ""
    agent: dict[str, Any] = field(default_factory=dict)
    chat: dict[str, Any] = field(default_factory=dict)


@dataclass
class RunningModel:
    server: Any
    thread: threading.Thread


class Acceptance:
    def __init__(self, root: Path, *, keep: bool = False, browser_timeout: float = BROWSER_TIMEOUT):
        self.root = root
        self.keep = keep
        self.browser_timeout = browser_timeout
        self.relay_process: Optional[subprocess.Popen] = None
        self.relay_log: Optional[Path] = None
        self.proxy = None
        self.tls = None
        self.relay_origin = ""
        self.relay: Any = None
        self.hosts: list[HostCase] = []
        self.models: list[RunningModel] = []
        self.process_logs = root / "process-logs"
        self.profile_dir = root / "browser-profile"
        self.results: dict[str, Any] = {"ok": False, "root": str(root)}

    # ---- process helpers -------------------------------------------------

    def _relay_env(self) -> dict[str, str]:
        env = OLD.fixture_environment(self.root / "relay-env")
        env.update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(self.tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
                "no_proxy": "localhost,127.0.0.1,::1",
            }
        )
        return env

    def _host_env(self, host: HostCase, model_port: int) -> dict[str, str]:
        env = OLD.fixture_environment(host.root)
        config = Path(env["DEPLOY_CONFIG_DIR"])
        workspace = Path(env["HOST_PROJECT_PATH"])
        write_json(
            config / "host_workspaces.json",
            {
                "default_workspace_id": "default",
                "workspaces": [
                    {
                        "workspace_id": "default",
                        "label": f"iframe-e2e-{host.slot}",
                        "path": str(workspace),
                    }
                ],
            },
        )
        write_json(
            config / "custom_models.json",
            {
                "models": [
                    {
                        "model_name": MODEL_KEY,
                        "model_id": f"{MODEL_KEY}-{host.slot}",
                        "url": f"http://127.0.0.1:{model_port}/v1",
                        "apikey": "isolated-iframe-e2e-only",
                    }
                ]
            },
        )
        write_json(Path(env["DATA_DIR"]) / "personalization.json", {"auto_generate_title": False})
        env.update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(self.tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
                "no_proxy": "localhost,127.0.0.1,::1",
            }
        )
        for key in OLD.DESKTOP_ENV_KEYS:
            env.pop(key, None)
        return env

    @staticmethod
    def _static_root(host_binary: Path) -> Path:
        packaged = host_binary.parent / "static"
        if (packaged / "index.html").is_file():
            return packaged
        return ROOT / "static"

    def _start_model(self, host: HostCase) -> RunningModel:
        model = OLD.FixtureModelServer(("127.0.0.1", 0), OLD.FixtureModel)
        model.hold_reply(host.message, host.reply, timeout=60)
        # Seeding must not depend on the old disconnect gate.  The new
        # acceptance focuses on UI/session isolation, not task kill recovery.
        model.phone_disconnected.set()
        thread = threading.Thread(target=model.serve_forever, daemon=True)
        thread.start()
        return RunningModel(model, thread)

    @staticmethod
    def _stop_model(model: RunningModel) -> None:
        try:
            model.server.shutdown()
        except Exception:
            pass
        try:
            model.server.server_close()
        except Exception:
            pass
        model.thread.join(timeout=5)

    # ---- setup -----------------------------------------------------------

    def start_relay(self, relay_binary: Path) -> None:
        self.tls = OLD.TlsAuthority(self.root / "tls")
        relay_data = self.root / "relay-data"
        env = OLD.fixture_environment(self.root / "relay-env")
        bootstrap = subprocess.run(
            [str(relay_binary), "bootstrap", str(relay_data)],
            env=env,
            cwd=self.root,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=90,
        )
        if bootstrap.returncode != 0:
            detail = (bootstrap.stdout + bootstrap.stderr)[-4000:]
            detail = re.sub(r"(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])", "<redacted>", detail)
            raise AssertionError("Relay bootstrap failed:\n" + detail)
        invite = next(
            (line.strip() for line in reversed(bootstrap.stdout.splitlines()) if line.strip()),
            "",
        )
        if len(invite) != 43:
            raise AssertionError(f"unexpected Relay bootstrap invite length: {len(invite)}")
        self.invite = invite

        relay_port = OLD.free_port()
        self.proxy = OLD.TlsProxy(self.tls, relay_port)
        self.proxy.start()
        self.relay_origin = f"https://localhost:{self.proxy.port}"
        self.relay_log = self.process_logs / "relay.log"
        self.process_logs.mkdir(parents=True, exist_ok=True)
        self.relay_log.write_text("", encoding="utf-8")
        with self.relay_log.open("w") as output:
            self.relay_process = subprocess.Popen(
                [str(relay_binary), "serve", str(relay_data), self.relay_origin, str(relay_port)],
                env=env,
                cwd=self.root,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
        OLD.wait_port(relay_port, self.relay_process, self.relay_log)
        step(f"Relay listening on {self.relay_origin} (loopback {relay_port}, Host-preserving TLS proxy)")
        self.results["relay_origin"] = self.relay_origin
        self.results["invite_created"] = True

    def start_host(self, index: int, host_binary: Path) -> HostCase:
        slot = "a" if index == 0 else "b"
        host = HostCase(
            slot=slot,
            name=HOST_NAMES[index],
            password=PASSWORDS[index],
            message=f"Iframe acceptance Agent marker {slot.upper()} {secrets.token_hex(8)}",
            reply=f"Iframe acceptance Agent reply {slot.upper()} {secrets.token_hex(8)}",
            root=self.root / f"host-{slot}",
        )
        model = self._start_model(host)
        self.models.append(model)
        model_port = model.server.server_address[1]
        host.env = self._host_env(host, model_port)
        data = Path(host.env["DATA_DIR"])
        workspace = Path(host.env["HOST_PROJECT_PATH"])
        data.mkdir(parents=True, exist_ok=True)
        Path(host.env["LOGS_DIR"]).mkdir(parents=True, exist_ok=True)
        host.log = self.process_logs / f"host-{slot}.log"
        configured = subprocess.run(
            [
                str(host_binary),
                "host-password",
                "--data-dir",
                str(data),
                "--password",
                host.password,
            ],
            env=host.env,
            cwd=workspace,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=120,
        )
        if configured.returncode != 0:
            raise AssertionError(
                f"Host {slot} password setup failed:\n{configured.stdout}{configured.stderr}"
            )
        if not (data / "host_auth.json").is_file():
            raise AssertionError(f"Host {slot} password setup did not write host_auth.json")

        host_env = {**host.env, "ASTRION_DESKTOP_STOP_STDIN": "1"}
        for key in OLD.DESKTOP_ENV_KEYS:
            host_env.pop(key, None)
        host.log.write_text("", encoding="utf-8")
        with host.log.open("w") as output:
            host.process = subprocess.Popen(
                [
                    str(host_binary),
                    "--port",
                    "0",
                    "--bind",
                    "127.0.0.1",
                    "--workspace",
                    str(workspace),
                    "--data-dir",
                    str(data),
                    "--web",
                    "--static-root",
                    str(self._static_root(host_binary)),
                    "--endpoint",
                    f"http://127.0.0.1:{model_port}/v1/chat/completions",
                    "--model",
                    MODEL_KEY,
                ],
                env=host_env,
                cwd=workspace,
                stdin=subprocess.PIPE,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
        host_url = wait_for(
            f"Host {slot} web listener",
            lambda: (
                match.group(0)
                if (
                    match := re.search(
                        r"Astrion Rust server listening on (127\.0\.0\.1:\d+)",
                        OLD.tail(host.log),
                    )
                )
                else None
            ),
            timeout=40,
        )
        if host.process.poll() is not None:
            raise AssertionError(f"Host {slot} exited early:\n{OLD.tail(host.log)}")
        port = int(host_url.rsplit(":", 1)[1])
        host.origin = f"http://127.0.0.1:{port}"
        direct = OLD.Client(
            https=False,
            port=port,
            host=f"127.0.0.1:{port}",
            origin=host.origin,
        )
        host.token = OLD.browser_login(
            direct,
            host.password,
            reject_empty=True,
            label=f"Host {slot} direct",
        )
        session = direct.request("GET", "/api/session-status").json()
        if session.get("logged_in") is not True:
            raise AssertionError(f"Host {slot} direct login did not persist: {session}")
        setattr(host, "_direct", direct)
        step(f"Host {slot} running at {host.origin} (isolated data/workspace)")
        self.hosts.append(host)
        return host

    def seed_host_content(self, host: HostCase) -> None:
        agent_payload = {
            "first_submission_id": secrets.token_hex(16),
            "message": host.message,
            "message_source": "user",
            "conversation_settings": {
                "model_key": MODEL_KEY,
                "run_mode": "fast",
                "thinking_mode": False,
                "reasoning_effort": None,
                "work_mode": "execute",
                "permission_mode": "approval",
                "execution_mode": "sandbox",
                "network_permission": "restricted",
            },
        }
        accepted = self._host_request(
            host,
            "POST",
            "/api/tasks?workspace_id=default",
            agent_payload,
            expected=(202,),
        )
        data = accepted.get("data") or {}
        conversation_id = data.get("conversation_id")
        task_id = data.get("task_id")
        if not conversation_id or not task_id:
            raise AssertionError(f"Host {host.slot} Agent task receipt is incomplete: {accepted}")
        self._wait_host_task(host, task_id, label=f"Host {host.slot} Agent")
        messages = self._host_request(
            host,
            "GET",
            f"/api/conversations/{conversation_id}/messages?workspace_id=default",
        )
        self._assert_messages(messages, host.message, host.reply, label=f"Host {host.slot} Agent")
        host.agent = {
            "conversation_id": conversation_id,
            "task_id": task_id,
            "message": host.message,
            "reply": host.reply,
        }

        chat_payload = {
            "operation_id": uuid.uuid4().hex,
            "conversation_id": None,
            "presentation_id": uuid.uuid4().hex,
            "message": f"Chat marker {host.slot.upper()} {secrets.token_hex(8)}",
            "parent_id": None,
            "model_key": MODEL_KEY,
            "thinking_mode": False,
            "settings": {
                "reasoning_effort": None,
                "chatgpt_fast_mode": False,
                "network_enabled": False,
            },
            "images": [],
            "videos": [],
        }
        chat_accepted = self._host_request(host, "POST", "/api/chat/tasks", chat_payload)
        chat_data = chat_accepted.get("data") or chat_accepted
        chat_conversation = chat_data.get("conversation_id")
        chat_task = chat_data.get("task_id")
        if not chat_conversation or not chat_task:
            raise AssertionError(f"Host {host.slot} Chat task receipt is incomplete: {chat_accepted}")
        self._wait_chat_task(host, chat_task, label=f"Host {host.slot} Chat")
        chat_view = self._host_request(host, "GET", f"/api/chat/conversations/{chat_conversation}")
        self._assert_messages(
            chat_view,
            chat_payload["message"],
            host.reply,
            label=f"Host {host.slot} Chat",
        )
        host.chat = {
            "conversation_id": chat_conversation,
            "task_id": chat_task,
            "message": chat_payload["message"],
            "reply": host.reply,
        }
        step(f"Host {host.slot} seeded distinct Agent/Chat conversations")

    def _host_request(self, host: HostCase, method: str, path: str, payload=None, *, expected=(200,)):
        direct = getattr(host, "_direct", None)
        if direct is None:
            parsed = urlsplit(host.origin)
            direct = OLD.Client(
                https=False,
                port=int(parsed.port or 80),
                host=parsed.netloc,
                origin=host.origin,
            )
            # Reuse the already-authenticated cookie from a one-off login.
            direct = self._login_direct(host)
            setattr(host, "_direct", direct)
        result = direct.request(
            method,
            path,
            payload,
            headers={"X-CSRF-Token": host.token} if method not in ("GET", "HEAD") else None,
            expected=expected,
        )
        return result.json()

    def _login_direct(self, host: HostCase):
        parsed = urlsplit(host.origin)
        direct = OLD.Client(
            https=False,
            port=int(parsed.port or 80),
            host=parsed.netloc,
            origin=host.origin,
        )
        direct.request("GET", "/api/csrf-token")
        login = direct.request(
            "POST",
            "/host-login",
            {"password": host.password},
            headers={"X-CSRF-Token": direct.request("GET", "/api/csrf-token").json()["token"]},
        )
        if login.json().get("success") is not True:
            raise AssertionError(f"Host {host.slot} direct re-login failed: {login.json()}")
        host.token = direct.request("GET", "/api/csrf-token").json()["token"]
        return direct

    def _wait_host_task(self, host: HostCase, task_id: str, *, label: str) -> None:
        def terminal():
            result = self._host_request(
                host, "GET", f"/api/tasks/{task_id}?workspace_id=default"
            )
            state = result.get("data") or {}
            if state.get("status") in ("succeeded", "failed", "cancelled"):
                return state
            return None

        state = wait_for(label, terminal, timeout=60)
        if state.get("status") != "succeeded":
            raise AssertionError(f"{label} did not succeed: {state}")

    def _wait_chat_task(self, host: HostCase, task_id: str, *, label: str) -> None:
        def terminal():
            result = self._host_request(host, "GET", f"/api/chat/tasks/{task_id}")
            state = result.get("data") or {}
            if state.get("status") in ("succeeded", "failed", "cancelled"):
                return state
            return None

        state = wait_for(label, terminal, timeout=60)
        if state.get("status") != "succeeded":
            raise AssertionError(f"{label} did not succeed: {state}")

    @staticmethod
    def _assert_messages(payload: Any, message: str, reply: str, *, label: str) -> None:
        text = json.dumps(payload, ensure_ascii=False)
        if message not in text or reply not in text:
            raise AssertionError(f"{label} persisted text does not contain the exact marker/reply")

    # ---- Relay account/device setup -------------------------------------

    def login_relay(self) -> Any:
        relay = OLD.Client(
            https=True,
            port=self.proxy.port,
            host=f"localhost:{self.proxy.port}",
            origin=self.relay_origin,
            server_name="localhost",
            context=self.tls.client_context(),
        )
        response = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": RELAY_PASSWORD},
        ).json()
        if response.get("ok") is not True:
            raise AssertionError(f"Relay browser account login failed: {response}")
        me = relay.request("GET", "/api/me").json()
        if me.get("name") != ACCOUNT:
            raise AssertionError(f"Relay account identity mismatch: {me}")
        self.relay = relay
        step("Relay account password login passed (separate fixture client)")
        return relay

    def pair_and_approve(self, host: HostCase) -> None:
        code_response = self.relay.request("POST", "/api/enrollments", {}).json()
        code = code_response.get("code", "")
        if len(code) != 43:
            raise AssertionError(f"Relay enrollment code is invalid: {code_response}")
        paired = self._host_request(
            host,
            "POST",
            "/api/remote/device/pair",
            {"relay": self.relay_origin, "name": host.name, "code": code},
        )
        device = paired.get("device") or {}
        device_id = device.get("id", "")
        if paired.get("success") is not True or not re.fullmatch(r"[0-9a-f]{32}", device_id):
            raise AssertionError(f"Host {host.slot} pairing failed: {paired}")
        host.device_id = device_id
        approved = self.relay.request("POST", f"/api/devices/{device_id}/approve", {}).json()
        if approved.get("ok") is not True:
            raise AssertionError(f"Relay did not approve Host {host.slot}: {approved}")
        step(f"Host {host.slot} paired and approved as {device_id}")

        def online():
            profile = self.relay.request("GET", "/api/me").json()
            match = next((item for item in profile.get("devices", []) if item.get("id") == device_id), None)
            if match and match.get("approved") and match.get("online"):
                return match
            return None

        match = wait_for(f"Relay online device {host.slot}", online, timeout=50)
        if match.get("kind") != "host":
            raise AssertionError(f"Relay device {host.slot} kind is not host: {match}")
        def host_online():
            snapshot = self._host_request(host, "GET", "/api/remote/device")
            return snapshot if snapshot.get("online") is True else None

        snapshot = wait_for(
            f"Host {host.slot} sees online",
            host_online,
            timeout=50,
        )
        if snapshot.get("device", {}).get("id") != device_id:
            raise AssertionError(f"Host {host.slot} online snapshot is inconsistent: {snapshot}")
        step(f"Relay approved/online and Host heartbeat verified for {host.slot}")

    # ---- browser ---------------------------------------------------------

    def _browser_payload(self, phase: str) -> dict[str, Any]:
        return {
            "phase": phase,
            "relay_origin": self.relay_origin,
            "relay_account": ACCOUNT,
            "relay_password": RELAY_PASSWORD,
            "invite": self.invite,
            "profile_dir": str(self.profile_dir),
            "ca_file": str(self.tls.ca_cert),
            "server_cert_file": str(self.tls.server_cert),
            "viewport": {"width": 1280, "height": 900},
            "headless": True,
            "timeout_seconds": int(self.browser_timeout),
            "devices": [
                {
                    "id": host.device_id,
                    "name": host.name,
                    "host_password": host.password,
                    "agent": host.agent,
                    "chat": host.chat,
                    "settings_route": "/settings/general",
                }
                for host in self.hosts
            ],
        }

    def run_browser_phase(self, phase: str) -> dict[str, Any]:
        node = shutil.which("node")
        if not node:
            raise AssertionError("node was not found in PATH")
        if not BROWSER_SCRIPT.is_file():
            raise AssertionError(f"browser driver missing: {BROWSER_SCRIPT}")
        payload = self._browser_payload(phase)
        env = {**os.environ, "ASTRION_E2E_ROOT": str(self.root)}
        for key in OLD.DESKTOP_ENV_KEYS:
            env.pop(key, None)
        log_path = self.process_logs / f"browser-{phase}.log"
        json_path = self.process_logs / f"browser-{phase}.json"
        step(f"Chromium phase={phase} starting (persistent profile: {self.profile_dir})")
        completed = subprocess.run(
            [node, str(BROWSER_SCRIPT)],
            input=json.dumps(payload, ensure_ascii=False),
            text=True,
            cwd=ROOT,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=self.browser_timeout + 30,
        )
        stdout = completed.stdout or ""
        stderr = completed.stderr or ""
        log_path.write_text(stdout + stderr, encoding="utf-8")
        result: Optional[dict[str, Any]] = None
        try:
            result = json.loads(stdout)
        except json.JSONDecodeError:
            result = None
        if result is not None:
            json_path.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
        if completed.returncode != 0 or not isinstance(result, dict) or result.get("ok") is not True:
            detail = (stderr or stdout).strip()
            raise AssertionError(
                f"Chromium phase={phase} failed with exit {completed.returncode}; "
                f"diagnostics in {log_path}\n{detail[-6000:]}"
            )
        step(
            f"Chromium phase={phase} passed; requests={result.get('request_stats', {}).get('total_http', '?')}, "
            f"frame={result.get('devices', [{}])[0].get('frame_url', '?') if result.get('devices') else '?'}"
        )
        return result

    # ---- orchestration ---------------------------------------------------

    def run(self, *, relay_binary: Path, host_binary: Path, browser: bool = True) -> None:
        self.process_logs.mkdir(parents=True, exist_ok=True)
        step(f"repo: {ROOT}")
        step(f"relay binary: {relay_binary}")
        step(f"host binary: {host_binary}")
        self.start_relay(relay_binary)
        for index in range(2):
            host = self.start_host(index, host_binary)
            self.seed_host_content(host)
        if browser:
            # The account is created by the real browser UI.  Do this before
            # the Relay API client logs in to create enrollment codes.
            self.results["register_phase"] = self.run_browser_phase("register")
        self.login_relay()
        for host in self.hosts:
            self.pair_and_approve(host)
        if browser:
            self.results["full_phase"] = self.run_browser_phase("full")
        self.results["devices"] = [
            {"slot": host.slot, "id": host.device_id, "name": host.name}
            for host in self.hosts
        ]
        self.results["ok"] = True
        print("\nIFRAME ACCEPTANCE FIXTURE PASSED", flush=True)
        for host in self.hosts:
            print(f"  {host.slot}: {host.device_id}  {host.name}", flush=True)
        if self.keep:
            print(f"  isolated root: {self.root}", flush=True)

    def cleanup(self) -> None:
        for host in self.hosts:
            if host.process is not None:
                try:
                    host.process.terminate()
                    host.process.wait(timeout=5)
                except Exception:
                    try:
                        host.process.kill()
                    except Exception:
                        pass
        for model in self.models:
            self._stop_model(model)
        if self.relay_process is not None:
            try:
                self.relay_process.terminate()
                self.relay_process.wait(timeout=5)
            except Exception:
                try:
                    self.relay_process.kill()
                except Exception:
                    pass
        if self.proxy is not None:
            try:
                self.proxy.close()
            except Exception:
                pass


def self_check() -> None:
    """Offline driver validation; no Rust binary, Relay, or product UI."""
    if not BROWSER_SCRIPT.is_file():
        raise AssertionError(f"missing browser driver: {BROWSER_SCRIPT}")
    node = shutil.which("node")
    if not node:
        raise AssertionError("node is required for Playwright acceptance")
    checked = subprocess.run(
        [node, "--check", str(BROWSER_SCRIPT)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
    )
    if checked.returncode != 0:
        raise AssertionError(f"iframe_browser.mjs syntax check failed:\n{checked.stderr}")
    probe = subprocess.run(
        [
            node,
            "-e",
            "const p=require('playwright'); const fs=require('fs'); "
            "const c=p.chromium; const exe=['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome','/usr/bin/google-chrome','/usr/bin/chromium'].find(fs.existsSync)||c.executablePath(); "
            "if (!fs.existsSync(exe)) throw new Error('no Chromium executable'); "
            "console.log(JSON.stringify({playwright:require('playwright/package.json').version, executable:exe}));",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
    )
    if probe.returncode != 0:
        raise AssertionError(f"Playwright/Chromium probe failed:\n{probe.stdout}{probe.stderr}")
    step(f"Playwright probe: {probe.stdout.strip()}")
    # Reuse the already-reviewed fixture's CA/SNI/proxy self-check.
    OLD.self_check()
    print("IFRAME DRIVER SELF-CHECK PASSED (no Relay/Host product binary started)")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-check", action="store_true", help="validate driver/tooling only")
    parser.add_argument("--keep", action="store_true", help="keep isolated temporary root (contains synthetic credentials)")
    parser.add_argument(
        "--temp-root",
        type=Path,
        default=DEFAULT_TEMP_ROOT,
        help="parent directory for the isolated fixture root (default: backend-rust/target/e2e-tmp)",
    )
    parser.add_argument("--no-browser", action="store_true", help="setup/pair/seed without Chromium")
    parser.add_argument("--browser-timeout", type=float, default=BROWSER_TIMEOUT)
    parser.add_argument(
        "--relay-bin",
        type=Path,
        default=None,
        help="override ASTRION_RELAY_BIN / target release binary",
    )
    parser.add_argument(
        "--host-bin",
        type=Path,
        default=None,
        help="override ASTRION_HEADLESS_BIN / target release binary",
    )
    args = parser.parse_args()
    if args.self_check:
        self_check()
        return 0

    relay_binary = args.relay_bin or OLD.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    host_binary = args.host_bin or OLD.locate_binary("ASTRION_HEADLESS_BIN", "astrion-headless")
    if relay_binary is None or host_binary is None:
        raise AssertionError("both Relay and Host binaries are required for the live fixture")
    args.temp_root.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-iframe-e2e-", dir=args.temp_root))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    fixture = Acceptance(root, keep=keep, browser_timeout=args.browser_timeout)
    try:
        fixture.run(relay_binary=relay_binary, host_binary=host_binary, browser=not args.no_browser)
        report = fixture.results
        report["root"] = str(root)
        write_json(root / "acceptance-result.json", report)
        return 0
    except Exception:
        report = fixture.results
        report["ok"] = False
        report["error"] = traceback.format_exc()
        write_json(root / "acceptance-result.json", report)
        if keep:
            print(
                f"\nFAILED; isolated root kept because --keep was requested: {root}",
                file=sys.stderr,
                flush=True,
            )
        else:
            print(
                "\nFAILED; isolated root will be deleted (contains synthetic fixture credentials). "
                "Re-run with --keep only if you accept retaining that isolated directory.",
                file=sys.stderr,
                flush=True,
            )
        traceback.print_exc()
        return 1
    finally:
        fixture.cleanup()
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)


if __name__ == "__main__":
    raise SystemExit(main())
