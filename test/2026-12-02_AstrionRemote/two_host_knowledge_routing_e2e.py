#!/usr/bin/env python3
"""Two real Hosts: remote knowledge tools must read Host B, never Host A.

This is the knowledge-tool counterpart to ``remote_workspace_connect_e2e.py``.
Two production Host processes are paired on an isolated loopback Relay.  Host A
starts a conversation, lists Host B's opened workspace, connects to it, and a
local OpenAI-compatible SSE model asks the four read-only knowledge tools:

``search_skills`` -> ``read_skill`` ->
``search_project_memory`` -> ``recall_project_memory``

Both workspaces intentionally contain a same-named skill and a same-named
project-memory topic.  Host A's copies carry A-only markers; Host B's copies
carry B-only markers.  Every tool result must contain the B marker and must not
contain the A marker, proving that the connected conversation executes
knowledge tools against the target workspace instead of falling back to the
controller's local copy.

Everything runs under one temporary directory with loopback-only sockets.  It
never uses a real account, real model provider, production Relay, or any path
outside the fixture root.  The test only writes temporary fixtures and evidence;
it does not change product code or Git configuration.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import secrets
import shutil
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

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "remote-knowledge-e2e-owner"
PASSWORD = "remote-knowledge-e2e-" + secrets.token_urlsafe(18)
HOST_A_NAME = "remote-knowledge-host-a"
HOST_B_NAME = "remote-knowledge-host-b"
LABEL_A = "Remote Knowledge Host A"
LABEL_B = "Remote Knowledge Host B"
PROBE = "REMOTE_KNOWLEDGE_TARGET_PROBE"
SKILL_ID = "shared-remote-skill"
MEMORY_NAME = "shared-remote-topic"
SEARCH_SKILL_KEYWORD = "shared-knowledge-keyword"
SEARCH_MEMORY_KEYWORD = "shared-memory-keyword"
A_SKILL_MARKER = "HOST_A_SKILL_MARKER_4D2A"
B_SKILL_MARKER = "HOST_B_SKILL_MARKER_8F71"
A_MEMORY_MARKER = "HOST_A_MEMORY_MARKER_6C39"
B_MEMORY_MARKER = "HOST_B_MEMORY_MARKER_A5E2"
CALL_LIST = "knowledge_list"
CALL_CONNECT = "knowledge_connect"
CALL_SEARCH_SKILLS = "knowledge_search_skills"
CALL_READ_SKILL = "knowledge_read_skill"
CALL_SEARCH_MEMORY = "knowledge_search_memory"
CALL_RECALL_MEMORY = "knowledge_recall_memory"


def wait_for(label: str, read, *, timeout: float = 40.0):
    return base.wait_for(label, read, timeout=timeout, interval=0.2)


def answer_chunk(handler: BaseHTTPRequestHandler, delta: dict, finish: str | None = None) -> None:
    event = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
    handler.wfile.write(("data: " + json.dumps(event, ensure_ascii=False) + "\n\n").encode())
    handler.wfile.flush()


class KnowledgeModel(BaseHTTPRequestHandler):
    """A deterministic fake model; it never talks to a real provider."""

    def do_GET(self) -> None:
        if not self.path.rstrip("/").endswith("/models"):
            self.send_error(404)
            return
        payload = json.dumps(
            {
                "data": [
                    {
                        "id": fixture.MODEL_KEY,
                        "name": fixture.MODEL_KEY,
                        "max_output_tokens": 4096,
                    }
                ]
            }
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
                self.send_error(500, "remote knowledge fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if PROBE not in user:
            self.answer("remote knowledge fixture observed an unrelated request")
        elif CALL_LIST not in results:
            self.tool_call(
                fixture.LIST,
                {"intent": "列出 Host B 已开放的远程工作区"},
                CALL_LIST,
            )
        elif CALL_CONNECT not in results:
            self.tool_call(
                fixture.CONNECT,
                {
                    "intent": "连接 Host B 的远程工作区",
                    "target": connect.first_target(results[CALL_LIST]),
                },
                CALL_CONNECT,
            )
        elif CALL_SEARCH_SKILLS not in results:
            self.tool_call(
                "search_skills",
                {
                    "intent": "检索远程技能",
                    "keywords": [SEARCH_SKILL_KEYWORD],
                    "max_results": 2,
                },
                CALL_SEARCH_SKILLS,
            )
        elif CALL_READ_SKILL not in results:
            self.tool_call(
                "read_skill",
                {"intent": "读取远程技能全文", "skill_name": SKILL_ID},
                CALL_READ_SKILL,
            )
        elif CALL_SEARCH_MEMORY not in results:
            self.tool_call(
                "search_project_memory",
                {
                    "intent": "检索远程项目记忆",
                    "keywords": [SEARCH_MEMORY_KEYWORD],
                    "max_results": 2,
                },
                CALL_SEARCH_MEMORY,
            )
        elif CALL_RECALL_MEMORY not in results:
            self.tool_call(
                "recall_project_memory",
                {"intent": "读取远程专题全文", "name": MEMORY_NAME},
                CALL_RECALL_MEMORY,
            )
        else:
            self.answer("remote knowledge sequence observed")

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


class KnowledgeServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, KnowledgeModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def memory_namespace(workspace: Path) -> str:
    """Mirror ``knowledge::topics::workspace_namespace`` for fixture setup."""

    canonical = workspace.resolve()
    slug = ""
    separator = False
    for character in canonical.name:
        if character.isalnum() or character in "_.-":
            slug += character
            separator = False
        elif not separator:
            slug += "-"
            separator = True
    slug = slug.strip(".-")[:48] or "workspace"
    digest = hashlib.sha256(str(canonical).encode("utf-8")).hexdigest()
    return f"{slug}-{digest[:16]}"


def write_skill(workspace: Path, marker: str) -> None:
    folder = workspace / ".astrion" / "skills" / SKILL_ID
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "SKILL.md").write_text(
        "---\n"
        "name: Shared Remote Skill\n"
        f"description: {marker} shared skill\n"
        "---\n"
        f"{SEARCH_SKILL_KEYWORD} {marker}\n"
        "This skill belongs to exactly one fixture workspace.\n",
        encoding="utf-8",
    )


def write_memory(workspace: Path, data: Path, marker: str) -> None:
    topics = data / "memory" / memory_namespace(workspace) / "topics"
    topics.mkdir(parents=True, exist_ok=True)
    (topics / f"{MEMORY_NAME}.md").write_text(
        "---\n"
        "name: Shared Remote Topic\n"
        f"description: {marker} shared memory\n"
        "---\n"
        f"{SEARCH_MEMORY_KEYWORD} {marker}\n"
        "This memory belongs to exactly one fixture workspace.\n",
        encoding="utf-8",
    )


def seed_workspace(
    workspace: Path, data: Path, skill_marker: str, memory_marker: str
) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    data.mkdir(parents=True, exist_ok=True)
    write_skill(workspace, skill_marker)
    write_memory(workspace, data, memory_marker)


def assert_result(result: dict | None, *, b_marker: str, a_marker: str, label: str) -> str:
    assert isinstance(result, dict), (label, result)
    assert result.get("success") is True, (label, result)
    encoded = json.dumps(result, ensure_ascii=False)
    assert b_marker in encoded, (label, "missing B marker", result)
    assert a_marker not in encoded, (label, "leaked A marker", result)
    return encoded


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

    fixture.write_catalog(
        hosts["a"]["catalog"], "default", [("default", LABEL_A, hosts["a"]["workspace"])]
    )
    fixture.write_catalog(
        hosts["b"]["catalog"], "default", [("default", LABEL_B, hosts["b"]["workspace"])]
    )

    seed_workspace(
        hosts["a"]["workspace"],
        hosts["a"]["data"],
        A_SKILL_MARKER,
        A_MEMORY_MARKER,
    )
    seed_workspace(
        hosts["b"]["workspace"],
        hosts["b"]["data"],
        B_SKILL_MARKER,
        B_MEMORY_MARKER,
    )
    assert A_SKILL_MARKER in (hosts["a"]["workspace"] / ".astrion/skills" / SKILL_ID / "SKILL.md").read_text()
    assert B_SKILL_MARKER in (hosts["b"]["workspace"] / ".astrion/skills" / SKILL_ID / "SKILL.md").read_text()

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

    provider = KnowledgeServer(("127.0.0.1", 0))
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
        listed = fixture.wait_directory(
            hosts["a"],
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == hosts["b"]["device_id"],
            "Host B opened workspace publication",
        )
        assert LABEL_A not in json.dumps(listed, ensure_ascii=False), listed
        evidence_lines.append("host_b_open_workspace_visible=ok")
        base.step("Host A sees Host B's opened workspace")

        conversation = fixture.create_conversation(hosts["a"])
        rows = fixture.category_rows(hosts["a"], conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        fixture.set_category(hosts["a"], conversation, True)
        base.step("remote_workspace category enabled for the probe conversation")

        task_id = connect.start_probe(hosts["a"], conversation, PROBE)
        pending = connect.pending_connect_approval(hosts["a"], conversation, timeout=60)
        assert pending.get("approval_type") == "remote_workspace", pending
        assert pending.get("tool_name") == fixture.CONNECT, pending
        connect.decide_connect_approval(hosts["a"], pending, "approved")
        state = connect.wait_task(hosts["a"], task_id, timeout=180)
        assert state.get("status") == "succeeded", state

        record = next(item for item in provider.requests if item["user"] == PROBE)
        for name in (
            "search_skills",
            "read_skill",
            "search_project_memory",
            "recall_project_memory",
        ):
            assert name in record["tools"], (name, record["tools"])
        calls = [item for item in provider.calls if item["user"] == PROBE]
        assert [item["call_id"] for item in calls] == [
            CALL_LIST,
            CALL_CONNECT,
            CALL_SEARCH_SKILLS,
            CALL_READ_SKILL,
            CALL_SEARCH_MEMORY,
            CALL_RECALL_MEMORY,
        ], calls

        def result(call_id: str) -> dict:
            return fixture.wait_result(provider, call_id, PROBE)

        skill_search = result(CALL_SEARCH_SKILLS)
        encoded = assert_result(
            skill_search,
            b_marker=B_SKILL_MARKER,
            a_marker=A_SKILL_MARKER,
            label="search_skills",
        )
        assert skill_search.get("count", 0) >= 1, skill_search
        assert SEARCH_SKILL_KEYWORD in encoded, skill_search

        skill_read = result(CALL_READ_SKILL)
        assert_result(
            skill_read,
            b_marker=B_SKILL_MARKER,
            a_marker=A_SKILL_MARKER,
            label="read_skill",
        )
        assert skill_read.get("skill_id") == SKILL_ID, skill_read

        memory_search = result(CALL_SEARCH_MEMORY)
        encoded = assert_result(
            memory_search,
            b_marker=B_MEMORY_MARKER,
            a_marker=A_MEMORY_MARKER,
            label="search_project_memory",
        )
        assert memory_search.get("count", 0) >= 1, memory_search
        assert SEARCH_MEMORY_KEYWORD in encoded, memory_search

        memory_read = result(CALL_RECALL_MEMORY)
        assert_result(
            memory_read,
            b_marker=B_MEMORY_MARKER,
            a_marker=A_MEMORY_MARKER,
            label="recall_project_memory",
        )
        assert memory_read.get("memory_name") == MEMORY_NAME, memory_read
        assert str(hosts["b"]["data"]) in json.dumps(memory_read, ensure_ascii=False), memory_read
        assert str(hosts["a"]["data"]) not in json.dumps(memory_read, ensure_ascii=False), memory_read

        assert not provider.errors, provider.errors
        evidence_lines.extend(
            [
                "search_skills_remote_b_only=ok",
                "read_skill_remote_b_only=ok",
                "search_project_memory_remote_b_only=ok",
                "recall_project_memory_remote_b_only=ok",
                "host_a_local_markers_absent=ok",
                "fake_model_errors=0",
            ]
        )
        report = ["Astrion Remote two-Host knowledge routing E2E: PASS"] + evidence_lines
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
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-knowledge-", dir=TMP_ROOT))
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
