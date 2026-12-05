#!/usr/bin/env python3
"""Real standalone Runner + Host A Git views and manual disconnect.

This is the single-Host Runner counterpart to
``remote_workspace_git_disconnect_e2e.py``.  It uses the real encrypted
standalone Runner protocol and does not start a second Host:

* Host A runs as a production ``astrion-headless`` process on an isolated
  loopback Relay with temporary data, workspace and catalog directories.
* A standalone ``astrion-remote`` Runner is paired, approved and shares a real
  Git repository with branch ``runner-git-branch``.
* Host A's local workspace is a different Git repository and contains a
  same-named ``same-name.txt`` file with an A-only marker.
* A conversation is connected through the real
  ``list_remote_workspaces`` -> ``connect_remote_workspace`` approval flow.
* Host A's ``GET /api/project/git-summary`` and ``git-diff`` must return the
  Runner's branch, files and real numstat totals.  The response must carry the
  binding id from the conversation environment, and must not leak Host A's
  same-name file or marker.
* Disconnecting with the real binding id must remove the binding and make the
  same endpoints read Host A's local repository again.

The fake OpenAI-compatible model is local and only drives the two tool calls
needed to create the binding.  No production account, credential, model
provider, or path outside the temporary fixture root is used.

Run with the freshly built debug binaries::

    ASTRION_HEADLESS_BIN="$PWD/backend-rust/target/debug/astrion-headless" \\
    ASTRION_REMOTE_BIN="$PWD/backend-rust/target/debug/astrion-remote" \\
    ASTRION_RELAY_BIN="$PWD/backend-rust/target/debug/astrion-relay" \\
      python3 -B test/2026-12-02_AstrionRemote/runner_host_git_disconnect_e2e.py \\
        --evidence test/2026-12-02_AstrionRemote/evidence/runner_host_git_disconnect_evidence.txt

The report records the actual SHA-256 of the Host, Runner and Relay binaries
that were executed.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets
import shutil
import sys
import tempfile
import threading
import traceback
from pathlib import Path
from urllib.parse import quote, urlencode

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_git_disconnect_e2e as git_fixture  # noqa: E402
import runner_host_shared_write_e2e as approval_fixture  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402
import runner_host_shared_read_e2e as runner_fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "runner-git-disconnect-e2e-owner"
PASSWORD = "runner-git-disconnect-e2e-" + secrets.token_urlsafe(24)
HOST_NAME = "runner-git-host-a"
RUNNER_NAME = "runner-git-owner"
RUNNER_LABEL = "Runner Git B"
PROBE = git_fixture.GIT_CONNECT_PROBE
CALL_LIST = git_fixture.CALL_GIT_LIST
CALL_CONNECT = git_fixture.CALL_GIT_CONNECT
LIST = fixture.LIST
CONNECT = fixture.CONNECT

A_BRANCH = "host-a-git-branch"
B_BRANCH = "runner-git-branch"
SAME_NAME = "same-name.txt"
A_MARKER = "RUNNER_GIT_A_SAME_MARKER_7C2D"
B_SAME_MARKER = "RUNNER_GIT_B_SAME_MARKER_9A41"
B_ONLY_FILE = "b-only.txt"
B_ONLY_MARKER = "RUNNER_GIT_B_ONLY_MARKER_4F86"
TREE_BRANCH = "remote-tree-task"
TREE_TEXT = "remote worktree only\n"
TREE_RESUME = "REMOTE_WORKTREE_RESUME_PROBE"
TREE_RESUME_LIST = "remote_worktree_resume_list"
TREE_RESUME_CONNECT = "remote_worktree_resume_connect"


class WorktreeModel(git_fixture.GitModel):
    def respond(self, user, results):
        if user == TREE_RESUME:
            self._connect_flow(results, TREE_RESUME_LIST, TREE_RESUME_CONNECT, "worktree restored")
            return
        tools = {
            "TREE_CREATE": ("enter_worktree", {"target": {"action": "create", "branch_name": TREE_BRANCH,
                           "start_ref": "HEAD", "include_uncommitted": True}}),
            "TREE_PAUSE": (CONNECT, {"target": "@disconnect"}),
            "TREE_READ": ("read_file", {"path": SAME_NAME, "type": "read"}),
            "TREE_WRITE": ("write_file", {"file_path": "tree-only.txt", "content": TREE_TEXT}),
            "TREE_EXIT": ("exit_worktree", {}),
            "TREE_ENTER": ("enter_worktree", {"target": {"action": "enter", "branch_name": TREE_BRANCH}}),
            "TREE_OUTSIDE": ("enter_worktree", {"target": {"action": "enter", "branch_name": "outside-share"}}),
            "TREE_RUNNER_PWD": ("run_command", {"command":"pwd","timeout":15}),
            "TREE_RUNNER_WRITE": ("run_command", {"command":"printf 'runner-command-only' > command-only.txt",
                "timeout":15,"modified_files":["command-only.txt"]}),
        }
        if user not in tools:
            super().respond(user, results)
        elif user in results:
            self.answer("worktree operation observed")
        else:
            tool, params = tools[user]
            self.tool_call(tool, {**params, "intent": "验证远程工作树"}, user)


def worktree_probe(host, conversation, provider, message, tool=None):
    task = connect.start_probe(host, conversation, message)
    if tool:
        approval = approval_fixture.wait_tool_approval(host, provider, conversation, message, tool, message, timeout=60)
        assert approval["preview"]["remote_source"]["workspace"] == RUNNER_LABEL, approval
        approval_fixture.decide_approval(host, approval, "approved")
    result = connect.wait_model_result(provider, message, message, timeout=100)
    assert connect.wait_task(host, task, timeout=60)["status"] == "succeeded"
    return result



def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def git(repo: Path, *args: str) -> str:
    result = subprocess_run_git(repo, *args)
    return result


def subprocess_run_git(repo: Path, *args: str) -> str:
    import subprocess

    done = subprocess.run(
        [
            "git",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=nonexistent",
            "-C",
            str(repo),
            *args,
        ],
        env=git_fixture.git_env(),
        capture_output=True,
        text=True,
        timeout=30,
    )
    if done.returncode != 0:
        raise AssertionError(
            f"git {' '.join(args)} failed in {repo}:\n{done.stdout}\n{done.stderr}"
        )
    return done.stdout.strip()


def commit(repo: Path, message: str) -> None:
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", message)


def prepare_host_repo(workspace: Path) -> None:
    git_fixture.init_repo(workspace, A_BRANCH)
    (workspace / SAME_NAME).write_text("host-a-base\n", encoding="utf-8")
    (workspace / "a-only.txt").write_text("host-a-only\n", encoding="utf-8")
    commit(workspace, "host a baseline")
    # Keep a local uncommitted change so the post-disconnect view is visibly
    # Host A's repository, not an empty or remote result.
    (workspace / SAME_NAME).write_text(
        f"host-a-base\n{A_MARKER}\n", encoding="utf-8"
    )


def prepare_runner_repo(workspace: Path) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    git_fixture.init_repo(workspace, B_BRANCH)
    (workspace / SAME_NAME).write_text("runner-b-base\n", encoding="utf-8")
    (workspace / "b-base.txt").write_text(
        "b-one\nb-two\nb-three\n", encoding="utf-8"
    )
    commit(workspace, "runner b baseline")
    (workspace / SAME_NAME).write_text(
        f"runner-b-base\n{B_SAME_MARKER}\n", encoding="utf-8"
    )
    (workspace / B_ONLY_FILE).write_text(
        f"{B_ONLY_MARKER}\nbeta\ngamma\n", encoding="utf-8"
    )
    git(workspace, "add", B_ONLY_FILE)


def environment_path(conversation: str) -> str:
    return (
        "/api/remote/workspaces/default/conversations/"
        + quote(conversation, safe="")
        + "/environment"
    )


def environment_snapshot(host: dict, conversation: str) -> dict:
    return host["direct"].request("GET", environment_path(conversation)).json()


def disconnect_url(conversation: str) -> str:
    return (
        "/api/remote/workspaces/default/conversations/"
        + quote(conversation, safe="")
        + "/disconnect"
    )


def post_disconnect(host: dict, conversation: str, binding_id: str) -> dict:
    return host["direct"].request(
        "POST",
        disconnect_url(conversation),
        {"binding_id": binding_id},
        headers={"X-CSRF-Token": host["csrf"]},
    ).json()


def git_summary(host: dict, conversation: str) -> dict:
    query = urlencode({"conversation_id": conversation})
    return host["direct"].request(
        "GET", f"/api/project/git-summary?{query}"
    ).json()


def git_diff(host: dict, conversation: str) -> dict:
    query = urlencode({"conversation_id": conversation, "context": "3"})
    return host["direct"].request(
        "GET", f"/api/project/git-diff?{query}"
    ).json()


def conversation_messages(host: dict, conversation: str) -> list[dict]:
    data = host["direct"].request(
        "GET",
        f"/api/conversations/{quote(conversation, safe='')}/messages?workspace_id=default",
    ).json()
    assert data.get("success") is True, data
    messages = data.get("data", {}).get("messages")
    assert isinstance(messages, list), data
    return messages


def assert_remote_git(
    payload: dict,
    endpoint: str,
    binding_id: str,
    expected_branch: str,
) -> dict:
    assert payload.get("success") is True, payload
    data = payload.get("data")
    assert isinstance(data, dict), payload
    assert data.get("has_git") is True, (endpoint, data)
    assert data.get("branch") == expected_branch, (endpoint, data)
    remote = data.get("remote")
    assert remote == {
        "id": binding_id,
        "device": RUNNER_NAME,
        "workspace": RUNNER_LABEL,
    }, (endpoint, remote)
    assert data.get("project_name") == f"{RUNNER_NAME} · {RUNNER_LABEL}", data
    return data


def connect_workspace(host: dict, conversation: str, provider, message: str = PROBE, call: str = CALL_CONNECT) -> str:
    fixture.set_category(host, conversation, True)
    task = connect.start_probe(host, conversation, message)
    pending = connect.pending_connect_approval(host, conversation, timeout=60)
    assert pending.get("approval_type") == "remote_workspace", pending
    assert pending.get("tool_name") == CONNECT, pending
    connect.decide_connect_approval(host, pending, "approved")
    connect.wait_task(host, task, timeout=180)
    result = connect.wait_model_result(provider, call, message, timeout=120)
    assert result.get("success") is True, result
    assert result.get("device_name") == RUNNER_NAME, result
    snapshot = environment_snapshot(host, conversation)
    binding = snapshot.get("binding")
    assert isinstance(binding, dict), snapshot
    binding_id = binding.get("id")
    assert isinstance(binding_id, str) and binding_id, binding
    assert binding.get("device") == RUNNER_NAME, binding
    return binding_id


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
    host_hash = sha256(host_binary)
    runner_hash = sha256(runner_binary)
    relay_hash = sha256(relay_binary)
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
    runner_env = {
        **os.environ,
        "HOME": str(runner_home),
        "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }

    host = {
        "label": "Runner Git Host A",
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
    prepare_host_repo(host["workspace"])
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

    provider = git_fixture.GitServer(("127.0.0.1", 0))
    provider.RequestHandlerClass = WorktreeModel
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    relay_process = None
    relay_log = process_logs / "relay.log"
    proxy = None
    host_process = None
    runner_context = None
    runner_process = None
    evidence_lines: list[str] = [
        f"host_binary={host_binary}",
        f"host_binary_sha256={host_hash}",
        f"runner_binary={runner_binary}",
        f"runner_binary_sha256={runner_hash}",
        f"relay_binary={relay_binary}",
        f"relay_binary_sha256={relay_hash}",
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
        runner_process = runner_context.__enter__()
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

        preferences = direct.request(
            "POST", "/api/personalization", {"git_worktree_enabled": True},
            headers={"X-CSRF-Token": token},
        ).json()
        assert preferences.get("success") is True, preferences
        conversation = fixture.create_conversation(host)
        rows = fixture.category_rows(host, conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        binding_id = connect_workspace(host, conversation, provider)
        evidence_lines.append(f"binding_id={binding_id}")
        evidence_lines.append("approved_conversation_binding=ok")
        base.step("Approved conversation binding to Runner Git workspace")

        summary = git_summary(host, conversation)
        summary_data = assert_remote_git(summary, "git-summary", binding_id, B_BRANCH)
        assert summary_data.get("additions") == 4, summary_data
        assert summary_data.get("deletions") == 0, summary_data
        assert summary_data.get("project_path") is None, summary_data
        evidence_lines.append("git_summary.remote=runner_b")
        evidence_lines.append("git_summary.branch=runner-git-branch")
        evidence_lines.append("git_summary.additions=4")
        evidence_lines.append("git_summary.deletions=0")
        base.step("git-summary read Runner B's branch and real totals")

        diff = git_diff(host, conversation)
        diff_data = assert_remote_git(diff, "git-diff", binding_id, B_BRANCH)
        files = diff_data.get("files")
        assert isinstance(files, list), diff_data
        by_path = {item.get("path"): item for item in files if isinstance(item, dict)}
        assert set(by_path) == {SAME_NAME, B_ONLY_FILE}, by_path
        assert (by_path[SAME_NAME]["additions"], by_path[SAME_NAME]["deletions"]) == (
            1,
            0,
        ), by_path[SAME_NAME]
        assert (by_path[B_ONLY_FILE]["additions"], by_path[B_ONLY_FILE]["deletions"]) == (
            3,
            0,
        ), by_path[B_ONLY_FILE]
        encoded_remote_diff = json.dumps(diff, ensure_ascii=False)
        assert B_SAME_MARKER in encoded_remote_diff, diff_data
        assert B_ONLY_MARKER in encoded_remote_diff, diff_data
        assert A_MARKER not in encoded_remote_diff, diff_data
        evidence_lines.append("git_diff.files=same-name.txt:1/0,b-only.txt:3/0")
        evidence_lines.append("git_diff.runner_b_markers=ok")
        evidence_lines.append("git_diff.host_a_same_name_marker_absent=ok")
        base.step("git-diff read Runner B's same-name and B-only files")

        worktree = host["direct"].request(
            "GET", f"/api/git-worktree?workspace_id=default&conversation_id={conversation}",
        ).json()
        assert worktree["data"]["enabled"] and worktree["data"]["remote"], worktree
        assert worktree["data"]["branch"] == B_BRANCH, worktree
        blocked = host["direct"].request(
            "POST", "/api/git-worktree?workspace_id=default",
            {"conversation_id": conversation, "action": "exit"},
            headers={"X-CSRF-Token": host["csrf"]}, expected=(409,),
        ).json()
        assert blocked.get("success") is False and "远程连接" in blocked.get("error", ""), blocked
        evidence_lines.append("remote_conversation_cannot_use_controller_worktree_api=ok")

        outside = root / "outside-runner-share"
        git(runner_workspace, "worktree", "add", "-b", "outside-share", str(outside), "HEAD")
        denied = worktree_probe(host, conversation, provider, "TREE_OUTSIDE", "enter_worktree")
        assert denied["success"] is False and "共享工作区" in denied["error"], denied
        created = worktree_probe(host, conversation, provider, "TREE_CREATE", "enter_worktree")
        assert created["success"] is True and created["state"]["branch"] == TREE_BRANCH, created
        tree = runner_workspace / created["worktree"]
        assert tree.is_dir() and B_SAME_MARKER in (tree / SAME_NAME).read_text()
        assert (tree / B_ONLY_FILE).exists()
        assert_remote_git(git_summary(host, conversation), "git-summary", binding_id, TREE_BRANCH)
        read = worktree_probe(host, conversation, provider, "TREE_READ")
        assert B_SAME_MARKER in read["content"], read
        written = worktree_probe(host, conversation, provider, "TREE_WRITE", "write_file")
        assert written["success"] is True and not written.get("history_error"), written
        assert (tree / "tree-only.txt").read_text() == TREE_TEXT
        assert not (host["workspace"] / "tree-only.txt").exists()
        assert not (runner_workspace / "tree-only.txt").exists()
        target_diff = next((runner_workspace / ".astrion" / "modify_history").rglob("*.diff"))
        local_diff = (host["workspace"] / target_diff.relative_to(runner_workspace))
        assert target_diff.read_bytes() == local_diff.read_bytes()
        assert str((tree / "tree-only.txt").relative_to(runner_workspace)) in target_diff.read_text()
        # The product Git diff follows Git's tracked/staged view. Stage via the fixture.
        git(tree, "add", "tree-only.txt")
        tree_diff = git_diff(host, conversation)
        assert "tree-only.txt" in json.dumps(tree_diff), tree_diff
        exited = worktree_probe(host, conversation, provider, "TREE_EXIT", "exit_worktree")
        assert exited["success"] is True and exited["state"]["branch"] == B_BRANCH, exited
        assert_remote_git(git_summary(host, conversation), "git-summary", binding_id, B_BRANCH)
        entered = worktree_probe(host, conversation, provider, "TREE_ENTER", "enter_worktree")
        assert entered["success"] is True and entered["worktree"] == created["worktree"], entered
        assert (tree / "tree-only.txt").read_text() == TREE_TEXT
        paused = worktree_probe(host, conversation, provider, "TREE_PAUSE")
        assert paused.get("previous_resources") == "paused", paused
        assert environment_snapshot(host, conversation) == {"binding": None}
        assert connect_workspace(host, conversation, provider, TREE_RESUME, TREE_RESUME_CONNECT) == binding_id
        resumed = connect.wait_model_result(provider, TREE_RESUME_CONNECT, TREE_RESUME, timeout=15)
        assert resumed.get("connection_state") == "resumed" and resumed.get("worktree") == created["worktree"], resumed
        assert_remote_git(git_summary(host, conversation), "git-summary", binding_id, TREE_BRANCH)
        evidence_lines.extend(["remote_worktree_outside_share_rejected=ok", "remote_worktree_create_carry_enter_exit=ok",
                               "remote_worktree_file_edit_git_and_originals=ok", "remote_worktree_pause_and_resume=ok"])

        worktree_view = host["direct"].request(
            "GET", f"/api/git-worktree?workspace_id=default&conversation_id={conversation}",
        ).json()["data"]
        assert worktree_view["directory"] == created["worktree"], worktree_view
        assert any(item["branch"] == TREE_BRANCH and item["current"] for item in worktree_view["worktrees"])
        assert all(item["branch"] != "outside-share" for item in worktree_view["worktrees"])
        for action, target, branch in (("exit", None, B_BRANCH),
                ("enter", {"action": "enter", "branch_name": TREE_BRANCH}, TREE_BRANCH)):
            changed = host["direct"].request(
                "POST", "/api/git-worktree?workspace_id=default",
                {"conversation_id": conversation, "action": action, "target": target, "remote_binding_id": binding_id},
                headers={"X-CSRF-Token": host["csrf"]},
            ).json()
            assert changed["success"] is True and changed["state"]["branch"] == branch, changed
            assert_remote_git(git_summary(host, conversation), "git-summary", binding_id, branch)
        evidence_lines.append("remote_worktree_manual_list_enter_exit=ok")
        category = host["direct"].request(
            "POST", f"/api/tool-settings?workspace_id=default&conversation_id={conversation}",
            {"category":"terminal_command","enabled":True}, headers={"X-CSRF-Token":host["csrf"]},
        ).json()
        assert category["success"] is True, category
        cwd = worktree_probe(host, conversation, provider, "TREE_RUNNER_PWD")
        assert cwd["success"] and str(tree) in cwd["output"], cwd
        command = worktree_probe(host, conversation, provider, "TREE_RUNNER_WRITE", "run_command")
        assert command["success"] and not command.get("versioning_error"), command
        assert (tree / "command-only.txt").read_text() == "runner-command-only"
        assert not (host["workspace"] / "command-only.txt").exists()
        new_patches = [patch for patch in (runner_workspace / ".astrion/modify_history").rglob("*.diff") if "command-only.txt" in patch.read_text()]
        assert len(new_patches) == 1, new_patches
        assert new_patches[0].read_bytes() == (host["workspace"] / new_patches[0].relative_to(runner_workspace)).read_bytes()
        evidence_lines.append("remote_runner_command_worktree_cwd_and_archive=ok")

        disconnected = post_disconnect(host, conversation, binding_id)
        assert disconnected.get("success") is True, disconnected
        after = environment_snapshot(host, conversation)
        assert after == {"binding": None}, after
        evidence_lines.append("manual_disconnect.status=200")
        evidence_lines.append("manual_disconnect.binding=null")

        messages = conversation_messages(host, conversation)
        notices = [
            message
            for message in messages
            if message.get("role") == "user"
            and (
                (message.get("metadata") or {}).get("message_source")
                == "remote_workspace_disconnect"
                or "断开远程工作区" in str(message.get("content", ""))
            )
        ]
        assert notices, messages
        evidence_lines.append("manual_disconnect.history_role=user")
        base.step("Manual disconnect appended a role=user history notice")

        local_summary = git_summary(host, conversation)
        assert local_summary.get("success") is True, local_summary
        local_data = local_summary.get("data")
        assert isinstance(local_data, dict), local_summary
        assert local_data.get("has_git") is True, local_data
        assert local_data.get("branch") == A_BRANCH, local_data
        assert "remote" not in local_data, local_data
        assert local_data.get("additions") == 1, local_data
        assert local_data.get("deletions") == 0, local_data
        local_diff = git_diff(host, conversation)
        assert local_diff.get("success") is True, local_diff
        local_diff_data = local_diff.get("data", {})
        local_files = local_diff_data.get("files")
        assert isinstance(local_files, list), local_diff
        local_paths = {item.get("path") for item in local_files if isinstance(item, dict)}
        assert local_paths == {SAME_NAME}, local_paths
        encoded_local_diff = json.dumps(local_diff, ensure_ascii=False)
        assert A_MARKER in encoded_local_diff, local_diff_data
        assert B_SAME_MARKER not in encoded_local_diff, local_diff_data
        assert B_ONLY_MARKER not in encoded_local_diff, local_diff_data
        evidence_lines.append("host_a_git_recovered.branch=host-a-git-branch")
        evidence_lines.append("host_a_git_recovered.same_name_marker=ok")
        evidence_lines.append("host_a_git_recovered.runner_markers_absent=ok")
        evidence_lines.append("host_a_git_recovered.remote_absent=ok")
        base.step("Host A Git views returned to its local same-name repository")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
        report = [
            "Astrion standalone Runner + Host A Git/manual-disconnect E2E: PASS",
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


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--evidence", type=Path, default=None)
    args = parser.parse_args()
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-runner-git-", dir=TMP_ROOT))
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
