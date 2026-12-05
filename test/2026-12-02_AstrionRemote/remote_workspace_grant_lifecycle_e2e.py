#!/usr/bin/env python3
"""Remembered remote-workspace grants, revocation and restart acceptance.

This test uses the same two real Host + loopback Relay fixture as
``remote_workspace_connect_e2e.py`` and adds the long-lived consent lifecycle:

1. approve one connect request with ``remember:true`` and verify the grant list;
2. create a new conversation and connect again without any approval prompt;
3. restart Host A and connect from another new conversation, proving the grant
   survived the process restart;
4. revoke the remembered grant through ``DELETE /api/remote/device/grants/{id}``;
5. existing bindings must fail closed immediately, without reading either the
   target marker or Host A's same-named local fallback;
6. restart Host A again: the binding still exists in storage, but reading it
   must still fail closed because its ``grant_id`` no longer resolves.

Everything is isolated under a temporary directory and loopback sockets, with
a fake model and synthetic Relay account.  No production data is touched.

Usage::

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_grant_lifecycle_e2e.py \\
        --evidence test/2026-12-02_AstrionRemote/remote_workspace_grant_lifecycle_e2e_evidence.txt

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
import time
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
PASSWORD = "remote-grant-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "remote-grant-e2e-owner"
HOST_A_NAME = "remote-grant-host-a"
HOST_B_NAME = "remote-grant-host-b"
LABEL_A = "Remote Grant Host A"
LABEL_B = "Remote Grant Host B"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT

INITIAL_PROBE = "REMOTE_GRANT_INITIAL_PROBE"
REUSE_PROBE = "REMOTE_GRANT_REUSE_PROBE"
RESTART_REUSE_PROBE = "REMOTE_GRANT_RESTART_REUSE_PROBE"
REVOKED_PROBE = "REMOTE_GRANT_REVOKED_PROBE"
RESTART_REVOKED_PROBE = "REMOTE_GRANT_RESTART_REVOKED_PROBE"
DELETED_PROBE = "REMOTE_GRANT_DELETED_PROBE"
RECHECK_REUSE_PROBE = "REMOTE_GRANT_RECHECK_REUSE_PROBE"
RECHECK_RESTART_PROBE = "REMOTE_GRANT_RECHECK_RESTART_PROBE"
FRESH_PROBE = "REMOTE_GRANT_FRESH_PROBE"

CALL_INITIAL_LIST = "grant_initial_list"
CALL_INITIAL_CONNECT = "grant_initial_connect"
CALL_INITIAL_READ = "grant_initial_read"
CALL_REUSE_LIST = "grant_reuse_list"
CALL_REUSE_CONNECT = "grant_reuse_connect"
CALL_REUSE_READ = "grant_reuse_read"
CALL_RESTART_LIST = "grant_restart_list"
CALL_RESTART_CONNECT = "grant_restart_connect"
CALL_RESTART_READ = "grant_restart_read"
CALL_REVOKED_READ = "grant_revoked_read"
CALL_RESTART_REVOKED_READ = "grant_restart_revoked_read"
CALL_DELETED_LIST = "grant_deleted_list"
CALL_DELETED_CONNECT = "grant_deleted_connect"
CALL_DELETED_READ = "grant_deleted_read"
CALL_RECHECK_REUSE_READ = "grant_recheck_reuse_read"
CALL_RECHECK_RESTART_READ = "grant_recheck_restart_read"
CALL_FRESH_LIST = "grant_fresh_list"
CALL_FRESH_CONNECT = "grant_fresh_connect"

REMOTE_SAME_MARKER = "REMOTE_GRANT_TARGET_SAME_NAME_MARKER_8E17"
LOCAL_SAME_MARKER = "REMOTE_GRANT_LOCAL_SAME_NAME_MARKER_4C29"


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
    return connect.first_target(result)


class GrantModel(BaseHTTPRequestHandler):
    """Stateful fake SSE provider for the grant lifecycle probes."""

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
                self.send_error(500, "remote grant fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if INITIAL_PROBE in user:
            self._connected_flow(
                results, CALL_INITIAL_LIST, CALL_INITIAL_CONNECT, CALL_INITIAL_READ
            )
        elif REUSE_PROBE in user:
            self._connected_flow(
                results, CALL_REUSE_LIST, CALL_REUSE_CONNECT, CALL_REUSE_READ
            )
        elif RESTART_REUSE_PROBE in user:
            self._connected_flow(
                results, CALL_RESTART_LIST, CALL_RESTART_CONNECT, CALL_RESTART_READ
            )
        elif REVOKED_PROBE in user:
            self._revoked_flow(results, CALL_REVOKED_READ)
        elif RESTART_REVOKED_PROBE in user:
            self._revoked_flow(results, CALL_RESTART_REVOKED_READ)
        elif DELETED_PROBE in user:
            self._connected_flow(
                results, CALL_DELETED_LIST, CALL_DELETED_CONNECT, CALL_DELETED_READ
            )
        elif RECHECK_REUSE_PROBE in user:
            self._revoked_flow(results, CALL_RECHECK_REUSE_READ)
        elif RECHECK_RESTART_PROBE in user:
            self._revoked_flow(results, CALL_RECHECK_RESTART_READ)
        elif FRESH_PROBE in user:
            self._fresh_flow(results)
        else:
            self.answer("remote grant fixture observed an unrelated request")

    def _connected_flow(
        self, results: dict[str, dict | None], list_id: str, connect_id: str, read_id: str
    ) -> None:
        if results.get(read_id) is not None:
            self.answer("granted remote same-name read observed")
        elif results.get(connect_id) is not None:
            self.tool_call(
                "read_file",
                {"path": "SAME_NAME.md", "type": "read", "intent": "读取目标同名文件"},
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

    def _revoked_flow(self, results: dict[str, dict | None], read_id: str) -> None:
        if results.get(read_id) is not None:
            self.answer("revoked remote same-name read observed")
        else:
            self.tool_call(
                "read_file",
                {"path": "SAME_NAME.md", "type": "read", "intent": "验证撤销后不回落本机"},
                read_id,
            )

    def _fresh_flow(self, results: dict[str, dict | None]) -> None:
        if results.get(CALL_FRESH_CONNECT) is not None:
            self.answer("fresh connect result observed")
        elif results.get(CALL_FRESH_LIST) is not None:
            self.tool_call(
                CONNECT,
                {
                    "intent": "撤销后重新请求连接",
                    "target": first_target(results[CALL_FRESH_LIST]),
                },
                CALL_FRESH_CONNECT,
            )
        else:
            self.tool_call(LIST, {"intent": "撤销后重新列出远程工作区"}, CALL_FRESH_LIST)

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


class GrantServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, GrantModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def prepare_hosts(
    root: Path, env_base: dict[str, str]
) -> dict[str, dict]:
    """Build the two Hosts and their distinct same-named marker files."""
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
    (hosts["a"]["workspace"] / "SAME_NAME.md").write_text(
        f"# Local same-name\n\n{LOCAL_SAME_MARKER}\n", encoding="utf-8"
    )
    (hosts["b"]["workspace"] / "SAME_NAME.md").write_text(
        f"# Target same-name\n\n{REMOTE_SAME_MARKER}\n", encoding="utf-8"
    )
    return hosts


def grant_snapshot(host: dict) -> list[dict]:
    snapshot = host["direct"].request("GET", "/api/remote/device").json()
    assert snapshot.get("success") is True, snapshot
    grants = snapshot.get("grants")
    assert isinstance(grants, list), snapshot
    return grants


def assert_listing(result: dict, device_id: str, *, remembered: bool) -> dict:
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


def environment_path(conversation: str) -> str:
    return (
        "/api/remote/workspaces/default/conversations/"
        + quote(conversation, safe="")
        + "/environment"
    )


def pending_remote(host: dict, conversation: str) -> list[dict]:
    query = urlencode({"conversation_id": conversation})
    data = host["direct"].request(
        "GET", f"/api/tool-approvals/pending?{query}"
    ).json()
    assert data.get("success") is True, data
    return [
        item for item in data.get("items", [])
        if item.get("approval_type") == "remote_workspace"
        or item.get("tool_name") == CONNECT
    ]


def assert_fail_closed(result: dict) -> None:
    assert result.get("success") is False, result
    encoded = json.dumps(result, ensure_ascii=False)
    assert LOCAL_SAME_MARKER not in encoded, result
    assert REMOTE_SAME_MARKER not in encoded, result
    lowered = encoded.lower()
    assert any(
        token in lowered
        for token in ("revoked", "permission", "changed", "unavailable", "失败", "不可用")
    ), result


def conversation_messages(host: dict, conversation: str) -> list[dict]:
    data = host["direct"].request(
        "GET",
        f"/api/conversations/{quote(conversation, safe='')}/messages?workspace_id=default",
    ).json()
    assert data.get("success") is True, data
    messages = data.get("data", {}).get("messages")
    assert isinstance(messages, list), data
    return messages


def revoked_notice_messages(host: dict, conversation: str) -> list[dict]:
    return [
        message
        for message in conversation_messages(host, conversation)
        if message.get("role") == "user"
        and (
            (message.get("metadata") or {}).get("message_source")
            == "remote_workspace_revoked"
            or "连接许可已撤销" in str(message.get("content", ""))
        )
    ]


def wait_revoked_notice_counts(
    host: dict,
    conversations: list[str],
    *,
    expected: int = 1,
    timeout: float = 45.0,
) -> dict[str, int]:
    deadline = time.monotonic() + timeout
    last: dict[str, int] = {}
    while time.monotonic() < deadline:
        last = {
            conversation: len(revoked_notice_messages(host, conversation))
            for conversation in conversations
        }
        if all(count >= expected for count in last.values()):
            return last
        time.sleep(0.2)
    raise AssertionError(f"revoked notice count not reached: {last}")


def delete_conversation(host: dict, conversation: str) -> dict:
    data = host["direct"].request(
        "DELETE",
        f"/api/conversations/{quote(conversation, safe='')}?workspace_id=default",
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert data.get("success") is True, data
    return data


def assert_conversation_missing(host: dict, conversation: str) -> None:
    data = host["direct"].request(
        "GET",
        f"/api/conversations/{quote(conversation, safe='')}/messages?workspace_id=default",
        expected=(404,),
    ).json()
    assert data.get("success") is not True, data


def conversation_ids(host: dict) -> list[str]:
    data = host["direct"].request(
        "GET", "/api/conversations?workspace_id=default&limit=100"
    ).json()
    assert data.get("success") is True, data
    conversations = data.get("data", {}).get("conversations")
    assert isinstance(conversations, list), data
    return [
        item.get("id")
        for item in conversations
        if isinstance(item, dict) and isinstance(item.get("id"), str)
    ]


def device_db(host: dict) -> Path:
    path = host["data"] / "remote-device" / "device.sqlite3"
    assert path.is_file(), path
    return path


def device_db_action(host: dict, action, *, timeout: float = 15.0):
    """Run one short test-side device DB action without racing Host writes."""
    deadline = time.monotonic() + timeout
    while True:
        try:
            with sqlite3.connect(device_db(host), timeout=2) as connection:
                connection.row_factory = sqlite3.Row
                return action(connection)
        except sqlite3.OperationalError as error:
            if "locked" not in str(error).lower() or time.monotonic() >= deadline:
                raise
            time.sleep(0.1)


def install_notice_audit(host: dict) -> None:
    """Record every queue insertion so the deleted destination is provable."""

    def action(connection: sqlite3.Connection) -> None:
        connection.execute("DROP TRIGGER IF EXISTS test_remote_notice_audit")
        connection.execute("DROP TABLE IF EXISTS test_remote_notice_audit")
        connection.execute(
            "CREATE TABLE test_remote_notice_audit(workspace TEXT, conversation TEXT, id TEXT)"
        )
        connection.execute(
            """CREATE TRIGGER test_remote_notice_audit
               AFTER INSERT ON remote_disconnect_notices
               BEGIN
                 INSERT INTO test_remote_notice_audit(workspace, conversation, id)
                 VALUES(new.workspace, new.conversation, new.id);
               END"""
        )

    device_db_action(host, action)


def notice_audit_rows(host: dict) -> list[dict]:
    return device_db_action(
        host,
        lambda connection: [
            dict(row)
            for row in connection.execute(
                "SELECT workspace, conversation, id FROM test_remote_notice_audit ORDER BY rowid"
            )
        ],
    )


def queued_notice_rows(host: dict) -> list[dict]:
    return device_db_action(
        host,
        lambda connection: [
            dict(row)
            for row in connection.execute(
                "SELECT workspace, conversation, id FROM remote_disconnect_notices ORDER BY rowid"
            )
        ],
    )


def notice_message_ids(host: dict, conversation: str) -> list[str]:
    ids: list[str] = []
    for message in revoked_notice_messages(host, conversation):
        value = message.get("message_id")
        if not isinstance(value, str):
            value = (message.get("metadata") or {}).get("message_id")
        assert isinstance(value, str) and value, message
        ids.append(value)
    return ids


def conversation_checkpoint(host: dict, conversation: str) -> str | None:
    path = host["data"] / "conversations" / "default" / "conversations.sqlite3"
    assert path.is_file(), path
    with sqlite3.connect(path, timeout=5) as connection:
        row = connection.execute(
            "SELECT value FROM fields WHERE conversation=? AND scope='metadata' "
            "AND key='last_remote_disconnect'",
            (conversation,),
        ).fetchone()
    return json.loads(row[0]) if row else None


def restore_delivered_notice(host: dict, notice: dict) -> None:
    """Recreate a queue row whose notice is already committed in history.

    This reproduces restoring an old device DB where delivery succeeded but
    the queue acknowledgement was lost.  The conversation checkpoint must make
    the replay a no-op.  Only call while the Host process is stopped.
    """

    def action(connection: sqlite3.Connection) -> None:
        connection.execute(
            "INSERT INTO remote_disconnect_notices(workspace, conversation, id, device, label) "
            "VALUES(?,?,?,?,?)",
            (
                notice["workspace"],
                notice["conversation"],
                notice["id"],
                HOST_B_NAME,
                LABEL_B,
            ),
        )

    device_db_action(host, action)


def wait_queue_empty(host: dict, *, timeout: float = 20.0) -> None:
    deadline = time.monotonic() + timeout
    queued = queued_notice_rows(host)
    while queued and time.monotonic() < deadline:
        time.sleep(0.2)
        queued = queued_notice_rows(host)
    assert queued == [], queued


def grant_binding_conversations(host: dict, grant_id: str) -> set[str]:
    rows = device_db_action(
        host,
        lambda connection: [
            dict(row)
            for row in connection.execute(
                "SELECT conversation, binding FROM remote_bindings WHERE workspace='default' ORDER BY conversation"
            )
        ],
    )
    conversations: set[str] = set()
    for row in rows:
        try:
            binding = json.loads(row["binding"])
        except (TypeError, json.JSONDecodeError):
            continue
        if binding.get("grant_id") == grant_id:
            conversations.add(row["conversation"])
    return conversations


def start_a(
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
        log=process_logs / "host-a.log",
        endpoint=endpoint,
        model_base_url=model_base_url,
    )
    host["direct"] = direct
    host["csrf"] = token
    host["model_key"] = direct.model_key
    return process


def restart_a(
    host_binary: Path,
    host: dict,
    *,
    static: Path,
    endpoint: str,
    process_logs: Path,
) -> subprocess.Popen:
    """Start Host A again without re-running setup or provider registration.

    ``fixture.start_host`` calls ``/api/providers/connect``, which correctly
    rejects a duplicate provider ID.  A restart only needs the persisted store
    and the already configured provider, so launch the same binary arguments
    and log in again.
    """
    port = base.free_port()
    log = process_logs / "host-a.log"
    with log.open("wb") as output:
        process = subprocess.Popen(
            [
                str(host_binary),
                "--port",
                str(port),
                "--bind",
                "127.0.0.1",
                "--workspace",
                str(host["workspace"]),
                "--data-dir",
                str(host["data"]),
                "--web",
                "--static-root",
                str(static),
                "--endpoint",
                endpoint,
                "--model",
                MODEL_KEY,
            ],
            env=host["env"],
            cwd=host["workspace"],
            stdin=subprocess.PIPE,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    try:
        base.wait_port(port, process, log)
        wait_for(
            f"{host['label']} listener after restart",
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
            timeout=30,
        )
    except Exception:
        base.stop_process(process, log, host["label"])
        raise
    direct = base.Client(
        https=False,
        port=port,
        host=f"127.0.0.1:{port}",
        origin=f"http://127.0.0.1:{port}",
    )
    # fixture.start_host configured the Host password from its own module.
    token = base.browser_login(direct, fixture.PASSWORD, label=host["label"])
    status = direct.request("GET", "/api/session-status").json()
    assert status.get("logged_in") is True, (host["label"], status)
    host["direct"] = direct
    host["csrf"] = token
    direct.model_key = host["model_key"]
    return process


def wait_host_online(host: dict) -> None:
    wait_for(
        f"{host['label']} local Relay link",
        lambda: host["direct"].request("GET", "/api/remote/device").json().get("online")
        is True,
        timeout=45,
    )


def start_connect_probe(
    provider: GrantServer,
    host: dict,
    conversation: str,
    message: str,
    list_id: str,
    connect_id: str,
    read_id: str,
    target_device_id: str,
    *,
    remembered: bool,
    expect_approval: bool,
    evidence_lines: list[str],
) -> None:
    task_id = connect.start_probe(host, conversation, message)
    listing = connect.wait_model_result(provider, list_id, message, timeout=90)
    assert_listing(listing, target_device_id, remembered=remembered)
    if expect_approval:
        approval = connect.pending_connect_approval(host, conversation, timeout=60)
        assert approval.get("approval_type") == "remote_workspace", approval
        connect.decide_connect_approval(host, approval, "approved", remember=True)
    else:
        pending = pending_remote(host, conversation)
        assert pending == [], f"{message}: unexpected approval prompt: {pending}"
    connected = connect.wait_model_result(provider, connect_id, message, timeout=90)
    assert connected.get("success") is True, connected
    assert connected.get("device_name") == HOST_B_NAME, connected
    assert connected.get("workspace_name") == LABEL_B, connected
    read = connect.wait_model_result(provider, read_id, message, timeout=90)
    assert read.get("success") is True, read
    assert REMOTE_SAME_MARKER in read.get("content", ""), read
    assert LOCAL_SAME_MARKER not in read.get("content", ""), read
    connect.wait_task(host, task_id)
    evidence_lines.append(f"{message}.grant_reuse={not expect_approval}")
    evidence_lines.append(f"{message}.target_read=ok")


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

    provider = GrantServer(("127.0.0.1", 0))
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
            process = start_a(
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

        initial_conversation = fixture.create_conversation(a)
        fixture.set_category(a, initial_conversation, True)
        start_connect_probe(
            provider,
            a,
            initial_conversation,
            INITIAL_PROBE,
            CALL_INITIAL_LIST,
            CALL_INITIAL_CONNECT,
            CALL_INITIAL_READ,
            b["device_id"],
            remembered=False,
            expect_approval=True,
            evidence_lines=evidence_lines,
        )
        first_grants = grant_snapshot(a)
        assert len(first_grants) == 1, first_grants
        grant = first_grants[0]
        grant_id = grant.get("id")
        assert isinstance(grant_id, str) and grant_id, first_grants
        assert grant.get("device_name") == HOST_B_NAME, grant
        assert grant.get("workspace_name") == LABEL_B, grant
        evidence_lines.append("remembered_grant_created=ok")
        base.step("Remembered grant created and visible in the device snapshot")

        reuse_conversation = fixture.create_conversation(a)
        fixture.set_category(a, reuse_conversation, True)
        start_connect_probe(
            provider,
            a,
            reuse_conversation,
            REUSE_PROBE,
            CALL_REUSE_LIST,
            CALL_REUSE_CONNECT,
            CALL_REUSE_READ,
            b["device_id"],
            remembered=True,
            expect_approval=False,
            evidence_lines=evidence_lines,
        )
        evidence_lines.append("grant_reuse_new_conversation_no_prompt=ok")
        base.step("New conversation reused the grant without an approval prompt")

        first_process = host_processes.pop("a")
        base.stop_process(first_process, process_logs / "host-a.log", "Host A")
        assert first_process.poll() is not None, "Host A did not stop"
        restart_process = restart_a(
            host_binary,
            a,
            static=static,
            endpoint=endpoint,
            process_logs=process_logs,
        )
        host_processes["a"] = restart_process
        wait_host_online(a)
        restart_conversation = fixture.create_conversation(a)
        fixture.set_category(a, restart_conversation, True)
        start_connect_probe(
            provider,
            a,
            restart_conversation,
            RESTART_REUSE_PROBE,
            CALL_RESTART_LIST,
            CALL_RESTART_CONNECT,
            CALL_RESTART_READ,
            b["device_id"],
            remembered=True,
            expect_approval=False,
            evidence_lines=evidence_lines,
        )
        evidence_lines.append("grant_survived_source_restart=ok")
        base.step("Grant survived Host A restart and was reused without a prompt")

        # A fourth binding is deliberately deleted before revocation.  Its
        # device binding row survives conversation deletion, so the revocation
        # queue contains a destination that no longer has a recipient.
        deleted_conversation = fixture.create_conversation(a)
        fixture.set_category(a, deleted_conversation, True)
        start_connect_probe(
            provider,
            a,
            deleted_conversation,
            DELETED_PROBE,
            CALL_DELETED_LIST,
            CALL_DELETED_CONNECT,
            CALL_DELETED_READ,
            b["device_id"],
            remembered=True,
            expect_approval=False,
            evidence_lines=evidence_lines,
        )
        delete_conversation(a, deleted_conversation)
        assert_conversation_missing(a, deleted_conversation)
        assert deleted_conversation not in conversation_ids(a)
        evidence_lines.append("deleted_bound_conversation.deleted=ok")
        base.step("Deleted one bound conversation before revoking the grant")

        install_notice_audit(a)
        live_conversations = [
            initial_conversation,
            reuse_conversation,
            restart_conversation,
        ]
        affected_conversations = {
            *live_conversations,
            deleted_conversation,
        }
        bound_before_revoke = grant_binding_conversations(a, grant_id)
        assert bound_before_revoke == affected_conversations, (
            bound_before_revoke,
            affected_conversations,
        )
        evidence_lines.append("revoke_scope.bindings=3_live+1_deleted")

        revoked = a["direct"].request(
            "DELETE",
            f"/api/remote/device/grants/{quote(grant_id, safe='')}",
            headers={"X-CSRF-Token": a["csrf"]},
        ).json()
        assert revoked.get("success") is True, revoked
        assert grant_snapshot(a) == [], grant_snapshot(a)
        evidence_lines.append("remembered_grant_revoked=ok")
        base.step("Remembered grant revoked")

        live_counts = wait_revoked_notice_counts(a, live_conversations)
        assert live_counts == {conversation: 1 for conversation in live_conversations}, (
            live_counts
        )
        wait_queue_empty(a)
        assert queued_notice_rows(a) == [], queued_notice_rows(a)
        audit = notice_audit_rows(a)
        audited_conversations = {row["conversation"] for row in audit}
        assert audited_conversations == affected_conversations, (
            audited_conversations,
            affected_conversations,
        )
        assert len(audit) == 4, audit
        assert deleted_conversation not in conversation_ids(a)
        assert_conversation_missing(a, deleted_conversation)
        evidence_lines.append("revoked_notice.live_each_one=3/3")
        evidence_lines.append("revoked_notice.queue_included_deleted=ok")
        evidence_lines.append("revoked_notice.queue_drained=ok")
        evidence_lines.append("deleted_destination.not_resurrected=ok")
        base.step("Revocation queued all four destinations and drained the queue")

        live_task = connect.start_probe(a, initial_conversation, REVOKED_PROBE)
        live_result = connect.wait_model_result(
            provider, CALL_REVOKED_READ, REVOKED_PROBE, timeout=90
        )
        assert_fail_closed(live_result)
        connect.wait_task(a, live_task)
        evidence_lines.append("revoked_binding_fail_closed_live=ok")
        base.step("Existing binding failed closed immediately after revocation")

        # The binding record itself remains in storage; only the permission is
        # gone.  This is what the post-restart read must also refuse.
        live_snapshot = a["direct"].request(
            "GET",
            environment_path(initial_conversation),
        ).json()
        live_binding = live_snapshot.get("binding")
        assert isinstance(live_binding, dict), live_snapshot
        assert live_binding.get("id"), live_binding
        evidence_lines.append("binding_record_retained_after_revoke=ok")

        second_process = host_processes.pop("a")
        base.stop_process(second_process, process_logs / "host-a.log", "Host A")
        assert second_process.poll() is not None, "Host A did not stop"
        final_process = restart_a(
            host_binary,
            a,
            static=static,
            endpoint=endpoint,
            process_logs=process_logs,
        )
        host_processes["a"] = final_process
        wait_host_online(a)

        restart_snapshot = a["direct"].request(
            "GET",
            environment_path(initial_conversation),
        ).json()
        restart_binding = restart_snapshot.get("binding")
        assert isinstance(restart_binding, dict), restart_snapshot
        assert restart_binding.get("id") == live_binding.get("id"), restart_snapshot

        restarted_counts = wait_revoked_notice_counts(a, live_conversations)
        assert restarted_counts == {
            conversation: 1 for conversation in live_conversations
        }, restarted_counts
        wait_queue_empty(a)
        assert deleted_conversation not in conversation_ids(a)
        assert_conversation_missing(a, deleted_conversation)
        evidence_lines.append("revoked_notice.restart_each_one=3/3")
        evidence_lines.append("deleted_destination.still_absent_after_restart=ok")
        base.step("Restarted Host still has one revoked notice per live conversation")

        for conversation, message, call_id in (
            (initial_conversation, RESTART_REVOKED_PROBE, CALL_RESTART_REVOKED_READ),
            (reuse_conversation, RECHECK_REUSE_PROBE, CALL_RECHECK_REUSE_READ),
            (restart_conversation, RECHECK_RESTART_PROBE, CALL_RECHECK_RESTART_READ),
        ):
            task = connect.start_probe(a, conversation, message)
            result = connect.wait_model_result(provider, call_id, message, timeout=90)
            assert_fail_closed(result)
            connect.wait_task(a, task)
        stable_counts = wait_revoked_notice_counts(a, live_conversations)
        assert stable_counts == {conversation: 1 for conversation in live_conversations}, (
            stable_counts
        )
        assert queued_notice_rows(a) == [], queued_notice_rows(a)
        evidence_lines.append("revoked_notice.after_restart_reads_each_one=3/3")
        evidence_lines.append("revoked_binding_fail_closed_after_restart=ok")
        base.step("Reads in every live conversation did not duplicate the notice")

        # Restore one already-delivered queue row while Host A is completely
        # stopped.  Delivery committed the notice and its conversation
        # checkpoint, but the queue acknowledgement is lost.  Startup must
        # acknowledge the replay without appending to history, and this restart
        # is checked without sending any model turn.
        delivered_notice_ids = {
            conversation: notice_message_ids(a, conversation)
            for conversation in live_conversations
        }
        assert all(
            len(ids) == 1 for ids in delivered_notice_ids.values()
        ), delivered_notice_ids
        for conversation, ids in delivered_notice_ids.items():
            assert conversation_checkpoint(a, conversation) == ids[0], (
                conversation,
                ids,
            )
        restored_notice = next(
            row for row in audit if row["conversation"] == initial_conversation
        )
        assert restored_notice["id"] == delivered_notice_ids[initial_conversation][0], (
            restored_notice,
            delivered_notice_ids,
        )

        model_requests_before_restore = len(provider.requests)
        third_process = host_processes.pop("a")
        base.stop_process(third_process, process_logs / "host-a.log", "Host A")
        assert third_process.poll() is not None, "Host A did not stop"
        restore_delivered_notice(a, restored_notice)
        restored_queue = queued_notice_rows(a)
        assert [row["id"] for row in restored_queue] == [restored_notice["id"]], (
            restored_queue
        )
        restored_process = restart_a(
            host_binary,
            a,
            static=static,
            endpoint=endpoint,
            process_logs=process_logs,
        )
        host_processes["a"] = restored_process
        wait_host_online(a)
        wait_queue_empty(a)
        restored_ids = {
            conversation: notice_message_ids(a, conversation)
            for conversation in live_conversations
        }
        assert restored_ids == delivered_notice_ids, (restored_ids, delivered_notice_ids)
        for conversation, ids in restored_ids.items():
            assert conversation_checkpoint(a, conversation) == ids[0], (
                conversation,
                ids,
            )
        assert deleted_conversation not in conversation_ids(a)
        assert_conversation_missing(a, deleted_conversation)
        assert len(provider.requests) == model_requests_before_restore, (
            len(provider.requests),
            model_requests_before_restore,
        )
        evidence_lines.append("restored_delivered_notice.queue_replayed_while_stopped=ok")
        evidence_lines.append("restored_delivered_notice.acked_without_duplicate=ok")
        evidence_lines.append("restored_delivered_notice.no_model_request_during_recovery=ok")
        base.step("Restored delivered notice was acknowledged without duplicating history")

        # A fresh connect attempt after revocation must ask for consent again,
        # rather than silently reusing the removed grant.
        fresh_conversation = fixture.create_conversation(a)
        fixture.set_category(a, fresh_conversation, True)
        fresh_task = connect.start_probe(a, fresh_conversation, FRESH_PROBE)
        fresh_pending = connect.pending_connect_approval(a, fresh_conversation, timeout=60)
        assert fresh_pending.get("approval_type") == "remote_workspace", fresh_pending
        connect.decide_connect_approval(a, fresh_pending, "rejected")
        connect.wait_task(a, fresh_task)
        evidence_lines.append("fresh_connect_after_revoke_prompts_again=ok")
        base.step("A fresh connect after revocation prompted for consent again")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
        report = ["Astrion Remote grant lifecycle E2E: PASS"] + evidence_lines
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
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-grant-", dir=TMP_ROOT))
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
