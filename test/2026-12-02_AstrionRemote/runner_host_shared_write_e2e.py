#!/usr/bin/env python3
"""Host A -> Relay -> standalone Runner B file write/edit acceptance.

The fixture deliberately separates the two ends' same-named files:

* Host A has a local ``same-name.txt`` copy with an A-only marker.
* Runner B shares a real Git repository whose ``same-name.txt`` starts with
  Runner-only bytes.
* A real ``astrion-headless`` Host A is paired with the standalone
  ``astrion-remote`` Runner through an isolated loopback Relay.
* A local fake OpenAI-compatible SSE model drives the real Host task through
  ``list_remote_workspaces`` -> ``connect_remote_workspace`` -> ``read_file``
  -> ``write_file`` (rejected) -> ``write_file`` (approved) -> ``edit_file``
  (approved).
* The first write approval is rejected and must leave Runner B's exact bytes
  and Git diff untouched.
* The approved write and edit must return a checksum matching the final file bytes, produce the
  exact bytes on Runner B's disk, and appear in Host A's remote Git diff.  Host
  A's local same-named copy must remain byte-for-byte unchanged throughout.

This is a black-box end-to-end check: it never calls Runner's internal request
format, never uses a production account/Relay/model, and never writes outside
the temporary fixture root.  If the current Host route still reports
``remote_tool_unavailable`` for ``write_file``, the fixture records a RED
evidence line instead of pretending the write path works.

Run with freshly built debug binaries::

    python3 -B test/2026-12-02_AstrionRemote/runner_host_shared_write_e2e.py \\
        --evidence test/2026-12-02_AstrionRemote/runner_host_shared_write_e2e_evidence.txt
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import secrets
import shutil
import sys
import tempfile
import threading
import time
import traceback
from http.server import ThreadingHTTPServer
from pathlib import Path
from urllib.parse import quote, urlencode

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_git_disconnect_e2e as git_fixture  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402
import runner_host_shared_read_e2e as runner_fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "runner-write-e2e-owner"
PASSWORD = "runner-write-e2e-" + secrets.token_urlsafe(24)
HOST_NAME = "runner-write-host-a"
RUNNER_NAME = "runner-write-owner"
RUNNER_LABEL = "Runner Write B"
LIST = fixture.LIST
CONNECT = fixture.CONNECT
B_BRANCH = "runner-write-branch"
FILE = "same-name.txt"

A_COPY = (
    b"host-a-local\n"
    b"A_LOCAL_MARKER_5E1C\n"
    b"line-three-a\n"
    b"line-four-a\n"
)
B_ORIGINAL = (
    b"runner-b-baseline\n"
    b"B_ORIGINAL_MARKER_7A2D\n"
    b"line-three-b\n"
    b"line-four-b\n"
)
REJECTED_WRITE = (
    b"runner-b-baseline\n"
    b"B_REJECTED_MARKER_9F3E\n"
    b"line-three-b\n"
    b"line-four-b\n"
)
APPROVED_WRITE = (
    b"runner-b-baseline\n"
    b"B_APPROVED_MARKER_2C4F\n"
    b"line-three-b\n"
    b"line-four-b\n"
)
EDITED_WRITE = (
    b"runner-b-baseline\n"
    b"B_EDITED_MARKER_6D8A\n"
    b"line-three-b\n"
    b"line-four-b\n"
)
EDIT_OLD = (
    "runner-b-baseline\n"
    "B_APPROVED_MARKER_2C4F\n"
    "line-three-b\n"
)
EDIT_NEW = (
    "runner-b-baseline\n"
    "B_EDITED_MARKER_6D8A\n"
    "line-three-b\n"
)

READ_PROBE = "RUNNER_SHARED_WRITE_READ_PROBE_4B1C"
WRITE_REJECT_PROBE = "RUNNER_SHARED_WRITE_REJECT_PROBE_8D2E"
WRITE_APPROVE_PROBE = "RUNNER_SHARED_WRITE_APPROVE_PROBE_1F7A"
EDIT_PROBE = "RUNNER_SHARED_WRITE_EDIT_PROBE_6C9D"
SKILL_PROBE = "RUNNER_SHARED_SKILL_PROBE_84E2"
SKILL_ID = "remote-fixture-skill"
SKILL_SOURCE = f"drafts/{SKILL_ID}"
SKILL_TEXT = "---\nname: remote-fixture-skill\ndescription: fixture-skill-84E2\n---\n# Remote fixture skill\n"
CALL_SKILL = "runner_archive_skill"
CALL_SKILL_SEARCH = "runner_search_archived_skill"
CALL_SKILL_READ = "runner_read_archived_skill"
CALL_LIST = "runner_write_list"
CALL_CONNECT = "runner_write_connect"
CALL_READ = "runner_write_read"
CALL_WRITE_REJECT = "runner_write_reject"
CALL_WRITE_APPROVE = "runner_write_approve"
CALL_EDIT_READ = "runner_write_edit_read"
CALL_EDIT = "runner_write_edit"


class WriteModel(connect.ConnectModel):
    """A tiny stateful SSE provider; it never talks to a real model."""

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if READ_PROBE in user:
            self._read_flow(results)
        elif WRITE_REJECT_PROBE in user:
            self._write_flow(results, CALL_WRITE_REJECT, REJECTED_WRITE)
        elif WRITE_APPROVE_PROBE in user:
            self._write_flow(results, CALL_WRITE_APPROVE, APPROVED_WRITE)
        elif EDIT_PROBE in user:
            self._edit_flow(results)
        elif SKILL_PROBE in user:
            if results.get(CALL_SKILL_READ) is not None:
                self.answer("runner archived skill is readable")
            elif results.get(CALL_SKILL_SEARCH) is not None:
                self.tool_call("read_skill", {"skill_name": SKILL_ID, "intent": "读取目标归档"}, CALL_SKILL_READ)
            elif results.get(CALL_SKILL) is not None:
                self.tool_call("search_skills", {"keywords": ["fixture-skill-84E2"], "intent": "查找目标归档"}, CALL_SKILL_SEARCH)
            else:
                self.tool_call("create_skill", {"source_dir": SKILL_SOURCE, "intent": "归档目标技能"}, CALL_SKILL)
        else:
            self.answer("runner shared-write fixture observed an unrelated request")

    def _read_flow(self, results: dict[str, dict | None]) -> None:
        if results.get(CALL_READ) is not None:
            self.answer("runner shared-write read sequence observed")
        elif results.get(CALL_CONNECT) is not None:
            self.tool_call(
                "read_file",
                {"path": FILE, "type": "read", "intent": "读取 Runner B 的同名文件"},
                CALL_READ,
            )
        elif results.get(CALL_LIST) is not None:
            self.tool_call(
                CONNECT,
                {
                    "intent": "连接 Runner B 工作区",
                    "target": connect.first_target(results[CALL_LIST]),
                },
                CALL_CONNECT,
            )
        else:
            self.tool_call(
                LIST,
                {"intent": "列出已开放的远程工作区"},
                CALL_LIST,
            )

    def _write_flow(
        self, results: dict[str, dict | None], call_id: str, content: bytes
    ) -> None:
        if results.get(call_id) is not None:
            self.answer("runner shared-write request observed")
            return
        self.tool_call(
            "write_file",
            {
                "file_path": FILE,
                "content": content.decode("utf-8"),
                "append": False,
                "intent": "写入 Runner B 同名文件",
            },
            call_id,
        )

    def _edit_flow(self, results: dict[str, dict | None]) -> None:
        if results.get(CALL_EDIT) is not None:
            self.answer("runner shared-write edit sequence observed")
        elif results.get(CALL_EDIT_READ) is not None:
            self.tool_call(
                "edit_file",
                {
                    "file_path": FILE,
                    "replacements": [
                        {
                            "old_string": EDIT_OLD,
                            "new_string": EDIT_NEW,
                            "replace_all": False,
                        }
                    ],
                    "intent": "精确修改 Runner B 同名文件",
                },
                CALL_EDIT,
            )
        else:
            self.tool_call(
                "read_file",
                {"path": FILE, "type": "read", "intent": "编辑前重新读取 Runner B 文件"},
                CALL_EDIT_READ,
            )


class WriteServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, WriteModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


class ApprovalNotReached(AssertionError):
    """The Host never exposed a write approval for the model's tool call."""

    def __init__(self, tool_name: str, call_id: str, result: dict | None):
        self.tool_name = tool_name
        self.call_id = call_id
        self.result = result
        super().__init__(
            f"{tool_name} did not reach an approval; result="
            f"{json.dumps(result, ensure_ascii=False)}"
        )


def sha256_bytes(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def prepare_runner_repo(workspace: Path) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    git_fixture.init_repo(workspace, B_BRANCH)
    (workspace / FILE).write_bytes(B_ORIGINAL)
    git_fixture.commit(workspace, "runner write baseline")


def prepare_host_workspace(workspace: Path) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    (workspace / FILE).write_bytes(A_COPY)


def pending_tool_approval(
    host: dict, conversation_id: str, call_id: str, tool_name: str
) -> dict | None:
    query = urlencode({"conversation_id": conversation_id})
    data = host["direct"].request(
        "GET", f"/api/tool-approvals/pending?{query}"
    ).json()
    if data.get("success") is not True:
        return None
    for item in data.get("items", []):
        if item.get("tool_call_id") == call_id and item.get("tool_name") == tool_name:
            return item
    return None


def result_for(provider: WriteServer, probe: str, call_id: str) -> dict | None:
    for record in provider.requests:
        if record.get("user") == probe and call_id in record.get("results", {}):
            value = record["results"][call_id]
            return value if isinstance(value, dict) else {"value": value}
    return None


def wait_model_tool_result(
    provider: WriteServer, call_id: str, probe: str, *, timeout: float = 120.0
) -> dict:
    """Wait for a model-visible tool result without relying on a 40s default."""
    record = fixture.wait_for(
        f"model result {call_id}",
        lambda: next(
            (
                item
                for item in provider.requests
                if item.get("user") == probe and call_id in item.get("results", {})
            ),
            None,
        ),
        timeout=timeout,
    )
    value = record["results"][call_id]
    assert isinstance(value, dict), value
    return value


def wait_tool_approval(
    host: dict,
    provider: WriteServer,
    conversation_id: str,
    call_id: str,
    tool_name: str,
    probe: str,
    *,
    timeout: float = 45.0,
    approval_type: str = "sandbox_write",
) -> dict:
    """Wait for the real approval, or raise with the model-visible tool result.

    If the Host has not wired remote mutation yet, the tool result appears
    immediately as ``remote_tool_unavailable`` and no approval is ever created.
    Converting that case into ``ApprovalNotReached`` keeps the red test short
    and gives the evidence file the actual product response.
    """
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = result_for(provider, probe, call_id)
        if result is not None:
            raise ApprovalNotReached(tool_name, call_id, result)
        approval = pending_tool_approval(host, conversation_id, call_id, tool_name)
        if approval is not None:
            assert approval.get("approval_type") == approval_type, approval
            return approval
        time.sleep(0.2)
    raise ApprovalNotReached(tool_name, call_id, None)


def decide_approval(host: dict, approval: dict, decision: str) -> None:
    approval_id = approval.get("approval_id") or approval.get("id")
    assert isinstance(approval_id, str) and approval_id, approval
    result = host["direct"].request(
        "POST",
        f"/api/tool-approvals/{quote(approval_id, safe='')}/decision",
        {"decision": decision},
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()
    assert result.get("success") is True, result


def environment_url(conversation_id: str) -> str:
    return (
        "/api/remote/workspaces/default/conversations/"
        + quote(conversation_id, safe="")
        + "/environment"
    )


def binding_id(host: dict, conversation_id: str) -> str:
    snapshot = host["direct"].request("GET", environment_url(conversation_id)).json()
    binding = snapshot.get("binding")
    assert isinstance(binding, dict), snapshot
    value = binding.get("id")
    assert isinstance(value, str) and value, binding
    return value


def git_diff(host: dict, conversation_id: str) -> dict:
    query = urlencode({"conversation_id": conversation_id, "context": "3"})
    return host["direct"].request("GET", f"/api/project/git-diff?{query}").json()


def diff_files(payload: dict) -> list[dict]:
    assert payload.get("success") is True, payload
    data = payload.get("data")
    assert isinstance(data, dict) and data.get("has_git") is True, payload
    files = data.get("files")
    assert isinstance(files, list), payload
    return files


def diff_lines(payload: dict) -> list[tuple[str, str]]:
    lines: list[tuple[str, str]] = []
    for file in diff_files(payload):
        hunks = file.get("hunks")
        assert isinstance(hunks, list), file
        for hunk in hunks:
            for line in hunk.get("lines", []):
                if isinstance(line, dict):
                    lines.append((str(line.get("kind")), str(line.get("text"))))
    return lines


def assert_unchanged(path: Path, expected: bytes, label: str) -> None:
    actual = path.read_bytes()
    assert actual == expected, (
        f"{label} changed unexpectedly: got {actual!r}, expected {expected!r}"
    )


def run_read_probe(host: dict, conversation: str, provider: WriteServer) -> str:
    fixture.set_category(host, conversation, True)
    task_id = connect.start_probe(host, conversation, READ_PROBE)
    pending = connect.pending_connect_approval(host, conversation, timeout=60)
    assert pending.get("approval_type") == "remote_workspace", pending
    assert pending.get("tool_name") == CONNECT, pending
    connect.decide_connect_approval(host, pending, "approved")
    state = connect.wait_task(host, task_id, timeout=180)
    assert state.get("status") == "succeeded", state

    result = connect.wait_model_result(provider, CALL_CONNECT, READ_PROBE, timeout=120)
    assert result.get("success") is True, result
    assert result.get("device_name") == RUNNER_NAME, result
    read = connect.wait_model_result(provider, CALL_READ, READ_PROBE, timeout=120)
    assert read.get("success") is True, read
    assert read.get("path") == FILE, read
    assert read.get("content") == B_ORIGINAL.decode("utf-8"), read
    remote = read.get("remote_source")
    assert isinstance(remote, dict), read
    assert remote.get("device") == RUNNER_NAME, remote
    assert remote.get("workspace") == RUNNER_LABEL, remote
    encoded = json.dumps(read, ensure_ascii=False)
    assert "A_LOCAL_MARKER_5E1C" not in encoded, read
    return binding_id(host, conversation)


def run_write_rejected(
    host: dict,
    conversation: str,
    provider: WriteServer,
    runner_file: Path,
    host_file: Path,
    binding: str,
) -> None:
    before_diff = git_diff(host, conversation)
    assert diff_files(before_diff) == [], before_diff
    task_id = connect.start_probe(host, conversation, WRITE_REJECT_PROBE)
    approval = wait_tool_approval(
        host, provider, conversation, CALL_WRITE_REJECT, "write_file", WRITE_REJECT_PROBE
    )
    arguments = approval.get("arguments")
    assert isinstance(arguments, dict), approval
    assert arguments.get("file_path") == FILE, approval
    assert approval["preview"]["remote_source"]["binding"] == binding, approval
    assert arguments.get("content") == REJECTED_WRITE.decode("utf-8"), approval
    assert arguments.get("append") is False, approval
    decide_approval(host, approval, "rejected")
    state = connect.wait_task(host, task_id, timeout=180)
    assert state.get("status") == "succeeded", state
    result = wait_model_tool_result(provider, CALL_WRITE_REJECT, WRITE_REJECT_PROBE)
    assert result.get("success") is False, result
    encoded = json.dumps(result, ensure_ascii=False).lower()
    assert any(
        word in encoded
        for word in ("approval_rejected", "rejected", "denied", "拒绝", "未获批准")
    ), result
    assert_unchanged(runner_file, B_ORIGINAL, "Runner B file after rejected write")
    assert_unchanged(host_file, A_COPY, "Host A copy after rejected write")
    after_diff = git_diff(host, conversation)
    assert diff_files(after_diff) == [], after_diff
    assert binding_id(host, conversation) == binding


def assert_edit_archive(host, conversation, host_file, runner_file, marker, binding):
    def patches(project):
        history = project / ".astrion" / "modify_history"
        return [patch.read_bytes() for patch in history.glob("remote-*/*.diff")]

    target_patch = next((patch for patch in patches(runner_file.parent) if marker.encode() in patch), None)
    assert target_patch is not None, marker
    assert target_patch in patches(host_file.parent), marker
    files = [
        file for row in git_fixture.conversation_messages(host, conversation)
        for file in (row.get("metadata") or {}).get("edit_summary", {}).get("files", [])
        if file.get("remote_source", {}).get("binding") == binding
    ]
    matching = [file for file in files if any(line.get("content") == marker for line in file.get("lines", []))]
    assert any(file["path"] == FILE and file["remote_source"]["workspace"] == "Runner Write B"
               and file["truncated"] is False for file in matching), files


def run_write_approved(
    host: dict,
    conversation: str,
    provider: WriteServer,
    runner_file: Path,
    host_file: Path,
    binding: str,
) -> tuple[dict, dict]:
    task_id = connect.start_probe(host, conversation, WRITE_APPROVE_PROBE)
    approval = wait_tool_approval(
        host, provider, conversation, CALL_WRITE_APPROVE, "write_file", WRITE_APPROVE_PROBE
    )
    arguments = approval.get("arguments")
    assert isinstance(arguments, dict), approval
    assert arguments.get("file_path") == FILE, approval
    assert approval["preview"]["remote_source"]["binding"] == binding, approval
    assert arguments.get("content") == APPROVED_WRITE.decode("utf-8"), approval
    assert arguments.get("append") is False, approval
    decide_approval(host, approval, "approved")
    state = connect.wait_task(host, task_id, timeout=180)
    assert state.get("status") == "succeeded", state

    result = wait_model_tool_result(provider, CALL_WRITE_APPROVE, WRITE_APPROVE_PROBE)
    assert result.get("success") is True, result
    assert result.get("path") == FILE, result
    assert result.get("mode") == "w", result
    assert result["version"]["sha256"] == base64.b64encode(hashlib.sha256(APPROVED_WRITE).digest()).decode(), result
    assert "history_error" not in result, result
    assert_edit_archive(host, conversation, host_file, runner_file, "B_APPROVED_MARKER_2C4F", binding)
    assert_unchanged(runner_file, APPROVED_WRITE, "Runner B file after approved write")
    assert_unchanged(host_file, A_COPY, "Host A copy after approved write")
    assert binding_id(host, conversation) == binding

    payload = git_diff(host, conversation)
    files = diff_files(payload)
    by_path = {item.get("path"): item for item in files if isinstance(item, dict)}
    assert set(by_path) == {FILE}, by_path
    assert (by_path[FILE].get("additions"), by_path[FILE].get("deletions")) == (1, 1), by_path[FILE]
    lines = diff_lines(payload)
    assert ("delete", "B_ORIGINAL_MARKER_7A2D") in lines, lines
    assert ("add", "B_APPROVED_MARKER_2C4F") in lines, lines
    encoded = json.dumps(payload, ensure_ascii=False)
    assert "A_LOCAL_MARKER_5E1C" not in encoded, payload
    return payload, result


def run_edit_approved(
    host: dict,
    conversation: str,
    provider: WriteServer,
    runner_file: Path,
    host_file: Path,
    binding: str,
) -> tuple[dict, dict]:
    task_id = connect.start_probe(host, conversation, EDIT_PROBE)
    approval = wait_tool_approval(
        host, provider, conversation, CALL_EDIT, "edit_file", EDIT_PROBE
    )
    arguments = approval.get("arguments")
    assert isinstance(arguments, dict), approval
    assert arguments.get("file_path") == FILE, approval
    assert approval["preview"]["remote_source"]["binding"] == binding, approval
    replacements = arguments.get("replacements")
    assert isinstance(replacements, list) and len(replacements) == 1, approval
    replacement = replacements[0]
    assert replacement.get("old_string") == EDIT_OLD, approval
    assert replacement.get("new_string") == EDIT_NEW, approval
    assert replacement.get("replace_all") is False, approval
    decide_approval(host, approval, "approved")
    state = connect.wait_task(host, task_id, timeout=180)
    assert state.get("status") == "succeeded", state

    result = wait_model_tool_result(provider, CALL_EDIT, EDIT_PROBE)
    assert result.get("success") is True, result
    assert result.get("path") == FILE, result
    assert result["version"]["sha256"] == base64.b64encode(hashlib.sha256(EDITED_WRITE).digest()).decode(), result
    assert "history_error" not in result, result
    assert_edit_archive(host, conversation, host_file, runner_file, "B_EDITED_MARKER_6D8A", binding)
    assert result.get("write_performed") is True, result
    assert result.get("replacements") == 1, result
    assert result.get("replacement_groups") == 1, result

    # Reading again before the edit must return the approved-write bytes, not
    # Host A's local copy.
    read_back = wait_model_tool_result(provider, CALL_EDIT_READ, EDIT_PROBE)
    assert read_back.get("success") is True, read_back
    assert read_back.get("content") == APPROVED_WRITE.decode("utf-8"), read_back

    assert_unchanged(runner_file, EDITED_WRITE, "Runner B file after approved edit")
    assert_unchanged(host_file, A_COPY, "Host A copy after approved edit")
    assert binding_id(host, conversation) == binding

    payload = git_diff(host, conversation)
    files = diff_files(payload)
    by_path = {item.get("path"): item for item in files if isinstance(item, dict)}
    assert set(by_path) == {FILE}, by_path
    assert (by_path[FILE].get("additions"), by_path[FILE].get("deletions")) == (1, 1), by_path[FILE]
    lines = diff_lines(payload)
    assert ("delete", "B_ORIGINAL_MARKER_7A2D") in lines, lines
    assert ("add", "B_EDITED_MARKER_6D8A") in lines, lines
    encoded = json.dumps(payload, ensure_ascii=False)
    assert "B_APPROVED_MARKER_2C4F" not in encoded, payload
    assert "A_LOCAL_MARKER_5E1C" not in encoded, payload
    return payload, result


def run_acceptance(root: Path, evidence: Path | None = None) -> list[str]:
    host_binary = Path(
        os.environ.get(
            "ASTRION_HEADLESS_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        )
    ).resolve()
    runner_binary = Path(
        os.environ.get(
            "ASTRION_REMOTE_BIN",
            ROOT / "backend-rust" / "target" / "debug" / "astrion-remote",
        )
    ).resolve()
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary
    assert runner_binary.is_file() and os.access(runner_binary, os.X_OK), runner_binary
    assert relay_binary is not None, "Relay binary not found"
    host_hash = sha256_file(host_binary)
    runner_hash = sha256_file(runner_binary)
    relay_hash = sha256_file(relay_binary)
    base.step(f"Host binary: {host_binary} sha256={host_hash}")
    base.step(f"Runner binary: {runner_binary} sha256={runner_hash}")
    base.step(f"Relay binary: {relay_binary} sha256={relay_hash}")

    process_logs = root / "process-logs"
    process_logs.mkdir(parents=True, exist_ok=True)
    env = base.fixture_environment(root)
    for key in base.DESKTOP_ENV_KEYS:
        env.pop(key, None)
    assert "ASTRION_DESKTOP_VERSION" not in env
    static = ROOT / "static"
    assert (static / "index.html").is_file(), "built frontend is missing"

    tls = base.TlsAuthority(root / "tls")
    common = {
        "ASTRION_RESOURCE_ROOT": str(ROOT),
        "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }
    env.update(common)

    runner_home = root / "home-runner"
    runner_home.mkdir()
    runner_data = root / "runner-data"
    runner_data.mkdir()
    runner_data.chmod(0o700)
    runner_workspace = root / "runner-workspace"
    prepare_runner_repo(runner_workspace)
    runner_file = runner_workspace / FILE
    runner_env = {
        **os.environ,
        "HOME": str(runner_home),
        "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }

    host = {
        "label": "Runner Write Host A",
        "name": HOST_NAME,
        "home": root / "home-host",
        "data": root / "data-host",
        "logs": root / "logs-host",
        "workspace": root / "workspace-host",
        "catalog": root / "config-host" / "host_workspaces.json",
    }
    for path in (
        host["home"],
        host["data"],
        host["logs"],
        host["workspace"],
        host["catalog"].parent,
    ):
        path.mkdir(parents=True, exist_ok=True)
    prepare_host_workspace(host["workspace"])
    host_file = host["workspace"] / FILE
    assert host_file.read_bytes() == A_COPY
    assert runner_file.read_bytes() == B_ORIGINAL
    assert A_COPY != B_ORIGINAL
    host_env = {
        **env,
        "HOME": str(host["home"]),
        "USERPROFILE": str(host["home"]),
        "ASTRION_DATA_ROOT": str(root / "astrion-host"),
        "DATA_DIR": str(host["data"]),
        "LOGS_DIR": str(host["logs"]),
        "HOST_WORKSPACES_FILE": str(host["catalog"]),
        "DEFAULT_PROJECT_PATH": str(host["workspace"]),
        "HOST_PROJECT_PATH": str(host["workspace"]),
        "ASTRION_DESKTOP_STOP_STDIN": "1",
    }
    fixture.write_catalog(
        host["catalog"], "default", [("default", host["label"], host["workspace"])]
    )

    provider = WriteServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    relay_process = None
    relay_log = process_logs / "relay.log"
    proxy = None
    host_process = None
    runner_context = None
    evidence_lines: list[str] = [
        f"host_binary={host_binary}",
        f"host_binary_sha256={host_hash}",
        f"runner_binary={runner_binary}",
        f"runner_binary_sha256={runner_hash}",
        f"relay_binary={relay_binary}",
        f"relay_binary_sha256={relay_hash}",
        f"runner_b_file_sha256={sha256_bytes(B_ORIGINAL)}",
        f"host_a_copy_sha256={sha256_bytes(A_COPY)}",
    ]
    try:
        relay, proxy, relay_process, relay_log, invite, relay_origin = (
            connect.start_local_relay(root, env, tls, process_logs)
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

        enrollment = relay.request("POST", "/api/enrollments", {}).json()
        code = enrollment.get("code")
        assert isinstance(code, str) and len(code) == 43, enrollment
        paired = runner_fixture.runner_cli(
            runner_binary,
            runner_data,
            root,
            runner_env,
            "pair",
            relay_origin,
            RUNNER_NAME,
            code=code + "\n",
        )
        runner_device_id = paired.get("id")
        assert isinstance(runner_device_id, str), paired
        assert paired.get("fingerprint"), paired
        approved = relay.request(
            "POST", f"/api/devices/{runner_device_id}/approve", {}
        ).json()
        assert approved.get("ok") is True, approved
        shared = runner_fixture.runner_cli(
            runner_binary,
            runner_data,
            root,
            runner_env,
            "share",
            RUNNER_LABEL,
            str(runner_workspace),
        )
        assert isinstance(shared.get("id"), str), shared
        runner_fixture.runner_cli(
            runner_binary, runner_data, root, runner_env, "policy", "off", "off"
        )
        runner_context = runner_fixture.running(
            [str(runner_binary), "--data", str(runner_data), "run"],
            runner_env,
            root,
            process_logs / "runner.log",
        )
        runner_context.__enter__()
        runner_fixture.wait_runner_online(relay, runner_device_id)
        evidence_lines.append("runner_cli_pair_approve_share_run=ok")
        base.step("Standalone Runner paired, approved, shared and online")

        host_process, direct, token = fixture.start_host(
            host_binary,
            host_env,
            data=host["data"],
            workspace=host["workspace"],
            static=static,
            label=host["label"],
            log=process_logs / "host.log",
            endpoint=endpoint,
            model_base_url=f"http://127.0.0.1:{model_port}/v1",
        )
        host["direct"] = direct
        host["csrf"] = token
        before = direct.request("GET", "/api/remote/device").json()
        assert before.get("device") is None, before
        host_device_id = fixture.base_pair(
            relay, direct, token, relay_origin, HOST_NAME
        )
        fixture.wait_for(
            "Host Relay online",
            lambda: fixture._online(relay, host_device_id),
            timeout=60,
        )
        evidence_lines.append("host_pair_online=ok")
        base.step("Real Host A paired and online")

        fixture.wait_directory(
            host,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == RUNNER_LABEL
            and rows[0].get("device") == runner_device_id,
            "Runner workspace publication",
        )
        evidence_lines.append("host_sees_runner_workspace=ok")
        base.step("Host A sees the Runner workspace")

        conversation = fixture.create_conversation(host)
        rows = fixture.category_rows(host, conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        binding = run_read_probe(host, conversation, provider)
        evidence_lines.append(f"binding_id={binding}")
        evidence_lines.append("runner_read_same_name=ok")
        evidence_lines.append("host_a_marker_absent_from_runner_read=ok")
        base.step("Read Runner B's same-named file through the real binding")

        run_write_rejected(
            host, conversation, provider, runner_file, host_file, binding
        )
        evidence_lines.append("write_file_rejected_approval=ok")
        evidence_lines.append("rejected_write_no_disk_change=ok")
        evidence_lines.append("rejected_write_no_git_diff=ok")
        base.step("Rejected write_file left Runner B bytes and diff untouched")

        write_diff, write_result = run_write_approved(
            host, conversation, provider, runner_file, host_file, binding
        )
        evidence_lines.append("write_file_approved_approval=ok")
        evidence_lines.append(
            "write_file_result_version_sha256=" + write_result["version"]["sha256"]
        )
        evidence_lines.append("write_file_disk_bytes=ok")
        evidence_lines.append("write_file_archives_identical_and_summary_has_source=ok")
        evidence_lines.append("host_a_copy_unchanged_after_write=ok")
        evidence_lines.append("b_git_diff_after_write=same-name.txt:1/1")
        base.step("Approved write_file produced exact Runner B bytes and Git diff")

        edit_diff, edit_result = run_edit_approved(
            host, conversation, provider, runner_file, host_file, binding
        )
        evidence_lines.append("edit_file_approved_approval=ok")
        evidence_lines.append(
            "edit_file_result_version_sha256=" + edit_result["version"]["sha256"]
        )
        evidence_lines.append("edit_file_disk_bytes=ok")
        evidence_lines.append("edit_file_archives_identical_and_summary_has_source=ok")
        evidence_lines.append("host_a_copy_unchanged_after_edit=ok")
        evidence_lines.append("b_git_diff_after_edit=same-name.txt:1/1")
        evidence_lines.append("b_git_diff_final_marker=ok")
        base.step("Approved edit_file produced exact Runner B bytes and final Git diff")
        assert edit_diff.get("success") is True, edit_diff

        skill = runner_workspace / SKILL_SOURCE
        skill.mkdir(parents=True)
        (skill / "SKILL.md").write_text(SKILL_TEXT, encoding="utf-8")
        source_a = host["workspace"] / SKILL_SOURCE
        source_a.mkdir(parents=True)
        (source_a / "SKILL.md").write_text("A local skill draft", encoding="utf-8")
        task_id = connect.start_probe(host, conversation, SKILL_PROBE)
        approval = wait_tool_approval(host, provider, conversation, CALL_SKILL, "create_skill", SKILL_PROBE)
        assert approval["preview"]["remote_source"]["binding"] == binding, approval
        decide_approval(host, approval, "approved")
        state = connect.wait_task(host, task_id, timeout=180)
        assert state.get("status") == "succeeded", state
        result = wait_model_tool_result(provider, CALL_SKILL, SKILL_PROBE)
        assert result["success"] is True and result["skill_name"] == SKILL_ID, result
        search = wait_model_tool_result(provider, CALL_SKILL_SEARCH, SKILL_PROBE)
        assert search["success"] is True and SKILL_ID in json.dumps(search), search
        read = wait_model_tool_result(provider, CALL_SKILL_READ, SKILL_PROBE)
        assert read["success"] is True and "Remote fixture skill" in read["content"], read
        assert (runner_data / "agentskills" / SKILL_ID / "SKILL.md").read_text() == SKILL_TEXT
        assert not skill.exists()
        assert (source_a / "SKILL.md").read_text() == "A local skill draft"
        evidence_lines.extend(["target_archive_paths=ok", "target_archive_search_and_read=ok", "host_a_skill_unchanged=ok"])
        base.step("Approved create_skill archived in Runner B and was searchable and readable")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
        report = [
            "Astrion Host A -> Relay -> Runner B file write/edit E2E: PASS",
            *evidence_lines,
        ]
        if evidence is not None:
            evidence.parent.mkdir(parents=True, exist_ok=True)
            evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
        return report
    finally:
        if runner_context is not None:
            try:
                runner_context.__exit__(None, None, None)
            except Exception:
                pass
        if host_process is not None:
            base.stop_process(host_process, process_logs / "host.log", "Host")
        if relay_process is not None:
            base.stop_process(relay_process, relay_log, "Relay")
        if proxy is not None:
            proxy.close()
        provider.shutdown()
        provider.server_close()


def write_report(path: Path | None, lines: list[str]) -> None:
    if path is None:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--evidence", type=Path, default=None)
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-runner-write-", dir=TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        report = run_acceptance(root, evidence=args.evidence)
    except ApprovalNotReached as error:
        keep = True
        red = [
            "Astrion Host A -> Relay -> Runner B file write/edit E2E: RED",
            f"red_stage={error.tool_name}_approval_not_reached",
            f"tool_call_id={error.call_id}",
            "tool_result=" + json.dumps(error.result, ensure_ascii=False),
            "note=Host did not expose a write/edit approval; no product source was modified.",
        ]
        write_report(args.evidence, red)
        print("\n".join(red), file=sys.stderr)
        print(f"\nRED; isolated root kept for inspection: {root}", file=sys.stderr)
        return 1
    except Exception as error:
        keep = True
        write_report(
            args.evidence,
            [
                "Astrion Host A -> Relay -> Runner B file write/edit E2E: FAIL",
                f"error={error!r}",
            ],
        )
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
