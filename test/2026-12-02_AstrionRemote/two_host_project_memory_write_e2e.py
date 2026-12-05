#!/usr/bin/env python3
"""Real two-Host project-memory write E2E, reusing the knowledge fixture.

The fixture is the same one used by ``two_host_knowledge_routing_e2e.py``:
two real ``astrion-headless`` Hosts, one isolated loopback Relay, a synthetic
account, and a local OpenAI-compatible SSE provider.  Host A connects to Host
B's opened workspace.  This test then drives real model-facing tool calls:

* create a new topic with ``update_project_memory``; assert Host B's private
  data directory has it and Host A's private data directory does not;
* reject an existing-topic update before a full ``recall_project_memory``;
* let a second conversation recall and update the topic;
* prove the first conversation's earlier recall did not authorize the second;
* after the second conversation changes the topic, the first conversation's
  stale read must report ``project_memory_conflict``;
* after re-reading, the first conversation can update again.

The test only writes its isolated temporary root and its evidence file.  It
does not modify product sources or Git state.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets
import shutil
import sqlite3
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
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402
import two_host_knowledge_routing_e2e as knowledge  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "remote-memory-write-e2e-owner"
PASSWORD = "remote-memory-write-e2e-" + secrets.token_urlsafe(18)
HOST_A_NAME = "remote-memory-write-host-a"
HOST_B_NAME = "remote-memory-write-host-b"
LABEL_A = "Remote Memory Host A"
LABEL_B = "Remote Memory Host B"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT
UPDATE = "update_project_memory"
RECALL = "recall_project_memory"

C1_TASK1 = "REMOTE_MEMORY_WRITE_C1_TASK1"
C2_TASK = "REMOTE_MEMORY_WRITE_C2_TASK"
C1_TASK2 = "REMOTE_MEMORY_WRITE_C1_TASK2"
C1_LIST = "memory_c1_list"
C1_CONNECT = "memory_c1_connect"
C1_CREATE = "memory_c1_create"
C1_UPDATE_NO_RECALL = "memory_c1_update_no_recall"
C1_RECALL = "memory_c1_recall"
C2_LIST = "memory_c2_list"
C2_CONNECT = "memory_c2_connect"
C2_UPDATE_NO_RECALL = "memory_c2_update_no_recall"
C2_RECALL = "memory_c2_recall"
C2_UPDATE = "memory_c2_update"
C1_CONFLICT_UPDATE = "memory_c1_conflict_update"
C1_RECALL_AGAIN = "memory_c1_recall_again"
C1_UPDATE_AFTER_CONFLICT = "memory_c1_update_after_conflict"

EXISTING_TOPIC = knowledge.MEMORY_NAME
NEW_TOPIC = "remote_memory_write_new_topic"
NEW_MARKER = "REMOTE_MEMORY_WRITE_NEW_B_MARKER_3E71"
C1_PRE_RECALL_CONTENT = "REMOTE_MEMORY_WRITE_C1_PRE_RECALL_MARKER_9A20"
C2_CONTENT = "REMOTE_MEMORY_WRITE_C2_MARKER_6D44"
C1_CONFLICT_CONTENT = "REMOTE_MEMORY_WRITE_C1_CONFLICT_MARKER_B183"
C1_FINAL_CONTENT = "REMOTE_MEMORY_WRITE_C1_FINAL_MARKER_F507"


def wait_for(label: str, read, *, timeout: float = 40.0):
    return base.wait_for(label, read, timeout=timeout, interval=0.2)


class MemoryModel(BaseHTTPRequestHandler):
    """Deterministic SSE provider for the write/read/conflict sequence."""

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
                    results[call_id] = connect.result_of([message], call_id)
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
        except Exception as error:
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, "memory write fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if C1_TASK1 in user:
            self.c1_task1(results)
        elif C2_TASK in user:
            self.c2_task(results)
        elif C1_TASK2 in user:
            self.c1_task2(results)
        else:
            self.answer("memory write fixture observed an unrelated request")

    def c1_task1(self, results: dict[str, dict | None]) -> None:
        if C1_LIST not in results:
            self.tool(LIST, {"intent": "列出 Host B 工作区"}, C1_LIST)
        elif C1_CONNECT not in results:
            self.tool(
                CONNECT,
                {
                    "intent": "连接 Host B 工作区",
                    "target": connect.first_target(results[C1_LIST]),
                },
                C1_CONNECT,
            )
        elif C1_CREATE not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "新建远程专题记忆",
                    "name": NEW_TOPIC,
                    "description": "remote memory write fixture new topic",
                    "content": f"# Remote memory new topic\n\n{NEW_MARKER}\n",
                },
                C1_CREATE,
            )
        elif C1_UPDATE_NO_RECALL not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "验证未预读拒绝",
                    "name": EXISTING_TOPIC,
                    "description": "remote memory write pre-recall attempt",
                    "content": f"# Pre-recall attempt\n\n{C1_PRE_RECALL_CONTENT}\n",
                },
                C1_UPDATE_NO_RECALL,
            )
        elif C1_RECALL not in results:
            self.tool(
                RECALL,
                {"intent": "读取远程专题全文", "name": EXISTING_TOPIC},
                C1_RECALL,
            )
        else:
            self.answer("c1 task1 sequence observed")

    def c2_task(self, results: dict[str, dict | None]) -> None:
        if C2_LIST not in results:
            self.tool(LIST, {"intent": "列出 Host B 工作区"}, C2_LIST)
        elif C2_CONNECT not in results:
            self.tool(
                CONNECT,
                {
                    "intent": "连接 Host B 工作区",
                    "target": connect.first_target(results[C2_LIST]),
                },
                C2_CONNECT,
            )
        elif C2_UPDATE_NO_RECALL not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "验证跨对话预读隔离",
                    "name": EXISTING_TOPIC,
                    "description": "remote memory write cross-conversation attempt",
                    "content": f"# Cross-conversation attempt\n\n{C2_CONTENT}\n",
                },
                C2_UPDATE_NO_RECALL,
            )
        elif C2_RECALL not in results:
            self.tool(
                RECALL,
                {"intent": "读取远程专题全文", "name": EXISTING_TOPIC},
                C2_RECALL,
            )
        elif C2_UPDATE not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "第二对话更新专题",
                    "name": EXISTING_TOPIC,
                    "description": "remote memory write c2 update",
                    "content": f"# C2 update\n\n{C2_CONTENT}\n",
                },
                C2_UPDATE,
            )
        else:
            self.answer("c2 sequence observed")

    def c1_task2(self, results: dict[str, dict | None]) -> None:
        if C1_CONFLICT_UPDATE not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "验证旧预读冲突",
                    "name": EXISTING_TOPIC,
                    "description": "remote memory write stale update",
                    "content": f"# Stale update\n\n{C1_CONFLICT_CONTENT}\n",
                },
                C1_CONFLICT_UPDATE,
            )
        elif C1_RECALL_AGAIN not in results:
            self.tool(
                RECALL,
                {"intent": "重新读取专题全文", "name": EXISTING_TOPIC},
                C1_RECALL_AGAIN,
            )
        elif C1_UPDATE_AFTER_CONFLICT not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "冲突后更新专题",
                    "name": EXISTING_TOPIC,
                    "description": "remote memory write c1 final",
                    "content": f"# C1 final\n\n{C1_FINAL_CONTENT}\n",
                },
                C1_UPDATE_AFTER_CONFLICT,
            )
        else:
            self.answer("c1 task2 sequence observed")

    def tool(self, name: str, arguments: dict, call_id: str) -> None:
        with self.server.lock:
            self.server.calls.append(
                {
                    "user": self._user,
                    "name": name,
                    "arguments": arguments,
                    "call_id": call_id,
                }
            )
        connect.answer_chunk(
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
        connect.answer_chunk(self, {}, "tool_calls")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def answer(self, text: str) -> None:
        connect.answer_chunk(self, {"content": text}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def log_message(self, *_args) -> None:
        pass


class MemoryServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, MemoryModel)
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
        hosts["a"]["catalog"], "default", [("default", LABEL_A, hosts["a"]["workspace"])]
    )
    fixture.write_catalog(
        hosts["b"]["catalog"], "default", [("default", LABEL_B, hosts["b"]["workspace"])]
    )
    knowledge.seed_workspace(
        hosts["a"]["workspace"],
        hosts["a"]["data"],
        knowledge.A_SKILL_MARKER,
        knowledge.A_MEMORY_MARKER,
    )
    knowledge.seed_workspace(
        hosts["b"]["workspace"],
        hosts["b"]["data"],
        knowledge.B_SKILL_MARKER,
        knowledge.B_MEMORY_MARKER,
    )
    return hosts


def topic_path(host: dict, name: str) -> Path:
    return (
        host["data"]
        / "memory"
        / knowledge.memory_namespace(host["workspace"])
        / "topics"
        / f"{name}.md"
    )


def result(provider: MemoryServer, call_id: str, probe: str) -> dict:
    return fixture.wait_result(provider, call_id, probe)


def tools_seen(provider: MemoryServer, probe: str) -> set[str]:
    records = [item for item in provider.requests if item["user"] == probe]
    assert records, probe
    return set(records[0]["tools"])


def assert_refused(value: dict, code: str, label: str) -> None:
    assert value.get("success") is False, (label, value)
    assert value.get("error_code") == code, (label, value)


def verify_device_state(
    database: Path,
    existing_path: Path,
    existing_text: str,
    c2_text: str,
    new_path: Path,
    new_text: str,
    expected_results: dict[str, bool],
    evidence_lines: list[str],
) -> None:
    """Verify the target Host's private project-memory versions and receipts."""
    assert database.is_file(), database
    connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True)
    try:
        versions = [
            json.loads(row[0])
            for row in connection.execute(
                "SELECT version FROM project_read_versions WHERE topic=?",
                (existing_path.stem,),
            ).fetchall()
        ]
        existing_key = str(existing_path)
        final_hash = hashlib.sha256(existing_text.encode("utf-8")).hexdigest()
        c2_hash = hashlib.sha256(c2_text.encode("utf-8")).hexdigest()
        assert any(version.get(existing_key) == final_hash for version in versions), versions
        assert any(version.get(existing_key) == c2_hash for version in versions), versions
        evidence_lines.append("device_project_read_versions_existing=ok")

        new_versions = [
            json.loads(row[0])
            for row in connection.execute(
                "SELECT version FROM project_read_versions WHERE topic=?",
                (new_path.stem,),
            ).fetchall()
        ]
        new_hash = hashlib.sha256(new_text.encode("utf-8")).hexdigest()
        assert any(
            version.get(str(new_path)) == new_hash for version in new_versions
        ), new_versions
        evidence_lines.append("device_project_read_versions_new=ok")

        for suffix, success in expected_results.items():
            rows = connection.execute(
                "SELECT call, hash, result FROM project_receipts WHERE call LIKE ?",
                (f"%/{suffix}",),
            ).fetchall()
            assert len(rows) == 1, (suffix, rows)
            call, digest, raw = rows[0]
            assert isinstance(digest, bytes) and len(digest) == 32, (suffix, digest)
            assert isinstance(raw, str), (suffix, raw)
            outcome = json.loads(raw)
            assert outcome.get("success") is success, (suffix, outcome)
            assert call.endswith(f"/{suffix}"), call
        evidence_lines.append("device_project_receipts=ok")
    finally:
        connection.close()


def run_acceptance(root: Path, evidence: Path | None = None) -> list[str]:
    host_binary = Path(
        os.environ.get(
            "ASTRION_HEADLESS_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        )
    ).resolve()
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary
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

    provider = MemoryServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    relay_process = None
    relay_log = process_logs / "relay.log"
    proxy = None
    host_processes: dict[str, object] = {}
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
        evidence_lines.append("relay_synthetic_account=ok")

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
                timeout=60,
            )
        evidence_lines.append("two_real_hosts_paired_online=ok")
        base.step("Both real Hosts are approved and online")

        assert fixture.share_status(hosts["b"], "default")["enabled"] is False
        assert fixture.directory(hosts["a"]) == []
        fixture.set_share(hosts["b"], "default", True)
        fixture.wait_directory(
            hosts["a"],
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == hosts["b"]["device_id"],
            "Host B opened workspace publication",
        )
        evidence_lines.append("host_b_open_workspace_visible=ok")
        base.step("Host A sees Host B's opened workspace")

        c1 = fixture.create_conversation(hosts["a"])
        assert fixture.category_rows(hosts["a"], c1)["remote_workspace"]["enabled"] is False
        fixture.set_category(hosts["a"], c1, True)
        task1 = connect.start_probe(hosts["a"], c1, C1_TASK1)
        pending = connect.pending_connect_approval(hosts["a"], c1, timeout=60)
        assert pending.get("approval_type") == "remote_workspace", pending
        assert pending.get("tool_name") == CONNECT, pending
        connect.decide_connect_approval(hosts["a"], pending, "approved")
        state = connect.wait_task(hosts["a"], task1, timeout=180)
        assert state.get("status") == "succeeded", state
        base.step("Conversation C1 connected to Host B")

        update_tools = tools_seen(provider, C1_TASK1)
        assert UPDATE in update_tools, update_tools
        assert [item["call_id"] for item in provider.calls if item["user"] == C1_TASK1] == [
            C1_LIST,
            C1_CONNECT,
            C1_CREATE,
            C1_UPDATE_NO_RECALL,
            C1_RECALL,
        ], provider.calls

        created = result(provider, C1_CREATE, C1_TASK1)
        assert created.get("success") is True, created
        assert created.get("memory_name") == NEW_TOPIC, created
        b_new = topic_path(hosts["b"], NEW_TOPIC)
        a_new = topic_path(hosts["a"], NEW_TOPIC)
        assert b_new.is_file(), "Host B private topic was not created"
        b_new_text = b_new.read_text(encoding="utf-8")
        assert NEW_MARKER in b_new_text, b_new_text
        assert not a_new.exists(), "Host A received the same-name topic"
        evidence_lines.append("update_project_memory_create_b_private=ok")
        evidence_lines.append("update_project_memory_create_a_unchanged=ok")

        refused = result(provider, C1_UPDATE_NO_RECALL, C1_TASK1)
        assert_refused(refused, "read_before_edit", "existing topic without recall")
        b_existing = topic_path(hosts["b"], EXISTING_TOPIC)
        a_existing = topic_path(hosts["a"], EXISTING_TOPIC)
        assert knowledge.B_MEMORY_MARKER in b_existing.read_text(encoding="utf-8")
        evidence_lines.append("update_existing_without_recall_rejected=ok")

        recalled = result(provider, C1_RECALL, C1_TASK1)
        assert recalled.get("success") is True, recalled
        assert recalled.get("truncated") is False, recalled
        assert knowledge.B_MEMORY_MARKER in recalled.get("content", ""), recalled
        evidence_lines.append("recall_project_memory_full_b=ok")

        c2 = fixture.create_conversation(hosts["a"])
        fixture.set_category(hosts["a"], c2, True)
        task2 = connect.start_probe(hosts["a"], c2, C2_TASK)
        pending2 = connect.pending_connect_approval(hosts["a"], c2, timeout=60)
        assert pending2.get("approval_type") == "remote_workspace", pending2
        connect.decide_connect_approval(hosts["a"], pending2, "approved")
        state2 = connect.wait_task(hosts["a"], task2, timeout=180)
        assert state2.get("status") == "succeeded", state2
        assert [item["call_id"] for item in provider.calls if item["user"] == C2_TASK] == [
            C2_LIST,
            C2_CONNECT,
            C2_UPDATE_NO_RECALL,
            C2_RECALL,
            C2_UPDATE,
        ], provider.calls

        c2_refused = result(provider, C2_UPDATE_NO_RECALL, C2_TASK)
        assert_refused(c2_refused, "read_before_edit", "other conversation borrowed recall")
        evidence_lines.append("other_conversation_cannot_borrow_recall=ok")

        c2_recall = result(provider, C2_RECALL, C2_TASK)
        assert c2_recall.get("success") is True, c2_recall
        c2_update = result(provider, C2_UPDATE, C2_TASK)
        assert c2_update.get("success") is True, c2_update
        c2_text = b_existing.read_text(encoding="utf-8")
        assert C2_CONTENT in c2_text, c2_text
        assert knowledge.B_MEMORY_MARKER not in c2_text, c2_text
        evidence_lines.append("second_conversation_recall_then_update=ok")

        task3 = connect.start_probe(hosts["a"], c1, C1_TASK2)
        state3 = connect.wait_task(hosts["a"], task3, timeout=120)
        assert state3.get("status") == "succeeded", state3
        assert [item["call_id"] for item in provider.calls if item["user"] == C1_TASK2] == [
            C1_CONFLICT_UPDATE,
            C1_RECALL_AGAIN,
            C1_UPDATE_AFTER_CONFLICT,
        ], provider.calls

        conflict = result(provider, C1_CONFLICT_UPDATE, C1_TASK2)
        assert_refused(conflict, "project_memory_conflict", "stale recalled version")
        evidence_lines.append("stale_recall_conflict_rejected=ok")

        re_recall = result(provider, C1_RECALL_AGAIN, C1_TASK2)
        assert re_recall.get("success") is True, re_recall
        assert C2_CONTENT in re_recall.get("content", ""), re_recall
        final_update = result(provider, C1_UPDATE_AFTER_CONFLICT, C1_TASK2)
        assert final_update.get("success") is True, final_update
        final_text = b_existing.read_text(encoding="utf-8")
        assert C1_FINAL_CONTENT in final_text, final_text
        assert C2_CONTENT not in final_text, final_text
        assert a_existing.read_text(encoding="utf-8").find(knowledge.A_MEMORY_MARKER) >= 0
        assert knowledge.B_MEMORY_MARKER not in final_text
        evidence_lines.append("conflict_re_read_returns_c2=ok")
        evidence_lines.append("conflict_re_read_then_update=ok")
        evidence_lines.append("host_a_existing_topic_unchanged=ok")
        assert not a_new.exists(), "Host A unexpectedly received the new topic"
        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")

        verify_device_state(
            hosts["b"]["data"] / "remote-device" / "device.sqlite3",
            b_existing,
            final_text,
            c2_text,
            b_new,
            b_new_text,
            {
                "memory_c1_create": True,
                "memory_c1_update_no_recall": False,
                "memory_c2_update_no_recall": False,
                "memory_c2_update": True,
                "memory_c1_conflict_update": False,
                "memory_c1_update_after_conflict": True,
            },
            evidence_lines,
        )

        report = ["Astrion Remote two-Host project-memory write E2E: PASS"] + evidence_lines
        if evidence is not None:
            evidence.parent.mkdir(parents=True, exist_ok=True)
            evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
        return report
    finally:
        for key, process in host_processes.items():
            base.stop_process(process, process_logs / f"host-{key}.log", f"Host {key.upper()}")
        if relay_process is not None:
            base.stop_process(relay_process, relay_log, "Relay")
        if proxy is not None:
            proxy.close()
        provider.shutdown()
        provider.server_close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true", help="keep the isolated temporary root")
    parser.add_argument("--evidence", type=Path, default=None)
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-memory-write-", dir=TMP_ROOT))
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
