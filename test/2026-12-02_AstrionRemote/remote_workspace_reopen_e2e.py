#!/usr/bin/env python3
"""Remote workspace close/reopen generation acceptance.

This is an isolated two-Host + loopback Relay test for one narrow lifecycle:

1. Host A connects to a shared Host B workspace and remembers the consent;
2. Host B closes the same share, then opens it again (same share identity);
3. A's old binding must fail closed on both the closed and reopened states,
   without reading Host A's same-named local fallback;
4. a new conversation may reuse the still-valid remembered grant and read the
   reopened workspace's new generation.

The fixture root, Relay, TLS material, account and model are all synthetic and
temporary.  No production credential, path or process is touched.

Usage::

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_reopen_e2e.py \\
        --evidence test/2026-12-02_AstrionRemote/remote_workspace_reopen_e2e_evidence.txt

``ASTRION_HEADLESS_BIN`` and ``ASTRION_RELAY_BIN`` override the binaries.
"""
from __future__ import annotations

import argparse
import json
import os
import re
import secrets
import shutil
import sqlite3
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
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
PASSWORD = "remote-reopen-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "remote-reopen-e2e-owner"
HOST_A_NAME = "remote-reopen-host-a"
HOST_B_NAME = "remote-reopen-host-b"
LABEL_A = "Remote Reopen Host A"
LABEL_B = "Remote Reopen Workspace"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT

INITIAL_PROBE = "REMOTE_REOPEN_INITIAL_PROBE"
STALE_CLOSED_PROBE = "REMOTE_REOPEN_STALE_CLOSED_PROBE"
STALE_REOPEN_PROBE = "REMOTE_REOPEN_STALE_REOPEN_PROBE"
NEW_PROBE = "REMOTE_REOPEN_NEW_PROBE"

CALL_INITIAL_LIST = "reopen_initial_list"
CALL_INITIAL_CONNECT = "reopen_initial_connect"
CALL_INITIAL_READ = "reopen_initial_read"
CALL_STALE_CLOSED_READ = "reopen_stale_closed_read"
CALL_STALE_REOPEN_READ = "reopen_stale_reopen_read"
CALL_NEW_LIST = "reopen_new_list"
CALL_NEW_CONNECT = "reopen_new_connect"
CALL_NEW_READ = "reopen_new_read"

LOCAL_MARKER = "REMOTE_REOPEN_LOCAL_SAME_NAME_MARKER_6D2A"
GEN1_MARKER = "REMOTE_REOPEN_TARGET_GEN1_MARKER_9E31"
GEN2_MARKER = "REMOTE_REOPEN_TARGET_GEN2_MARKER_4B57"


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


class ReopenModel(BaseHTTPRequestHandler):
    """Stateful fake SSE provider for the close/reopen probes."""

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
                self.server.requests.append({"user": user, "tools": tools, "results": results})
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
                self.send_error(500, "remote reopen fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if INITIAL_PROBE in user:
            self._connect_flow(
                results, CALL_INITIAL_LIST, CALL_INITIAL_CONNECT, CALL_INITIAL_READ
            )
        elif NEW_PROBE in user:
            self._connect_flow(results, CALL_NEW_LIST, CALL_NEW_CONNECT, CALL_NEW_READ)
        elif STALE_CLOSED_PROBE in user:
            self._read_flow(results, CALL_STALE_CLOSED_READ)
        elif STALE_REOPEN_PROBE in user:
            self._read_flow(results, CALL_STALE_REOPEN_READ)
        else:
            self.answer("remote reopen fixture observed an unrelated request")

    def _connect_flow(
        self, results: dict[str, dict | None], list_id: str, connect_id: str, read_id: str
    ) -> None:
        if results.get(read_id) is not None:
            self.answer("remote reopen target read observed")
        elif results.get(connect_id) is not None:
            self.tool_call(
                "read_file",
                {"path": "SAME_NAME.md", "type": "read", "intent": "读取重开目标同名文件"},
                read_id,
            )
        elif results.get(list_id) is not None:
            self.tool_call(
                CONNECT,
                {"intent": "连接已开放的远程工作区", "target": first_target(results[list_id])},
                connect_id,
            )
        else:
            self.tool_call(LIST, {"intent": "列出已开放的远程工作区"}, list_id)

    def _read_flow(self, results: dict[str, dict | None], read_id: str) -> None:
        if results.get(read_id) is not None:
            self.answer("stale remote read observed")
        else:
            self.tool_call(
                "read_file",
                {"path": "SAME_NAME.md", "type": "read", "intent": "验证旧绑定不回落本机"},
                read_id,
            )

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


class ReopenServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, ReopenModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def prepare_hosts(root: Path, env_base: dict[str, str]) -> dict[str, dict]:
    hosts: dict[str, dict] = {}
    for key, label, name in (("a", LABEL_A, HOST_A_NAME), ("b", LABEL_B, HOST_B_NAME)):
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
            "key": key,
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
    (hosts["a"]["workspace"] / "SAME_NAME.md").write_text(
        f"# Local same-name\n\n{LOCAL_MARKER}\n", encoding="utf-8"
    )
    (hosts["b"]["workspace"] / "SAME_NAME.md").write_text(
        f"# Target generation 1\n\n{GEN1_MARKER}\n", encoding="utf-8"
    )
    return hosts


def environment_path(conversation: str) -> str:
    return (
        "/api/remote/workspaces/default/conversations/"
        + quote(conversation, safe="")
        + "/environment"
    )


def environment_snapshot(host: dict, conversation: str) -> dict:
    return host["direct"].request("GET", environment_path(conversation)).json()


def pending_remote(host: dict, conversation: str) -> list[dict]:
    query = urlencode({"conversation_id": conversation})
    data = host["direct"].request(
        "GET", f"/api/tool-approvals/pending?{query}"
    ).json()
    assert data.get("success") is True, data
    return [
        item
        for item in data.get("items", [])
        if item.get("approval_type") == "remote_workspace"
        or item.get("tool_name") == CONNECT
    ]


def assert_listing(
    result: dict, device_id: str, *, remembered: bool
) -> dict:
    assert result.get("success") is True, result
    devices = result.get("devices")
    assert isinstance(devices, list) and len(devices) == 1, result
    device = devices[0]
    assert device.get("device") == device_id, device
    assert device.get("device_name") == HOST_B_NAME, device
    assert device.get("online") is True, device
    workspaces = device.get("workspaces")
    assert isinstance(workspaces, list) and len(workspaces) == 1, workspaces
    workspace = workspaces[0]
    assert workspace.get("name") == LABEL_B, workspace
    assert workspace.get("remembered") is remembered, workspace
    assert isinstance(workspace.get("target"), str), workspace
    assert re.fullmatch(r"[0-9a-f]{32}", workspace["target"]), workspace
    return workspace


def assert_fail_closed(result: dict) -> str:
    assert result.get("success") is False, result
    encoded = json.dumps(result, ensure_ascii=False)
    for marker in (LOCAL_MARKER, GEN1_MARKER, GEN2_MARKER):
        assert marker not in encoded, result
    error = result.get("error") or result.get("message") or ""
    return str(error).lower()


def binding_record(host: dict, conversation: str) -> dict | None:
    path = host["data"] / "remote-device" / "device.sqlite3"
    assert path.is_file(), path
    with sqlite3.connect(path, timeout=5) as connection:
        row = connection.execute(
            "SELECT binding FROM remote_bindings WHERE workspace=? AND conversation=?",
            ("default", conversation),
        ).fetchone()
    if row is None:
        return None
    binding = json.loads(row[0])
    assert isinstance(binding, dict), binding
    return binding


def start_host(
    host_binary: Path,
    host: dict,
    *,
    static: Path,
    endpoint: str,
    model_base_url: str,
    process_logs: Path,
) -> subprocess.Popen:
    process, direct, token = fixture.start_host(
        host_binary,
        host["env"],
        data=host["data"],
        workspace=host["workspace"],
        static=static,
        label=host["label"],
        log=process_logs / f"host-{host['key']}.log",
        endpoint=endpoint,
        model_base_url=model_base_url,
    )
    host["direct"] = direct
    host["csrf"] = token
    host["model_key"] = direct.model_key
    return process


def wait_host_online(host: dict) -> None:
    wait_for(
        f"{host['label']} local Relay link",
        lambda: host["direct"].request("GET", "/api/remote/device").json().get("online")
        is True,
        timeout=45,
    )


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

    provider = ReopenServer(("127.0.0.1", 0))
    provider_thread = threading.Thread(target=provider.serve_forever, daemon=True)
    provider_thread.start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    model_base_url = f"http://127.0.0.1:{model_port}/v1"
    base.step(f"Fake model listening on {endpoint}")

    host_processes: dict[str, subprocess.Popen] = {}
    relay_process = None
    proxy = None
    evidence_lines: list[str] = []
    try:
        relay, proxy, relay_process, relay_log, invite, relay_origin = connect.start_local_relay(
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

        for key in ("a", "b"):
            host = hosts[key]
            process = start_host(
                host_binary,
                host,
                static=static,
                endpoint=endpoint,
                model_base_url=model_base_url,
                process_logs=process_logs,
            )
            host_processes[key] = process
            before = host["direct"].request("GET", "/api/remote/device").json()
            assert before.get("device") is None, (host["label"], before)
            host["device_id"] = fixture.base_pair(
                relay, host["direct"], host["csrf"], relay_origin, host["name"]
            )
            base.step(f"{host['label']} paired")

        for key in ("a", "b"):
            fixture.wait_for(
                f"{hosts[key]['label']} Relay online",
                lambda key=key: fixture._online(relay, hosts[key]["device_id"]),
                timeout=45,
            )
        evidence_lines.append("two_hosts_paired_and_online=ok")

        a = hosts["a"]
        b = hosts["b"]
        fixture.set_share(b, "default", True)
        fixture.wait_directory(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == b["device_id"],
            "Host B workspace publication",
        )
        evidence_lines.append("peer_opened_workspace=ok")
        base.step("Host B's workspace is open to Host A")

        old_conversation = fixture.create_conversation(a)
        fixture.set_category(a, old_conversation, True)
        old_task = connect.start_probe(a, old_conversation, INITIAL_PROBE)
        initial_listing = connect.wait_model_result(
            provider, CALL_INITIAL_LIST, INITIAL_PROBE, timeout=90
        )
        assert_listing(initial_listing, b["device_id"], remembered=False)
        approval = connect.pending_connect_approval(a, old_conversation, timeout=60)
        assert approval.get("approval_type") == "remote_workspace", approval
        connect.decide_connect_approval(a, approval, "approved", remember=True)
        initial_connected = connect.wait_model_result(
            provider, CALL_INITIAL_CONNECT, INITIAL_PROBE, timeout=90
        )
        assert initial_connected.get("success") is True, initial_connected
        assert initial_connected.get("device_name") == HOST_B_NAME, initial_connected
        assert initial_connected.get("workspace_name") == LABEL_B, initial_connected
        initial_read = connect.wait_model_result(
            provider, CALL_INITIAL_READ, INITIAL_PROBE, timeout=90
        )
        assert initial_read.get("success") is True, initial_read
        assert GEN1_MARKER in initial_read.get("content", ""), initial_read
        assert LOCAL_MARKER not in initial_read.get("content", ""), initial_read
        connect.wait_task(a, old_task)
        evidence_lines.append("initial_remote_read_gen1=ok")
        evidence_lines.append("remembered_grant_created=ok")

        old_binding = binding_record(a, old_conversation)
        assert isinstance(old_binding, dict), old_binding
        old_activation = old_binding.get("activation")
        assert isinstance(old_activation, str) and old_activation, old_binding
        old_binding_id = old_binding.get("id")
        assert isinstance(old_binding_id, str) and old_binding_id, old_binding
        old_snapshot = environment_snapshot(a, old_conversation)
        old_snapshot_binding = old_snapshot.get("binding")
        assert isinstance(old_snapshot_binding, dict), old_snapshot
        assert old_snapshot_binding.get("id") == old_binding_id, old_snapshot
        evidence_lines.append(f"binding_id.old={old_binding_id}")
        evidence_lines.append(f"binding_activation.old={old_activation}")

        # Close the same share and prove the old binding cannot read while the
        # destination is closed, then reopen it with a new activation.
        fixture.set_share(b, "default", False)
        wait_for(
            "Host B closed workspace removal from peer directory",
            lambda: fixture.directory(a) == [],
            timeout=45,
        )
        assert binding_record(a, old_conversation).get("id") == old_binding_id, binding_record(
            a, old_conversation
        )
        evidence_lines.append("share_closed.peer_directory_empty=ok")

        stale_closed_task = connect.start_probe(a, old_conversation, STALE_CLOSED_PROBE)
        stale_closed = connect.wait_model_result(
            provider, CALL_STALE_CLOSED_READ, STALE_CLOSED_PROBE, timeout=90
        )
        stale_closed_error = assert_fail_closed(stale_closed)
        assert any(
            token in stale_closed_error
            for token in (
                "no longer shared",
                "closed",
                "reopened",
                "sharing changed",
                "unavailable",
                "forbidden",
                "403",
                "失败",
                "不可用",
            )
        ), stale_closed
        connect.wait_task(a, stale_closed_task)
        raw_closed_error = stale_closed.get("error") or stale_closed.get("message") or ""
        evidence_lines.append(f"stale_binding_while_closed.error={raw_closed_error}")
        evidence_lines.append("stale_binding_while_closed.fail_closed=ok")
        evidence_lines.append("stale_binding_while_closed.no_local_fallback=ok")

        (b["workspace"] / "SAME_NAME.md").write_text(
            f"# Target generation 2\n\n{GEN2_MARKER}\n", encoding="utf-8"
        )
        fixture.set_share(b, "default", True)
        fixture.wait_directory(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == b["device_id"],
            "Host B reopened workspace publication",
        )
        assert binding_record(a, old_conversation).get("id") == old_binding_id, binding_record(
            a, old_conversation
        )
        evidence_lines.append("share_reopened.peer_directory_visible=ok")

        stale_reopen_task = connect.start_probe(a, old_conversation, STALE_REOPEN_PROBE)
        stale_reopen = connect.wait_model_result(
            provider, CALL_STALE_REOPEN_READ, STALE_REOPEN_PROBE, timeout=90
        )
        stale_reopen_error = assert_fail_closed(stale_reopen)
        assert any(
            token in stale_reopen_error
            for token in (
                "closed or reopened",
                "sharing changed",
                "no longer shared",
                "reopened",
                "closed",
                "forbidden",
                "403",
            )
        ), stale_reopen
        connect.wait_task(a, stale_reopen_task)
        assert binding_record(a, old_conversation).get("id") == old_binding_id, binding_record(
            a, old_conversation
        )
        raw_reopen_error = stale_reopen.get("error") or stale_reopen.get("message") or ""
        evidence_lines.append(f"stale_binding_after_reopen.error={raw_reopen_error}")
        evidence_lines.append("stale_binding_after_reopen.fail_closed=ok")
        evidence_lines.append("stale_binding_after_reopen.no_local_fallback=ok")
        evidence_lines.append("stale_binding.no_local_fallback=ok")

        new_conversation = fixture.create_conversation(a)
        fixture.set_category(a, new_conversation, True)
        new_task = connect.start_probe(a, new_conversation, NEW_PROBE)
        new_listing = connect.wait_model_result(
            provider, CALL_NEW_LIST, NEW_PROBE, timeout=90
        )
        assert_listing(new_listing, b["device_id"], remembered=True)
        assert pending_remote(a, new_conversation) == [], "new connection unexpectedly asked for approval"
        new_connected = connect.wait_model_result(
            provider, CALL_NEW_CONNECT, NEW_PROBE, timeout=90
        )
        assert new_connected.get("success") is True, new_connected
        assert new_connected.get("device_name") == HOST_B_NAME, new_connected
        assert new_connected.get("workspace_name") == LABEL_B, new_connected
        new_read = connect.wait_model_result(
            provider, CALL_NEW_READ, NEW_PROBE, timeout=90
        )
        assert new_read.get("success") is True, new_read
        assert GEN2_MARKER in new_read.get("content", ""), new_read
        assert GEN1_MARKER not in new_read.get("content", ""), new_read
        assert LOCAL_MARKER not in new_read.get("content", ""), new_read
        connect.wait_task(a, new_task)
        evidence_lines.append("reopened_grant_reused_without_prompt=ok")
        evidence_lines.append("new_generation_remote_read_gen2=ok")

        new_binding = binding_record(a, new_conversation)
        assert isinstance(new_binding, dict), new_binding
        new_activation = new_binding.get("activation")
        assert isinstance(new_activation, str) and new_activation, new_binding
        assert new_activation != old_activation, (old_activation, new_activation)
        assert binding_record(a, old_conversation).get("id") == old_binding_id, binding_record(
            a, old_conversation
        )
        evidence_lines.append(f"binding_id.new={new_binding.get('id')}")
        evidence_lines.append(f"binding_activation.new={new_activation}")
        evidence_lines.append("old_binding_record_retained=ok")
        evidence_lines.append("reopened_activation_changed=ok")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
        report = ["Astrion Remote workspace reopen E2E: PASS"] + evidence_lines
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
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--evidence", type=Path, default=None)
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-reopen-", dir=TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    report: list[str] = []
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
