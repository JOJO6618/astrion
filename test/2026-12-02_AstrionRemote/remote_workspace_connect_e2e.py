#!/usr/bin/env python3
"""Two-Host remote-workspace connect acceptance with a local fake model.

This is the connection counterpart to ``remote_workspace_tool_e2e.py``. It
reuses that fixture's isolated loopback Relay/TLS/Host plumbing and its Host
pairing, sharing, tool-category and task helpers, but drives a separate model
scenario:

1. ``list_remote_workspaces`` -> ``connect_remote_workspace``, user rejects the
   first request through the prompt approval HTTP API;
2. the same conversation lists again -> connect request approved once -> model
   reads ``AGENTS.md`` and a same-named file from the target Host's opened
   workspace;
3. ``connect_remote_workspace`` with ``@disconnect`` -> model reads a file in
   Host A's local workspace;
4. the remote-workspace category is switched off in the same conversation and
   a final connect call is rejected as ``tool_disabled``;
5. Host B is stopped for real; reading the same-named file while the target is
   still B must fail and must never silently fall back to Host A's copy.

Both Hosts are real production ``astrion-host`` processes on the same machine.
Nothing here uses a real Relay account, production credentials, a real model
provider, or any path outside the temporary fixture root.

The remote-connection consent uses the existing authenticated
``/api/tool-approvals`` pending/decision routes with
``approval_type=remote_workspace``. Decisions are ``approved`` or
``rejected``; ``remember:true`` requests a remembered grant, while omitting it
keeps the approval one-time. Only :func:`pending_connect_approval` /
:func:`decide_connect_approval` touch that payload.

Run explicitly with the worktree debug Host and release Relay::

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_connect_e2e.py \
        --evidence test/2026-12-02_AstrionRemote/remote_workspace_connect_e2e_evidence.txt

``ASTRION_HEADLESS_BIN`` and ``ASTRION_RELAY_BIN`` override the binaries.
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
from urllib.parse import quote, urlencode

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
PASSWORD = "remote-connect-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "remote-connect-e2e-owner"
HOST_A_NAME = "remote-connect-host-a"
HOST_B_NAME = "remote-connect-host-b"
LABEL_A = "Remote Connect Host A"
LABEL_B = "Remote Connect Host B"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT
DISCONNECT = "@disconnect"

DENY_PROBE = "REMOTE_CONNECT_DENY_PROBE"
CONNECT_PROBE = "REMOTE_CONNECT_FULL_PROBE"
DISABLED_PROBE = "REMOTE_CONNECT_DISABLED_PROBE"
OMIT_PROBE = "REMOTE_CONNECT_OMIT_PROBE"
REBIND_PROBE = "REMOTE_CONNECT_REBIND_PROBE"
OFFLINE_PROBE = "REMOTE_CONNECT_OFFLINE_PROBE"
CALL_DENY_LIST = "connect_deny_list"
CALL_DENY_CONNECT = "connect_deny_connect"
CALL_FULL_LIST = "connect_full_list"
CALL_FULL_CONNECT = "connect_full_connect"
CALL_FULL_AGENTS = "connect_full_agents"
CALL_FULL_SAME = "connect_full_same"
CALL_FULL_DISCONNECT = "connect_full_disconnect"
CALL_FULL_LOCAL = "connect_full_local"
CALL_DISABLED_CONNECT = "connect_disabled_connect"
CALL_OMIT_CONNECT = "connect_omit_connect"
CALL_REBIND_LIST = "connect_rebind_list"
CALL_REBIND_CONNECT = "connect_rebind_connect"
CALL_REBIND_READ = "connect_rebind_read"
CALL_OFFLINE_READ = "connect_offline_read"

REMOTE_AGENTS_MARKER = "REMOTE_CONNECT_TARGET_AGENTS_MARKER_7F31"
LOCAL_AGENTS_MARKER = "REMOTE_CONNECT_LOCAL_AGENTS_MARKER_9A42"
LOCAL_FILE_MARKER = "REMOTE_CONNECT_LOCAL_FILE_MARKER_C5D8"
REMOTE_SAME_MARKER = "REMOTE_CONNECT_TARGET_SAME_NAME_MARKER_2B64"
LOCAL_SAME_MARKER = "REMOTE_CONNECT_LOCAL_SAME_NAME_MARKER_D1E9"


def wait_for(label: str, read, *, timeout: float = 40.0):
    return base.wait_for(label, read, timeout=timeout, interval=0.2)


def answer_chunk(handler: BaseHTTPRequestHandler, delta: dict, finish: str | None = None) -> None:
    event = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
    handler.wfile.write(("data: " + json.dumps(event, ensure_ascii=False) + "\n\n").encode())
    handler.wfile.flush()


def result_of(messages: list[dict], call_id: str) -> dict | None:
    for message in messages:
        if message.get("role") != "tool" or message.get("tool_call_id") != call_id:
            continue
        raw = message.get("content")
        try:
            return json.loads(raw) if isinstance(raw, str) else raw
        except json.JSONDecodeError:
            return {"raw": raw}
    return None


def first_target(result: dict) -> str:
    assert result.get("success") is True, result
    devices = result.get("devices")
    assert isinstance(devices, list) and len(devices) == 1, result
    workspaces = devices[0].get("workspaces")
    assert isinstance(workspaces, list) and len(workspaces) == 1, result
    target = workspaces[0].get("target")
    assert isinstance(target, str) and re.fullmatch(r"[0-9a-f]{32}", target), result
    return target


class ConnectModel(BaseHTTPRequestHandler):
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
            length = int(self.headers.get("Content-Length") or "0")
            body = json.loads(self.rfile.read(length)) if length else {}
            tools = [tool["function"]["name"] for tool in body.get("tools", [])]
            messages = body.get("messages", [])
            user = next(
                (
                    message.get("content")
                    for message in reversed(messages)
                    if message.get("role") == "user"
                    and isinstance(message.get("content"), str)
                ),
                "",
            )
            results = {}
            for message in messages:
                if message.get("role") != "tool":
                    continue
                call_id = message.get("tool_call_id")
                if isinstance(call_id, str):
                    results[call_id] = result_of([message], call_id)
            with self.server.lock:
                self.server.requests.append(
                    {"user": user, "tools": tools, "results": results}
                )
            self._user = user
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            self.respond(user, results)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception as error:  # record rather than hanging the Host task
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, "remote connect fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if DENY_PROBE in user:
            if results.get(CALL_DENY_CONNECT) is not None:
                self.answer("connect denial result observed")
            elif results.get(CALL_DENY_LIST) is not None:
                self.tool_call(
                    CONNECT,
                    {
                        "intent": "连接列表中的远程工作区",
                        "target": first_target(results[CALL_DENY_LIST]),
                    },
                    CALL_DENY_CONNECT,
                )
            else:
                self.tool_call(
                    LIST,
                    {"intent": "列出已开放的远程工作区"},
                    CALL_DENY_LIST,
                )
        elif CONNECT_PROBE in user:
            if results.get(CALL_FULL_LOCAL) is not None:
                self.answer("remote connect full flow observed")
            elif results.get(CALL_FULL_DISCONNECT) is not None:
                self.tool_call(
                    "read_file",
                    {"path": "LOCAL_PROBE.md", "type": "read", "intent": "读取本机测试文件"},
                    CALL_FULL_LOCAL,
                )
            elif results.get(CALL_FULL_SAME) is not None:
                self.tool_call(
                    CONNECT,
                    {"intent": "返回本机工作区", "target": DISCONNECT},
                    CALL_FULL_DISCONNECT,
                )
            elif results.get(CALL_FULL_AGENTS) is not None:
                self.tool_call(
                    "read_file",
                    {"path": "SAME_NAME.md", "type": "read", "intent": "读取目标同名测试文件"},
                    CALL_FULL_SAME,
                )
            elif results.get(CALL_FULL_CONNECT) is not None:
                self.tool_call(
                    "read_file",
                    {"path": "AGENTS.md", "type": "read", "intent": "读取目标工作区约定"},
                    CALL_FULL_AGENTS,
                )
            elif results.get(CALL_FULL_LIST) is not None:
                self.tool_call(
                    CONNECT,
                    {
                        "intent": "连接已开放的远程工作区",
                        "target": first_target(results[CALL_FULL_LIST]),
                    },
                    CALL_FULL_CONNECT,
                )
            else:
                self.tool_call(
                    LIST,
                    {"intent": "列出已开放的远程工作区"},
                    CALL_FULL_LIST,
                )
        elif DISABLED_PROBE in user:
            if results.get(CALL_DISABLED_CONNECT) is not None:
                self.answer("disabled connect result observed")
            else:
                self.tool_call(
                    CONNECT,
                    {"intent": "验证已关闭的远程工作区类别", "target": "0" * 32},
                    CALL_DISABLED_CONNECT,
                )
        elif OMIT_PROBE in user:
            if results.get(CALL_OMIT_CONNECT) is not None:
                self.answer("omit-disabled connect result observed")
            else:
                # No prior list: with omit_disabled_tools=true the disabled
                # connect schema must be absent, so this deliberately skips
                # list and sends an otherwise unusable target.  Rejection by
                # the tool-category guard happens before target resolution.
                self.tool_call(
                    CONNECT,
                    {"intent": "验证省略已禁用工具时的拒绝", "target": "0" * 32},
                    CALL_OMIT_CONNECT,
                )
        elif REBIND_PROBE in user:
            if results.get(CALL_REBIND_READ) is not None:
                self.answer("rebound same-name read observed")
            elif results.get(CALL_REBIND_CONNECT) is not None:
                self.tool_call(
                    "read_file",
                    {"path": "SAME_NAME.md", "type": "read", "intent": "确认重建绑定后读目标同名文件"},
                    CALL_REBIND_READ,
                )
            elif results.get(CALL_REBIND_LIST) is not None:
                self.tool_call(
                    CONNECT,
                    {
                        "intent": "重新连接已开放的远程工作区",
                        "target": first_target(results[CALL_REBIND_LIST]),
                    },
                    CALL_REBIND_CONNECT,
                )
            else:
                self.tool_call(
                    LIST,
                    {"intent": "重新列出已开放的远程工作区"},
                    CALL_REBIND_LIST,
                )
        elif OFFLINE_PROBE in user:
            if results.get(CALL_OFFLINE_READ) is not None:
                self.answer("offline same-name read result observed")
            else:
                self.tool_call(
                    "read_file",
                    {"path": "SAME_NAME.md", "type": "read", "intent": "验证停止远端后不回落本机"},
                    CALL_OFFLINE_READ,
                )
        else:
            self.answer("remote connect fixture observed an unrelated request")

    def answer(self, text: str) -> None:
        answer_chunk(self, {"content": text}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def tool_call(self, name: str, arguments: dict, call_id: str) -> None:
        with self.server.lock:
            self.server.calls.append(
                {
                    "user": self._user,
                    "name": name,
                    "arguments": arguments,
                    "call_id": call_id,
                }
            )
        answer_chunk(
            self,
            {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": call_id,
                        "type": "function",
                        "function": {
                            "name": name,
                            "arguments": json.dumps(arguments, ensure_ascii=False),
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


class ConnectServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, ConnectModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def pending_connect_approval(host: dict, conversation_id: str, *, timeout: float = 40.0) -> dict:
    """Return the pending connect approval for this conversation.

    The remote-connection consent is expected to use the existing authenticated
    tool-approval surface. If the product settles on a separate connection
    endpoint or on additional payload fields, only this function and
    :func:`decide_connect_approval` need to be updated.
    """

    def read():
        query = urlencode({"conversation_id": conversation_id})
        data = host["direct"].request(
            "GET", f"/api/tool-approvals/pending?{query}"
        ).json()
        assert data.get("success") is True, data
        for item in data.get("items", []):
            if item.get("approval_type") == "remote_workspace":
                return item
            # Keep a conservative fallback for a product-side tool-name
            # spelling change; never accept an unrelated write/command item.
            if item.get("tool_name") == CONNECT:
                return item
            arguments = item.get("arguments")
            if isinstance(arguments, dict) and arguments.get("target"):
                if "connect" in str(item.get("tool_name", "")).lower():
                    return item
        return None

    return wait_for("pending remote connect approval", read, timeout=timeout)


def decide_connect_approval(
    host: dict, approval: dict, decision: str, *, remember: bool = False
) -> dict:
    approval_id = approval.get("approval_id") or approval.get("id")
    assert isinstance(approval_id, str) and approval_id, approval
    body = {"decision": decision}
    if decision == "approved" and remember:
        body["remember"] = True
    result = host["direct"].request(
        "POST",
        f"/api/tool-approvals/{quote(approval_id, safe='')}/decision",
        body,
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert result.get("success") is True, result
    return result


def start_probe(host: dict, conversation_id: str, message: str) -> str:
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
    return accepted["data"]["task_id"]


def wait_task(
    host: dict, task_id: str, *, timeout: float = 90.0, allow_failure: bool = False
) -> dict:
    def terminal():
        data = host["direct"].request(
            "GET", f"/api/tasks/{task_id}?workspace_id=default"
        ).json()["data"]
        return data if data.get("status") in ("succeeded", "failed", "cancelled", "stopped") else None

    state = wait_for(f"task {task_id} terminal state", terminal, timeout=timeout)
    if not allow_failure:
        assert state.get("status") == "succeeded", state
    return state


def record_for(provider: ConnectServer, message: str) -> dict:
    return next(item for item in provider.requests if item["user"] == message)


def calls_for(provider: ConnectServer, message: str) -> list[str]:
    return [item["name"] for item in provider.calls if item["user"] == message]


def set_omit_disabled_tools(host: dict, enabled: bool) -> None:
    result = host["direct"].request(
        "POST",
        "/api/personalization?workspace_id=default",
        {"omit_disabled_tools": enabled},
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert result.get("success") is True, result
    config = host["direct"].request(
        "GET", "/api/personalization?workspace_id=default"
    ).json()["data"]
    assert config.get("omit_disabled_tools") is enabled, config


def assert_device_listing(result: dict, device_id: str) -> dict:
    """Assert the one visible peer and its single opened workspace.

    This fixture uses its own device/workspace names, so the shared helper in
    ``remote_workspace_tool_e2e`` (which hardcodes that fixture's names) cannot
    be used directly.
    """
    assert result.get("success") is True, result
    devices = result.get("devices")
    assert isinstance(devices, list) and len(devices) == 1, devices
    device = devices[0]
    assert device.get("device") == device_id, device
    assert device.get("device_name") == HOST_B_NAME, device
    assert device.get("online") is True, device
    workspaces = device.get("workspaces")
    assert isinstance(workspaces, list) and len(workspaces) == 1, workspaces
    workspace = workspaces[0]
    assert workspace.get("name") == LABEL_B, workspace
    assert workspace.get("remembered") is False, workspace
    assert isinstance(workspace.get("target"), str), workspace
    assert re.fullmatch(r"[0-9a-f]{32}", workspace["target"]), workspace
    return workspace


def wait_model_result(
    provider: ConnectServer, call_id: str, message: str, *, timeout: float = 90.0
) -> dict:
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
        timeout=timeout,
    )
    result = record["results"][call_id]
    assert isinstance(result, dict), result
    return result


def assert_connect_denied(result: dict) -> None:
    assert result.get("success") is False, result
    encoded = json.dumps(result, ensure_ascii=False).lower()
    assert any(
        token in encoded
        for token in ("denied", "rejected", "not approved", "拒绝", "未允许", "未获批准")
    ), result


def start_local_relay(root: Path, env: dict[str, str], tls, process_logs: Path):
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    assert relay_binary is not None, "Relay binary not found"
    relay_data = root / "relay-data"
    relay_log = process_logs / "relay.log"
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
    relay = base.Client(
        https=True,
        port=proxy.port,
        host=f"localhost:{proxy.port}",
        origin=relay_origin,
        server_name="localhost",
        context=tls.client_context(),
    )
    return relay, proxy, relay_process, relay_log, invite, relay_origin


def prepare_hosts(root: Path, env_base: dict[str, str]) -> dict[str, dict]:
    hosts: dict[str, dict] = {}
    for key, label, name in (
        ("a", LABEL_A, HOST_A_NAME),
        ("b", LABEL_B, HOST_B_NAME),
    ):
        home = root / f"home-{key}"
        data = root / f"data-{key}"
        logs = root / f"logs-{key}"
        workspace = root / f"workspace-{key}"
        catalog = root / f"config-{key}" / "host_workspaces.json"
        for directory_path in (home, data, logs, workspace, catalog.parent):
            directory_path.mkdir(parents=True, exist_ok=True)
        host_env = {
            **env_base,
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
    fixture.write_catalog(
        hosts["a"]["catalog"],
        "default",
        [("default", LABEL_A, hosts["a"]["workspace"])],
    )
    fixture.write_catalog(
        hosts["b"]["catalog"],
        "default",
        [("default", LABEL_B, hosts["b"]["workspace"])],
    )
    (hosts["a"]["workspace"] / "AGENTS.md").write_text(
        f"# Local A\n\n{LOCAL_AGENTS_MARKER}\n", encoding="utf-8"
    )
    (hosts["a"]["workspace"] / "LOCAL_PROBE.md").write_text(
        f"# Local probe\n\n{LOCAL_FILE_MARKER}\n", encoding="utf-8"
    )
    (hosts["b"]["workspace"] / "AGENTS.md").write_text(
        f"# Target B\n\n{REMOTE_AGENTS_MARKER}\n", encoding="utf-8"
    )
    # Both workspaces deliberately have a file with the same name and different
    # content. When the target disappears, a local fallback would be visible.
    (hosts["a"]["workspace"] / "SAME_NAME.md").write_text(
        f"# Local same-name\n\n{LOCAL_SAME_MARKER}\n", encoding="utf-8"
    )
    (hosts["b"]["workspace"] / "SAME_NAME.md").write_text(
        f"# Target same-name\n\n{REMOTE_SAME_MARKER}\n", encoding="utf-8"
    )
    return hosts


def run_acceptance(root: Path, evidence: Path | None = None) -> list[str]:
    host_binary = Path(
        os.environ.get(
            "ASTRION_HEADLESS_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        )
    ).resolve()
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    assert relay_binary is not None, "Relay binary not found"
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

    tls = base.TlsAuthority(root / "tls")
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    hosts = prepare_hosts(root, env)
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )

    provider = ConnectServer(("127.0.0.1", 0))
    provider_thread = threading.Thread(target=provider.serve_forever, daemon=True)
    provider_thread.start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    host_processes: dict[str, subprocess.Popen] = {}
    relay_process = None
    proxy = None
    evidence_lines: list[str] = []
    try:
        relay, proxy, relay_process, relay_log, invite, relay_origin = start_local_relay(
            root, env, tls, process_logs
        )
        base.step(f"Relay listening on loopback HTTP {proxy.port}")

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

        for key in ("a", "b"):
            host = hosts[key]
            process, direct, token = fixture.start_host(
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
            host["device_id"] = fixture.base_pair(
                relay, direct, token, relay_origin, host["name"]
            )
            base.step(f"{host['label']} paired")

        for key in ("a", "b"):
            fixture.wait_for(
                f"{hosts[key]['label']} Relay online",
                lambda key=key: fixture._online(relay, hosts[key]["device_id"]),
                timeout=45,
            )
        evidence_lines.append("two_hosts_paired_and_online=ok")
        base.step("Both Hosts are approved and online at the Relay")

        a = hosts["a"]
        b = hosts["b"]
        assert fixture.share_status(b, "default")["enabled"] is False
        fixture.set_share(b, "default", True)
        fixture.wait_directory(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == b["device_id"],
            "Host B workspace publication",
        )
        evidence_lines.append("peer_opened_workspace=ok")

        conversation = fixture.create_conversation(a)
        rows = fixture.category_rows(a, conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        fixture.set_category(a, conversation, True)
        base.step("remote_workspace category enabled in the test conversation")

        # 1. First connect request must be refused by the user.
        deny_task = start_probe(a, conversation, DENY_PROBE)
        deny_pending = pending_connect_approval(a, conversation)
        assert deny_pending.get("approval_type") == "remote_workspace", deny_pending
        assert deny_pending.get("tool_name") == CONNECT, deny_pending
        deny_target = (deny_pending.get("arguments") or {}).get("target")
        assert isinstance(deny_target, str) and re.fullmatch(r"[0-9a-f]{32}", deny_target), deny_pending
        decide_connect_approval(a, deny_pending, "rejected")
        wait_task(a, deny_task)
        deny_list = fixture.wait_result(provider, CALL_DENY_LIST, DENY_PROBE)
        assert_device_listing(deny_list, b["device_id"])
        deny_result = fixture.wait_result(provider, CALL_DENY_CONNECT, DENY_PROBE)
        assert_connect_denied(deny_result)
        assert calls_for(provider, DENY_PROBE) == [LIST, CONNECT]
        evidence_lines.append("remote_connect_user_rejected=ok")
        base.step("First connect request was rejected by the user")

        # 2. Same conversation, same target: approve once and verify the model
        #    is actually reading the target workspace's AGENTS.md.
        full_task = start_probe(a, conversation, CONNECT_PROBE)
        full_pending = pending_connect_approval(a, conversation)
        assert full_pending.get("approval_type") == "remote_workspace", full_pending
        assert full_pending.get("tool_name") == CONNECT, full_pending
        assert full_pending.get("approval_id") != deny_pending.get("approval_id")
        decide_connect_approval(a, full_pending, "approved")
        wait_task(a, full_task)

        full_record = record_for(provider, CONNECT_PROBE)
        assert LIST in full_record["tools"], full_record["tools"]
        assert CONNECT in full_record["tools"], full_record["tools"]
        full_list = fixture.wait_result(provider, CALL_FULL_LIST, CONNECT_PROBE)
        assert_device_listing(full_list, b["device_id"])
        connect_result = fixture.wait_result(provider, CALL_FULL_CONNECT, CONNECT_PROBE)
        assert connect_result.get("success") is True, connect_result
        assert connect_result.get("device_name") == HOST_B_NAME, connect_result
        assert connect_result.get("workspace_name") == LABEL_B, connect_result
        remote_read = fixture.wait_result(provider, CALL_FULL_AGENTS, CONNECT_PROBE)
        assert remote_read.get("success") is True, remote_read
        assert REMOTE_AGENTS_MARKER in remote_read.get("content", ""), remote_read
        assert LOCAL_AGENTS_MARKER not in remote_read.get("content", ""), remote_read
        same_remote = fixture.wait_result(provider, CALL_FULL_SAME, CONNECT_PROBE)
        assert same_remote.get("success") is True, same_remote
        assert REMOTE_SAME_MARKER in same_remote.get("content", ""), same_remote
        assert LOCAL_SAME_MARKER not in same_remote.get("content", ""), same_remote
        assert calls_for(provider, CONNECT_PROBE) == [
            LIST,
            CONNECT,
            "read_file",
            "read_file",
            CONNECT,
            "read_file",
        ], calls_for(provider, CONNECT_PROBE)
        evidence_lines.append("remote_connect_approved_once=ok")
        evidence_lines.append("remote_workspace_agents_md_read=ok")
        evidence_lines.append("remote_workspace_same_name_baseline=ok")
        base.step("Approved once and read AGENTS.md plus the target same-name file")

        # 3. Disconnect and prove the next read comes from Host A.
        disconnect_result = fixture.wait_result(
            provider, CALL_FULL_DISCONNECT, CONNECT_PROBE
        )
        assert disconnect_result.get("success") is True, disconnect_result
        local_read = fixture.wait_result(provider, CALL_FULL_LOCAL, CONNECT_PROBE)
        assert local_read.get("success") is True, local_read
        assert LOCAL_FILE_MARKER in local_read.get("content", ""), local_read
        assert REMOTE_AGENTS_MARKER not in local_read.get("content", ""), local_read
        evidence_lines.append("remote_workspace_disconnect=ok")
        evidence_lines.append("local_test_file_read=ok")
        base.step("Disconnected and read the local Host A test file")

        grants = a["direct"].request("GET", "/api/remote/device").json().get("grants")
        assert grants == [], grants
        evidence_lines.append("remote_connect_once_no_persistent_grant=ok")

        # 4. Disable the category in the same conversation; a connect call must
        #    be rejected before any target lookup or approval.
        fixture.set_category(a, conversation, False)
        disabled_task = start_probe(a, conversation, DISABLED_PROBE)
        wait_task(a, disabled_task)
        disabled_result = fixture.wait_result(
            provider, CALL_DISABLED_CONNECT, DISABLED_PROBE
        )
        fixture.assert_disabled(disabled_result)
        disabled_record = record_for(provider, DISABLED_PROBE)
        # Project contract: omit_disabled_tools=false keeps disabled tool
        # declarations in the model schema and rejects them only at execution.
        assert LIST in disabled_record["tools"], disabled_record["tools"]
        assert CONNECT in disabled_record["tools"], disabled_record["tools"]
        assert calls_for(provider, DISABLED_PROBE) == [CONNECT]
        evidence_lines.append("remote_workspace_default_off_schema_retained=ok")
        evidence_lines.append("remote_workspace_disabled_connect_rejected=ok")
        base.step(
            "Default preference kept disabled declarations and the guard rejected the call"
        )

        # 4b. With omit_disabled_tools=true, the disabled declarations must be
        # absent from the model schema; an attempted call is still rejected.
        omit_conversation = fixture.create_conversation(a)
        fixture.set_category(a, omit_conversation, False)
        set_omit_disabled_tools(a, True)
        omit_task = start_probe(a, omit_conversation, OMIT_PROBE)
        wait_task(a, omit_task)
        omit_result = fixture.wait_result(provider, CALL_OMIT_CONNECT, OMIT_PROBE)
        fixture.assert_disabled(omit_result)
        omit_record = record_for(provider, OMIT_PROBE)
        assert LIST not in omit_record["tools"], omit_record["tools"]
        assert CONNECT not in omit_record["tools"], omit_record["tools"]
        assert calls_for(provider, OMIT_PROBE) == [CONNECT]
        set_omit_disabled_tools(a, False)
        evidence_lines.append("remote_workspace_omit_disabled_schema_hidden=ok")
        evidence_lines.append("remote_workspace_omit_disabled_connect_rejected=ok")
        base.step(
            "omit_disabled_tools=true hid the declarations and the guard rejected the call"
        )

        # 5. Re-enable the category and establish a fresh binding. This is the
        #    binding that survives into the stopped-Host step; reading through
        #    a conversation with no binding would prove nothing about fallback.
        fixture.set_category(a, conversation, True)
        rebind_task = start_probe(a, conversation, REBIND_PROBE)
        rebind_pending = pending_connect_approval(a, conversation)
        assert rebind_pending.get("approval_type") == "remote_workspace", rebind_pending
        assert rebind_pending.get("approval_id") not in {
            deny_pending.get("approval_id"),
            full_pending.get("approval_id"),
        }, rebind_pending
        decide_connect_approval(a, rebind_pending, "approved")
        wait_task(a, rebind_task)
        rebind_record = record_for(provider, REBIND_PROBE)
        assert LIST in rebind_record["tools"], rebind_record["tools"]
        assert CONNECT in rebind_record["tools"], rebind_record["tools"]
        rebind_list = fixture.wait_result(provider, CALL_REBIND_LIST, REBIND_PROBE)
        assert_device_listing(rebind_list, b["device_id"])
        rebind_connect = fixture.wait_result(
            provider, CALL_REBIND_CONNECT, REBIND_PROBE
        )
        assert rebind_connect.get("success") is True, rebind_connect
        assert rebind_connect.get("device_name") == HOST_B_NAME, rebind_connect
        assert rebind_connect.get("workspace_name") == LABEL_B, rebind_connect
        rebind_read = fixture.wait_result(provider, CALL_REBIND_READ, REBIND_PROBE)
        assert rebind_read.get("success") is True, rebind_read
        assert REMOTE_SAME_MARKER in rebind_read.get("content", ""), rebind_read
        assert LOCAL_SAME_MARKER not in rebind_read.get("content", ""), rebind_read
        assert calls_for(provider, REBIND_PROBE) == [
            LIST,
            CONNECT,
            "read_file",
        ], calls_for(provider, REBIND_PROBE)
        evidence_lines.append("remote_rebind_after_category_reenable=ok")
        base.step("Re-enabled the category and rebound to Host B for a successful read")

        # 6. Last, stop Host B for real. This same binding is still targeted at
        #    B, so reading SAME_NAME.md must fail and must never return a
        #    successful A result. A local fallback would expose A's marker.
        b_process = host_processes.pop("b", None)
        assert b_process is not None, "Host B process was already stopped"
        base.step("Stopping Host B to prove the remote target never falls back to A")
        base.stop_process(b_process, process_logs / "host-b.log", "Host B")
        assert b_process.poll() is not None, "Host B did not stop"

        def b_offline() -> bool:
            for item in relay.request("GET", "/api/me").json().get("devices", []):
                if item.get("id") == b["device_id"]:
                    return item.get("approved") is True and item.get("online") is False
            return False

        wait_for("Host B offline at Relay", b_offline, timeout=75)
        offline_task = start_probe(a, conversation, OFFLINE_PROBE)
        wait_task(a, offline_task, timeout=120, allow_failure=True)
        offline_result = wait_model_result(
            provider, CALL_OFFLINE_READ, OFFLINE_PROBE, timeout=90
        )
        assert offline_result.get("success") is False, offline_result
        encoded_offline = json.dumps(offline_result, ensure_ascii=False)
        assert LOCAL_SAME_MARKER not in encoded_offline, offline_result
        assert REMOTE_SAME_MARKER not in encoded_offline, offline_result
        assert calls_for(provider, OFFLINE_PROBE) == ["read_file"]
        evidence_lines.append("remote_target_stopped_no_local_fallback=ok")
        base.step("Stopped Host B; same-name read failed without Host A fallback")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
        report = ["Astrion Remote connect E2E: PASS"] + evidence_lines
        if evidence is not None:
            evidence.parent.mkdir(parents=True, exist_ok=True)
            evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
        return report
    finally:
        for key, process in host_processes.items():
            base.stop_process(
                process, process_logs / f"host-{key}.log", f"Host {key.upper()}"
            )
        if relay_process is not None:
            base.stop_process(relay_process, process_logs / "relay.log", "Relay")
        if proxy is not None:
            proxy.close()
        # Keep a credential-free trace of the fake-model turns so a failed
        # approval wait can be diagnosed without re-running the whole fixture.
        try:
            (process_logs / "model-events.json").write_text(
                json.dumps(
                    {"requests": provider.requests, "calls": provider.calls},
                    ensure_ascii=False,
                    indent=2,
                ),
                encoding="utf-8",
            )
        except OSError:
            pass
        provider.shutdown()
        provider.server_close()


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
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-connect-", dir=TMP_ROOT))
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
