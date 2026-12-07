#!/usr/bin/env python3
"""Two-Host remote-workspace tool acceptance with a local fake model.

This is the model-facing counterpart to ``web_http_e2e.py``.  It uses the same
isolated loopback Relay/TLS/Host plumbing, but adds:

* two production Hosts paired under one synthetic Relay account;
* one Host publishing two workspaces, only one of which is open;
* a local OpenAI-compatible SSE model that really receives Host tool schemas,
  emits ``list_remote_workspaces`` tool calls, and reads their tool results;
* the default-off category, enabling the category on one conversation, and
  disabling it again on that same conversation;
* the same conversation listing an online account device while its workspace
  is unshared or revoked (``workspaces=[]``), then exposing the target after
  the workspace is opened;
* an ``online`` boolean on every device and the exact
  ``{success,devices:[...]}`` result shape, with no path and no
  connect/command tool invocation.

Everything runs from a temporary directory with loopback-only sockets.  It
never uses a real account, a real model provider, or a production Relay.
Use the freshly built debug Host explicitly::

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_tool_e2e.py \
        --evidence test/2026-12-02_AstrionRemote/remote_workspace_tool_e2e_evidence.txt

``ASTRION_HEADLESS_BIN`` may override the Host binary; the default is the
worktree debug binary created by the current rebuild.  ``ASTRION_RELAY_BIN``
overrides the Relay binary and otherwise prefers the worktree release build.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
PASSWORD = "remote-tool-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "remote-tool-e2e-owner"
HOST_A_NAME = "remote-tool-host-a"
HOST_B_NAME = "remote-tool-host-b"
LABEL_A = "Remote Tool Host A"
OPEN_B_LABEL = "Remote Tool Open B"
SECRET_B_LABEL = "Remote Tool Secret B"
MODEL_KEY = "remote-tool-e2e"
LIST = "list_remote_workspaces"
CONNECT = "connect_remote_workspace"
DEFAULT_PROBE = "REMOTE_TOOL_DEFAULT_OFF_PROBE"
UNSHARED_PROBE = "REMOTE_TOOL_UNSHARED_PROBE"
OPENED_PROBE = "REMOTE_TOOL_OPENED_PROBE"
REVOKED_PROBE = "REMOTE_TOOL_REVOKED_PROBE"
OFFLINE_PROBE = "REMOTE_TOOL_OFFLINE_PROBE"
DISABLED_PROBE = "REMOTE_TOOL_DISABLED_PROBE"
CALL_DEFAULT = "call_remote_default_off"
CALL_UNSHARED = "call_remote_unshared"
CALL_OPENED = "call_remote_opened"
CALL_REVOKED = "call_remote_revoked"
CALL_OFFLINE = "call_remote_offline"
CALL_DISABLED = "call_remote_disabled"


def wait_for(label: str, read, *, timeout: float = 40.0):
    return base.wait_for(label, read, timeout=timeout, interval=0.2)


def answer_chunk(handler: BaseHTTPRequestHandler, delta: dict, finish: str | None = None) -> None:
    event = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
    handler.wfile.write(("data: " + json.dumps(event, ensure_ascii=False) + "\n\n").encode())
    handler.wfile.flush()


class RemoteToolModel(BaseHTTPRequestHandler):
    """A tiny stateful SSE provider; it never talks to a real model."""

    def do_GET(self) -> None:
        if not self.path.rstrip("/").endswith("/models"):
            self.send_error(404)
            return
        payload = json.dumps(
            {"data": [{"id": MODEL_KEY, "name": MODEL_KEY, "max_output_tokens": 4096}]}
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_POST(self) -> None:
        try:
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            length = int(self.headers.get("Content-Length") or "0")
            body = json.loads(self.rfile.read(length)) if length else {}
            tools = [tool["function"]["name"] for tool in body.get("tools", [])]
            messages = body.get("messages", [])
            user = next(
                (
                    message.get("content")
                    for message in reversed(messages)
                    if message.get("role") == "user" and isinstance(message.get("content"), str)
                ),
                "",
            )
            results = {}
            for message in messages:
                if message.get("role") != "tool":
                    continue
                call_id = message.get("tool_call_id")
                if not isinstance(call_id, str):
                    continue
                raw = message.get("content")
                try:
                    results[call_id] = json.loads(raw) if isinstance(raw, str) else raw
                except json.JSONDecodeError:
                    results[call_id] = raw
            with self.server.lock:
                self.server.requests.append(
                    {"user": user, "tools": tools, "results": results}
                )

            if DEFAULT_PROBE in user:
                if CALL_DEFAULT in results:
                    self.answer("default-off tool result observed")
                else:
                    self.tool_call(CALL_DEFAULT)
            elif UNSHARED_PROBE in user:
                if CALL_UNSHARED in results:
                    self.answer("unshared device result observed")
                else:
                    self.tool_call(CALL_UNSHARED)
            elif OPENED_PROBE in user:
                if CALL_OPENED in results:
                    self.answer("opened workspace result observed")
                else:
                    self.tool_call(CALL_OPENED)
            elif REVOKED_PROBE in user:
                if CALL_REVOKED in results:
                    self.answer("revoked workspace result observed")
                else:
                    self.tool_call(CALL_REVOKED)
            elif OFFLINE_PROBE in user:
                if CALL_OFFLINE in results:
                    self.answer("offline device result observed")
                else:
                    self.tool_call(CALL_OFFLINE)
            elif DISABLED_PROBE in user:
                if CALL_DISABLED in results:
                    self.answer("disabled tool result observed")
                else:
                    self.tool_call(CALL_DISABLED)
            else:
                self.answer("remote tool fixture observed an unrelated request")
        except Exception as error:  # record rather than hanging the Host task
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, "remote workspace fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def answer(self, text: str) -> None:
        answer_chunk(self, {"content": text}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def tool_call(self, call_id: str) -> None:
        with self.server.lock:
            self.server.calls.append(LIST)
        answer_chunk(
            self,
            {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": call_id,
                        "type": "function",
                        "function": {
                            "name": LIST,
                            "arguments": json.dumps(
                                {"intent": "列出已开放的远程工作区"},
                                ensure_ascii=False,
                            ),
                        },
                    }
                ]
            },
        )
        answer_chunk(self, {}, "tool_calls")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def log_message(self, *_args) -> None:
        pass


class RemoteToolServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, RemoteToolModel)
        self.lock = threading.Lock()
        self.requests = []
        self.calls = []
        self.errors = []


def start_host(
    binary: Path,
    env: dict[str, str],
    *,
    data: Path,
    workspace: Path,
    static: Path,
    label: str,
    log: Path,
    endpoint: str,
    model_base_url: str,
    fixed_model: bool = True,
    desktop_bridge: bool = False,
) -> tuple[subprocess.Popen, base.Client, str]:
    data.mkdir(parents=True, exist_ok=True)
    workspace.mkdir(parents=True, exist_ok=True)
    configured = subprocess.run(
        [str(binary), "host-password", "--data-dir", str(data), "--password", PASSWORD],
        env=env,
        cwd=workspace,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert configured.returncode == 0, (
        label,
        "host-password failed",
        configured.stdout,
        configured.stderr,
    )
    assert (data / "host_auth.json").is_file(), f"{label}: no host_auth.json"
    base.write_json(data / "personalization.json", {"auto_generate_title": False})

    port = base.free_port()
    # A fixed --model bypasses catalog capabilities (including multimodal), so
    # tests that need a catalog model launch without the legacy fixed model.
    command = [
        str(binary),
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
        str(static),
    ]
    if fixed_model:
        command.extend(["--endpoint", endpoint, "--model", MODEL_KEY])
    if desktop_bridge:
        electron = ROOT / "desktop-electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron"
        assert electron.is_file(), electron
        electron_args = []
        if os.environ.get("ASTRION_FIXTURE_OUTER_SEATBELT") == "1":
            # Chromium cannot nest its process sandbox inside a Seatbelt profile.
            # This synthetic fixture is already confined by the caller's outer profile.
            electron_args.append("--no-sandbox")
        command = [str(electron), *electron_args, str(HERE / "browser_desktop_bridge.mjs"), *command]
    with log.open("wb") as output:
        process = subprocess.Popen(
            command,
            env=env,
            cwd=workspace,
            # Keep the pipe open: ASTRION_DESKTOP_STOP_STDIN=1 is an exit
            # signal when the desktop launcher closes stdin.
            stdin=subprocess.PIPE,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    try:
        base.wait_port(port, process, log)
        listener = wait_for(
            f"{label} listener line",
            lambda: (
                match.group(1)
                if (
                    match := re.search(
                        r"Astrion Rust server listening on (127\.0\.0\.1:\d+)",
                        base.tail(log),
                    )
                )
                else None
            ),
            timeout=20,
        )
    except Exception:
        base.stop_process(process, log, label)
        raise
    host_port = int(listener.rsplit(":", 1)[1])
    host = base.Client(
        https=False,
        port=host_port,
        host=f"127.0.0.1:{host_port}",
        origin=f"http://127.0.0.1:{host_port}",
    )
    token = base.browser_login(host, PASSWORD, reject_empty=not desktop_bridge, label=label)
    status = host.request("GET", "/api/session-status").json()
    assert status.get("logged_in") is True, (label, status)
    connected = host.request(
        "POST",
        "/api/providers/connect",
        {
            "provider_id": "remote-tool-fixture",
            "name": "Remote Tool Fixture",
            "base_url": model_base_url,
        },
        headers={"X-CSRF-Token": token},
    ).json()
    assert connected.get("success") is True, (label, "provider connect", connected)
    provider = connected["provider"]
    assert [model["id"] for model in provider["models"]] == [MODEL_KEY], provider
    host.model_key = f"{provider['id']}/{MODEL_KEY}"
    return process, host, token


def write_catalog(path: Path, default_id: str, workspaces: list[tuple[str, str, Path]]) -> None:
    base.write_json(
        path,
        {
            "default_workspace_id": default_id,
            "workspaces": [
                {"workspace_id": workspace_id, "label": label, "path": str(root)}
                for workspace_id, label, root in workspaces
            ],
        },
    )


def share_status(host: dict, workspace_id: str) -> dict:
    return host["direct"].request(
        "GET", f"/api/remote/workspaces/{workspace_id}/sharing"
    ).json()


def set_share(host: dict, workspace_id: str, enabled: bool) -> None:
    status = share_status(host, workspace_id)
    assert status["success"] is True, status
    assert isinstance(status["enabled"], bool), status
    result = host["direct"].request(
        "PUT",
        f"/api/remote/workspaces/{workspace_id}/sharing",
        {"path": status["path"], "enabled": enabled},
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert result["success"] is True and result["enabled"] is enabled, result
    assert share_status(host, workspace_id)["enabled"] is enabled


def directory(host: dict) -> list[dict]:
    return host["direct"].request("GET", "/api/remote/workspaces").json()["workspaces"]


def wait_directory(host: dict, predicate, label: str) -> list[dict]:
    def read():
        rows = directory(host)
        return rows if predicate(rows) else None

    return wait_for(label, read)


def category_rows(host: dict, conversation_id: str | None) -> dict:
    query = "?workspace_id=default"
    if conversation_id:
        query += "&conversation_id=" + conversation_id
    data = host["direct"].request("GET", "/api/tool-settings" + query).json()
    assert data.get("success") is True, data
    return {row["id"]: row for row in data["categories"]}


def set_category(host: dict, conversation_id: str, enabled: bool) -> dict:
    data = host["direct"].request(
        "POST",
        f"/api/tool-settings?workspace_id=default&conversation_id={conversation_id}",
        {"category": "remote_workspace", "enabled": enabled},
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert data.get("success") is True, data
    rows = {row["id"]: row for row in data["categories"]}
    assert rows["remote_workspace"]["enabled"] is enabled, rows["remote_workspace"]
    assert category_rows(host, conversation_id)["remote_workspace"]["enabled"] is enabled
    return rows["remote_workspace"]


def create_conversation(host: dict, *, network_permission: str = "restricted") -> str:
    settings = {
        "model_key": host["direct"].model_key,
        "run_mode": "fast",
        "thinking_mode": False,
        "reasoning_effort": None,
        "work_mode": "execute",
        "permission_mode": "approval",
        "execution_mode": "sandbox",
        "network_permission": network_permission,
    }
    result = host["direct"].request(
        "POST",
        "/api/conversations?workspace_id=default",
        {"settings": settings},
        headers={"X-CSRF-Token": host["csrf"]},
        expected=(201,),
    ).json()
    conversation_id = result.get("conversation_id") or result.get("data", {}).get(
        "conversation_id"
    )
    if not conversation_id:
        # The Rust route keeps the newly created ID out of the 201 body; the
        # conversation list is the canonical way to recover it.
        listing = host["direct"].request(
            "GET", "/api/conversations?workspace_id=default&limit=1"
        ).json()
        conversations = listing.get("data", {}).get("conversations", [])
        assert len(conversations) == 1, listing
        conversation_id = conversations[0]["id"]
    assert isinstance(conversation_id, str) and conversation_id, result
    return conversation_id


def run_probe(host: dict, conversation_id: str, message: str) -> str:
    accepted = host["direct"].request(
        "POST",
        "/api/tasks?workspace_id=default",
        {
            "conversation_id": conversation_id,
            "message": message,
            "message_source": "user",
        },
        headers={"X-CSRF-Token": host["csrf"]},
        expected=(202,),
    ).json()
    assert accepted.get("success") is True, accepted
    task_id = accepted["data"]["task_id"]
    state = wait_for(
        f"task {message} terminal state",
        lambda: (
            value
            if (value := host["direct"].request(
                "GET", f"/api/tasks/{task_id}?workspace_id=default"
            ).json()["data"]).get("status") in ("succeeded", "failed", "cancelled")
            else None
        ),
        timeout=40,
    )
    assert state["status"] == "succeeded", state
    return task_id


def wait_result(provider: RemoteToolServer, call_id: str, message: str) -> dict:
    record = wait_for(
        f"model result {call_id}",
        lambda: next(
            (
                item
                for item in provider.requests
                if item["user"] == message and call_id in item["results"]
            ),
            None,
        ),
    )
    return record["results"][call_id]


def assert_disabled(result: dict) -> None:
    assert result.get("success") is False, result
    assert result.get("error_code") == "tool_disabled", result
    assert "禁用" in str(result.get("error", "")), result


def assert_device_listing(
    result: dict, b_device_id: str, *, shared: bool
) -> dict | None:
    """Assert the model-facing device envelope and its workspace exposure.

    The peer device must be present even when nothing is shared.  Its
    ``workspaces`` array is empty in that case, which also means no connectable
    target leaks; opening the workspace fills the same device with a target.
    """
    assert set(result) == {"success", "devices"}, result
    assert result["success"] is True, result
    devices = result["devices"]
    assert isinstance(devices, list) and len(devices) == 1, devices
    device = devices[0]
    assert set(device) == {"device", "device_name", "online", "workspaces"}, device
    assert device["device"] == b_device_id, device
    assert device["device_name"] == HOST_B_NAME, device
    assert isinstance(device["online"], bool), device
    assert device["online"] is True, device
    workspaces = device["workspaces"]
    assert isinstance(workspaces, list), device
    encoded = json.dumps(result, ensure_ascii=False)
    assert SECRET_B_LABEL not in encoded, result
    if not shared:
        assert workspaces == [], result
        assert "target" not in encoded, result
        assert OPEN_B_LABEL not in encoded, result
        return None
    assert len(workspaces) == 1, workspaces
    workspace = workspaces[0]
    assert set(workspace) == {"name", "target", "remembered"}, workspace
    assert workspace["name"] == OPEN_B_LABEL, workspace
    assert workspace["remembered"] is False, workspace
    assert re.fullmatch(r"[0-9a-f]{32}", workspace["target"]), workspace
    assert str(OPEN_B_LABEL) in encoded, result
    return workspace


def run_acceptance(root: Path, evidence: Path | None = None) -> list[str]:
    host_binary = Path(
        os.environ.get(
            "ASTRION_HEADLESS_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        )
    ).resolve()
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    base.step(f"Host binary: {host_binary}")
    base.step(f"Relay binary: {relay_binary}")

    process_logs = root / "process-logs"
    process_logs.mkdir(parents=True, exist_ok=True)
    env = base.fixture_environment(root)
    for key in base.DESKTOP_ENV_KEYS:
        env.pop(key, None)
    assert "ASTRION_DESKTOP_VERSION" not in env
    static = ROOT / "static"
    assert (static / "index.html").is_file(), "built frontend is missing"

    # Each Host gets its own HOME, data, logs and workspace catalog.  Host B
    # owns two workspaces: one open and one intentionally left closed.
    hosts: dict[str, dict] = {}
    for key, label, name in (
        ("a", LABEL_A, HOST_A_NAME),
        ("b", OPEN_B_LABEL, HOST_B_NAME),
    ):
        home = root / f"home-{key}"
        data = root / f"data-{key}"
        logs = root / f"logs-{key}"
        workspace = root / f"workspace-{key}"
        catalog = root / f"config-{key}" / "host_workspaces.json"
        for directory_path in (home, data, logs, workspace, catalog.parent):
            directory_path.mkdir(parents=True, exist_ok=True)
        host_env = {
            **env,
            "HOME": str(home),
            "USERPROFILE": str(home),
            "ASTRION_DATA_ROOT": str(root / f"astrion-{key}"),
            "DATA_DIR": str(data),
            "LOGS_DIR": str(logs),
            "HOST_WORKSPACES_FILE": str(catalog),
            "DEFAULT_PROJECT_PATH": str(workspace),
            "HOST_PROJECT_PATH": str(workspace),
            "ASTRION_DESKTOP_STOP_STDIN": "1",
        }
        hosts[key] = {
            "label": label,
            "name": name,
            "home": home,
            "data": data,
            "logs": logs,
            "workspace": workspace,
            "catalog": catalog,
            "env": host_env,
        }

    # Host B's closed workspace lives in the same isolated root but is never
    # named by the open-workspace flow.
    b_closed = root / "workspace-b-closed"
    b_closed.mkdir(parents=True, exist_ok=True)
    write_catalog(hosts["a"]["catalog"], "default", [("default", LABEL_A, hosts["a"]["workspace"])])
    write_catalog(
        hosts["b"]["catalog"],
        "default",
        [
            ("default", OPEN_B_LABEL, hosts["b"]["workspace"]),
            ("private", SECRET_B_LABEL, b_closed),
        ],
    )

    tls = base.TlsAuthority(root / "tls")
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )

    provider = RemoteToolServer(("127.0.0.1", 0))
    provider_thread = threading.Thread(target=provider.serve_forever, daemon=True)
    provider_thread.start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    relay_data = root / "relay-data"
    relay_log = process_logs / "relay.log"
    relay_process = None
    host_processes: dict[str, subprocess.Popen] = {}
    proxy = None
    evidence_lines: list[str] = []
    try:
        bootstrap = subprocess.run(
            [str(relay_binary), "bootstrap", str(relay_data)],
            env=env,
            cwd=root,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=60,
        )
        assert bootstrap.returncode == 0, bootstrap.stdout + bootstrap.stderr
        invite = next(
            (
                line.strip()
                for line in reversed(bootstrap.stdout.splitlines())
                if line.strip()
            ),
            "",
        )
        assert len(invite) == 43, "Relay bootstrap did not print an invite"

        relay_port = base.free_port()
        proxy = base.TlsProxy(tls, relay_port)
        proxy.start()
        relay_origin = f"https://localhost:{proxy.port}"
        with relay_log.open("wb") as output:
            relay_process = subprocess.Popen(
                [
                    str(relay_binary),
                    "serve",
                    str(relay_data),
                    relay_origin,
                    str(relay_port),
                ],
                env=env,
                cwd=root,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
        base.wait_port(relay_port, relay_process, relay_log)
        base.step(f"Relay listening on loopback HTTP {relay_port}")

        relay = base.Client(
            https=True,
            port=proxy.port,
            host=f"localhost:{proxy.port}",
            origin=relay_origin,
            server_name="localhost",
            context=tls.client_context(),
        )
        registered = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD, "invite": invite},
        ).json()
        assert registered.get("ok") is True, registered
        logged_in = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD},
        ).json()
        assert logged_in.get("ok") is True, logged_in
        profile = relay.request("GET", "/api/me").json()
        assert profile.get("name") == ACCOUNT and profile.get("admin") is True, profile
        evidence_lines.append("relay_synthetic_account=ok")
        base.step("Synthetic Relay account registered and logged in")

        # Launch both production Hosts against the local fake model.
        for key in ("a", "b"):
            host = hosts[key]
            process, direct, token = start_host(
                host_binary,
                host["env"],
                data=host["data"],
                workspace=host["workspace"],
                static=static,
                label=host["label"],
                log=process_logs / f"host-{key}.log",
                endpoint=endpoint,
                model_base_url=f"http://127.0.0.1:{model_port}/v1",
            )
            host_processes[key] = process
            host["direct"] = direct
            host["csrf"] = token
            before = direct.request("GET", "/api/remote/device").json()
            assert before.get("device") is None, (host["label"], before)
            host["device_id"] = base_pair(relay, direct, token, relay_origin, host["name"])
            base.step(f"{host['label']} paired")

        for key in ("a", "b"):
            base.wait_for(
                f"{hosts[key]['label']} Relay online",
                lambda key=key: _online(relay, hosts[key]["device_id"]),
                timeout=45,
            )
        evidence_lines.append("two_hosts_paired_and_online=ok")
        base.step("Both Hosts are approved and online at the Relay")

        # Host B starts with both workspaces closed.  Its private workspace is
        # never opened; the default one is toggled below to prove that the
        # model listing follows the live sharing state in one conversation.
        assert share_status(hosts["b"], "default")["enabled"] is False
        assert share_status(hosts["b"], "private")["enabled"] is False
        assert directory(hosts["a"]) == [], directory(hosts["a"])

        # Default-off category on a fresh conversation.  The local model emits
        # the call even if the schema is omitted, which exercises the Host-side
        # category guard instead of relying on the model's cooperation.
        draft = category_rows(hosts["a"], None)
        assert draft["remote_workspace"]["enabled"] is False, draft["remote_workspace"]
        conversation = create_conversation(hosts["a"])
        rows = category_rows(hosts["a"], conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        run_probe(hosts["a"], conversation, DEFAULT_PROBE)
        default_result = wait_result(provider, CALL_DEFAULT, DEFAULT_PROBE)
        assert_disabled(default_result)
        evidence_lines.append("remote_workspace_default_off_rejected=ok")
        base.step("Default-off remote_workspace rejected the model call")

        # Same conversation, still nothing shared: the account device must be
        # visible with online=true and an empty workspaces array.
        set_category(hosts["a"], conversation, True)
        run_probe(hosts["a"], conversation, UNSHARED_PROBE)
        unshared = wait_result(provider, CALL_UNSHARED, UNSHARED_PROBE)
        assert_device_listing(unshared, hosts["b"]["device_id"], shared=False)
        evidence_lines.append("remote_workspace_unshared_device_online_empty=ok")
        base.step("Enabled category still listed the unshared online device with no workspaces")

        # Open only Host B's default workspace.  The private workspace must
        # never appear to the peer or to the model.
        set_share(hosts["b"], "default", True)
        assert share_status(hosts["b"], "private")["enabled"] is False
        listed = wait_directory(
            hosts["a"],
            lambda rows: len(rows) == 1
            and rows[0].get("name") == OPEN_B_LABEL
            and rows[0].get("device") == hosts["b"]["device_id"],
            "Host B open workspace publication",
        )
        assert SECRET_B_LABEL not in json.dumps(listed, ensure_ascii=False), listed
        evidence_lines.append("peer_directory_only_open_workspace=ok")
        base.step("Host A sees only Host B's open workspace; the private one stays hidden")

        # The same conversation now sees the opened workspace's target.
        run_probe(hosts["a"], conversation, OPENED_PROBE)
        listing = wait_result(provider, CALL_OPENED, OPENED_PROBE)
        workspace = assert_device_listing(
            listing, hosts["b"]["device_id"], shared=True
        )
        opened_request = next(
            item
            for item in provider.requests
            if item["user"] == OPENED_PROBE
            and "results" in item
            and CALL_OPENED in item["results"]
        )
        assert LIST in opened_request["tools"], opened_request["tools"]
        assert CONNECT in opened_request["tools"], opened_request["tools"]
        assert all(name == LIST for name in provider.calls), provider.calls
        evidence_lines.append("remote_workspace_opened_device_online_target=ok")
        evidence_lines.append("remote_workspace_only_open_workspace=ok")
        evidence_lines.append("remote_workspace_connect_available_without_command=ok")
        base.step("Same conversation listed the opened device target and no path/command")

        # Revoking the share must keep the device visible but empty again.
        set_share(hosts["b"], "default", False)
        assert share_status(hosts["b"], "private")["enabled"] is False
        # wait_directory cannot represent an empty success ([] is falsy), so
        # wait on the negated directory directly for the revocation case.
        wait_for(
            "Host B revoked workspace removal",
            lambda: not directory(hosts["a"]),
        )
        run_probe(hosts["a"], conversation, REVOKED_PROBE)
        revoked = wait_result(provider, CALL_REVOKED, REVOKED_PROBE)
        assert_device_listing(revoked, hosts["b"]["device_id"], shared=False)
        evidence_lines.append("remote_workspace_revoked_device_online_empty=ok")
        base.step("Same conversation listed the revoked online device with no workspaces")

        # The same conversation switched back off must reject again.
        set_category(hosts["a"], conversation, False)
        run_probe(hosts["a"], conversation, DISABLED_PROBE)
        disabled_result = wait_result(provider, CALL_DISABLED, DISABLED_PROBE)
        assert_disabled(disabled_result)
        evidence_lines.append("remote_workspace_same_conversation_disabled_rejected=ok")
        base.step("Same-conversation disable rejected the next model call")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
    finally:
        for key, process in host_processes.items():
            base.stop_process(
                process, process_logs / f"host-{key}.log", f"Host {key.upper()}"
            )
        if relay_process is not None:
            base.stop_process(relay_process, relay_log, "Relay")
        if proxy is not None:
            proxy.close()
        provider.shutdown()
        provider.server_close()

    report = ["Astrion Remote two-Host remote workspace tool E2E: PASS"] + evidence_lines
    if evidence is not None:
        evidence.parent.mkdir(parents=True, exist_ok=True)
        evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
    return report


def _online(relay: base.Client, device_id: str) -> bool:
    for item in relay.request("GET", "/api/me").json().get("devices", []):
        if (
            item.get("id") == device_id
            and item.get("approved") is True
            and item.get("online") is True
            and item.get("kind") == "host"
        ):
            return True
    return False


def base_pair(
    relay: base.Client,
    host: base.Client,
    token: str,
    relay_origin: str,
    name: str,
) -> str:
    enrollment = relay.request("POST", "/api/enrollments", {}).json()
    code = enrollment.get("code")
    assert isinstance(code, str) and len(code) == 43, "bad enrollment code"
    paired = host.request(
        "POST",
        "/api/remote/device/pair",
        {"relay": relay_origin, "name": name, "code": code},
        headers={"X-CSRF-Token": token},
    ).json()
    assert paired.get("success") is True, (name, "pairing failed", paired)
    device_id = paired.get("device", {}).get("id")
    assert isinstance(device_id, str) and re.fullmatch(r"[0-9a-f]{32}", device_id), (
        name,
        paired,
    )
    approved = relay.request("POST", f"/api/devices/{device_id}/approve", {}).json()
    assert approved.get("ok") is True, (name, approved)
    return device_id


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--keep",
        action="store_true",
        help="keep the isolated temporary directory even after success",
    )
    parser.add_argument(
        "--evidence",
        type=Path,
        default=None,
        help="write a sanitized PASS report to this path",
    )
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-tool-", dir=TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        report = run_acceptance(root, evidence=args.evidence)
    except Exception:
        keep = True
        print(f"\nFAILED; isolated root kept for inspection: {root}", file=sys.stderr)
        traceback.print_exc()
        return 1
    finally:
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)
    print("\n".join(report), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
