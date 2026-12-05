#!/usr/bin/env python3
"""Read-only Git views and manual disconnect against two real debug Hosts.

The fixture is intentionally narrow and does not change product code:

* Host A and Host B are separate production ``astrion-headless`` processes on
  one machine, using an isolated Relay, temporary TLS authority, temporary data
  roots and temporary workspaces.
* Host B exposes a Git repository with branch ``host-b-branch`` and known
  uncommitted changes.  Host A has a different repository/branch.
* A binding is created through the real ``list_remote_workspaces`` /
  ``connect_remote_workspace`` tools and the real approval API.
* ``GET /api/project/git-summary`` and ``git-diff`` on A must read Host B's
  branch, files and real numstat totals, not Host A's local repository.
* A second Host B workspace is a subdirectory of a larger Git repository.
  Its Git views must not disclose the enclosing repository.
* A stale ``binding_id`` POSTed to the manual-disconnect endpoint must be
  rejected with 409 and leave the binding intact.  The correct id must remove
  the binding, append a ``role=user`` disconnect history item, and make A's
  Git views local again.

Run with the freshly built debug binaries::

    ASTRION_HEADLESS_BIN="$PWD/backend-rust/target/debug/astrion-headless" \
    ASTRION_RELAY_BIN="$PWD/backend-rust/target/debug/astrion-relay" \
      python3 -B test/2026-12-02_AstrionRemote/remote_workspace_git_disconnect_e2e.py

No production Relay, real account, real model provider, or external device is
used.  Test files live only under the temporary fixture root.
"""
from __future__ import annotations

import argparse
import json
import os
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import traceback
from http.server import ThreadingHTTPServer
from pathlib import Path
from urllib.parse import quote, urlencode

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402
import remote_workspace_connect_e2e as connect  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
PASSWORD = "remote-git-disconnect-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "remote-git-disconnect-e2e-owner"
LIST = fixture.LIST
CONNECT = fixture.CONNECT
HOST_B_NAME = connect.HOST_B_NAME
LABEL_B = connect.LABEL_B
LABEL_B_SUBDIR = "Remote Git Subdir"

GIT_CONNECT_PROBE = "REMOTE_GIT_CONNECT_PROBE_7A1"
SUBDIR_CONNECT_PROBE = "REMOTE_GIT_SUBDIR_PROBE_9C3"
CALL_GIT_LIST = "git_connect_list"
CALL_GIT_CONNECT = "git_connect"
CALL_SUBDIR_LIST = "git_subdir_list"
CALL_SUBDIR_CONNECT = "git_subdir_connect"

A_BRANCH = "host-a-branch"
B_BRANCH = "host-b-branch"
PARENT_BRANCH = "parent-secret-branch"
A_FILE = "a-base.txt"
B_BASE_FILE = "b-base.txt"
B_ONLY_FILE = "b-only.txt"
PARENT_SECRET_FILE = "parent-secret.txt"
SUBDIR_FILE = "inside.txt"
PARENT_MARKER = "REMOTE_GIT_PARENT_SECRET_MARKER_4E7A"
A_MARKER = "REMOTE_GIT_A_MARKER_1B2C"
B_MARKER = "REMOTE_GIT_B_MARKER_8D9F"


class GitModel(connect.ConnectModel):
    """Minimal SSE model: list -> connect -> answer for two fresh probes."""

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if GIT_CONNECT_PROBE in user:
            self._connect_flow(
                results,
                CALL_GIT_LIST,
                CALL_GIT_CONNECT,
                "git binding created",
            )
        elif SUBDIR_CONNECT_PROBE in user:
            self._connect_flow(
                results,
                CALL_SUBDIR_LIST,
                CALL_SUBDIR_CONNECT,
                "subdir binding created",
            )
        else:
            super().respond(user, results)

    def _connect_flow(
        self,
        results: dict[str, dict | None],
        list_call: str,
        connect_call: str,
        done: str,
    ) -> None:
        if results.get(connect_call) is not None:
            self.answer(done)
        elif results.get(list_call) is not None:
            self.tool_call(
                CONNECT,
                {
                    "intent": "连接列表中的远程工作区以读取 Git 状态",
                    "target": connect.first_target(results[list_call]),
                },
                connect_call,
            )
        else:
            self.tool_call(
                LIST,
                {"intent": "列出已开放的远程工作区"},
                list_call,
            )


class GitServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, GitModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def git_env() -> dict[str, str]:
    env = {
        key: value
        for key, value in os.environ.items()
        if not key.upper().startswith("GIT_")
    }
    env.update(
        {
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "Remote Git Fixture",
            "GIT_AUTHOR_EMAIL": "fixture@local.invalid",
            "GIT_COMMITTER_NAME": "Remote Git Fixture",
            "GIT_COMMITTER_EMAIL": "fixture@local.invalid",
            "GIT_TERMINAL_PROMPT": "0",
        }
    )
    return env


def git(repo: Path, *args: str) -> str:
    result = subprocess.run(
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
        env=git_env(),
        capture_output=True,
        text=True,
        timeout=30,
    )
    if result.returncode != 0:
        raise AssertionError(
            f"git {' '.join(args)} failed in {repo}:\n{result.stdout}\n{result.stderr}"
        )
    return result.stdout.strip()


def commit(repo: Path, message: str) -> None:
    git(repo, "add", "-A")
    git(repo, "commit", "-qm", message)


def init_repo(repo: Path, branch: str) -> None:
    git(repo, "init", "-q", "-b", branch)


def prepare_git_workspaces(root: Path, hosts: dict[str, dict]) -> Path:
    """Turn the fixture workspaces into deterministic Git repositories."""
    a_ws = hosts["a"]["workspace"]
    b_ws = hosts["b"]["workspace"]

    init_repo(a_ws, A_BRANCH)
    (a_ws / A_FILE).write_text("a-one\na-two\na-three\n", encoding="utf-8")
    (a_ws / "a-marker.txt").write_text(f"{A_MARKER}\n", encoding="utf-8")
    commit(a_ws, "host-a baseline")
    (a_ws / A_FILE).write_text(
        "a-one\na-two\na-three\na-four\na-five\n", encoding="utf-8"
    )

    init_repo(b_ws, B_BRANCH)
    (b_ws / B_BASE_FILE).write_text("b-one\nb-two\nb-three\n", encoding="utf-8")
    (b_ws / "b-marker.txt").write_text(f"{B_MARKER}\n", encoding="utf-8")
    commit(b_ws, "host-b baseline")
    # 1 addition / 1 deletion in the tracked file.
    (b_ws / B_BASE_FILE).write_text("b-one\nB-TWO\nb-three\n", encoding="utf-8")
    # 4 additions, staged so `git diff HEAD` (the product path) includes it.
    (b_ws / B_ONLY_FILE).write_text(
        "alpha\nbeta\ngamma\ndelta\n", encoding="utf-8"
    )
    git(b_ws, "add", B_ONLY_FILE)

    parent = root / "parent-repo"
    shared = parent / "shared-subdir"
    shared.mkdir(parents=True, exist_ok=True)
    init_repo(parent, PARENT_BRANCH)
    (parent / PARENT_SECRET_FILE).write_text(
        f"{PARENT_MARKER}\nparent-line-2\nparent-line-3\n", encoding="utf-8"
    )
    (shared / SUBDIR_FILE).write_text("inside-line-1\ninside-line-2\n", encoding="utf-8")
    commit(parent, "parent baseline")
    # If the remote view accidentally discovers the parent repository, this
    # uncommitted parent-only change would leak into the subdirectory view.
    (parent / PARENT_SECRET_FILE).write_text(
        f"{PARENT_MARKER}\nparent-line-2\nparent-line-3\nPARENT-UNCOMMITTED-LEAK\n",
        encoding="utf-8",
    )

    # Host B has one normal repository and one shared subdirectory of a larger
    # repository.  Only one is shared at a time in this test.
    fixture.write_catalog(
        hosts["b"]["catalog"],
        "default",
        [
            ("default", LABEL_B, b_ws),
            ("subdir", LABEL_B_SUBDIR, shared),
        ],
    )
    return shared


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


def post_disconnect(
    host: dict,
    conversation: str,
    binding_id: str,
    *,
    expected: tuple[int, ...] = (200,),
) -> dict:
    return host["direct"].request(
        "POST",
        disconnect_url(conversation),
        {"binding_id": binding_id},
        headers={"X-CSRF-Token": host["csrf"]},
        expected=expected,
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
        "device": HOST_B_NAME,
        "workspace": LABEL_B,
    }, (endpoint, remote)
    assert data.get("project_name") == f"{HOST_B_NAME} · {LABEL_B}", data
    return data


def connect_workspace(
    a: dict,
    conversation: str,
    probe: str,
    call_list: str,
    call_connect: str,
    provider: GitServer,
) -> str:
    fixture.set_category(a, conversation, True)
    task = connect.start_probe(a, conversation, probe)
    pending = connect.pending_connect_approval(a, conversation)
    assert pending.get("approval_type") == "remote_workspace", pending
    assert pending.get("tool_name") == CONNECT, pending
    connect.decide_connect_approval(a, pending, "approved")
    connect.wait_task(a, task)
    result = connect.wait_model_result(provider, call_connect, probe)
    assert result.get("success") is True, result
    assert result.get("device_name") == HOST_B_NAME, result
    snapshot = environment_snapshot(a, conversation)
    binding = snapshot.get("binding")
    assert isinstance(binding, dict), snapshot
    binding_id = binding.get("id")
    assert isinstance(binding_id, str) and binding_id, binding
    assert binding.get("device") == HOST_B_NAME, binding
    assert not provider.errors, provider.errors
    return binding_id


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
    hosts = connect.prepare_hosts(root, env)
    prepare_git_workspaces(root, hosts)
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )

    provider = GitServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    host_processes: dict[str, subprocess.Popen] = {}
    relay_process = None
    proxy = None
    evidence_lines: list[str] = []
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
        a = hosts["a"]
        b = hosts["b"]
        assert fixture.share_status(b, "default")["enabled"] is False
        assert fixture.share_status(b, "subdir")["enabled"] is False
        fixture.set_share(b, "default", True)
        fixture.wait_directory(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B
            and rows[0].get("device") == b["device_id"],
            "Host B normal Git workspace publication",
        )
        evidence_lines.append("two_hosts_isolated_and_paired=ok")

        conversation = fixture.create_conversation(a)
        rows = fixture.category_rows(a, conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        binding_id = connect_workspace(
            a,
            conversation,
            GIT_CONNECT_PROBE,
            CALL_GIT_LIST,
            CALL_GIT_CONNECT,
            provider,
        )
        evidence_lines.append("approved_conversation_binding=ok")
        base.step("Approved conversation binding to Host B normal Git workspace")

        summary = git_summary(a, conversation)
        summary_data = assert_remote_git(
            summary, "git-summary", binding_id, B_BRANCH
        )
        assert summary_data.get("additions") == 5, summary_data
        assert summary_data.get("deletions") == 1, summary_data
        assert summary_data.get("project_path") is None, summary_data
        evidence_lines.append("git_summary.remote=device_b,workspace_b")
        evidence_lines.append("git_summary.branch=host-b-branch")
        evidence_lines.append("git_summary.additions=5")
        evidence_lines.append("git_summary.deletions=1")
        base.step("git-summary read Host B's branch and real totals")

        diff = git_diff(a, conversation)
        diff_data = assert_remote_git(diff, "git-diff", binding_id, B_BRANCH)
        files = diff_data.get("files")
        assert isinstance(files, list), diff_data
        by_path = {item.get("path"): item for item in files if isinstance(item, dict)}
        assert set(by_path) == {B_BASE_FILE, B_ONLY_FILE}, by_path
        assert (by_path[B_BASE_FILE]["additions"], by_path[B_BASE_FILE]["deletions"]) == (
            1,
            1,
        ), by_path[B_BASE_FILE]
        assert (by_path[B_ONLY_FILE]["additions"], by_path[B_ONLY_FILE]["deletions"]) == (
            4,
            0,
        ), by_path[B_ONLY_FILE]
        assert A_FILE not in by_path, by_path
        evidence_lines.append("git_diff.files=b-base.txt:1/1,b-only.txt:4/0")
        evidence_lines.append("git_diff.host_a_files_absent=ok")
        base.step("git-diff read Host B's files and exact line counts")

        stale = secrets.token_hex(16)
        stale_result = post_disconnect(
            a, conversation, stale, expected=(409,)
        )
        assert stale_result.get("success") is False, stale_result
        still_bound = environment_snapshot(a, conversation)
        assert still_bound.get("binding", {}).get("id") == binding_id, still_bound
        still_remote = git_summary(a, conversation)
        assert_remote_git(still_remote, "git-summary-after-stale", binding_id, B_BRANCH)
        evidence_lines.append("stale_binding_disconnect.status=409")
        evidence_lines.append("stale_binding_disconnect.binding_intact=ok")
        base.step("Stale binding_id was rejected with 409 and did not mutate the binding")

        disconnected = post_disconnect(a, conversation, binding_id)
        assert disconnected.get("success") is True, disconnected
        after = environment_snapshot(a, conversation)
        assert after == {"binding": None}, after
        evidence_lines.append("manual_disconnect.status=200")
        evidence_lines.append("manual_disconnect.binding=null")

        messages = conversation_messages(a, conversation)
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

        local_summary = git_summary(a, conversation)
        assert local_summary.get("success") is True, local_summary
        local_data = local_summary.get("data")
        assert isinstance(local_data, dict), local_summary
        assert local_data.get("has_git") is True, local_data
        assert local_data.get("branch") == A_BRANCH, local_data
        assert "remote" not in local_data, local_data
        assert local_data.get("additions") == 2, local_data
        assert local_data.get("deletions") == 0, local_data
        local_diff = git_diff(a, conversation)
        assert local_diff.get("success") is True, local_diff
        local_files = local_diff.get("data", {}).get("files")
        assert isinstance(local_files, list), local_diff
        local_paths = {item.get("path") for item in local_files if isinstance(item, dict)}
        assert local_paths == {A_FILE}, local_paths
        evidence_lines.append("host_a_git_recovered.branch=host-a-branch")
        evidence_lines.append("host_a_git_recovered.remote_absent=ok")
        base.step("Host A Git views returned to the local host-a-branch")

        # Second phase: share a subdirectory of a larger Git repository.
        fixture.set_share(b, "default", False)
        fixture.set_share(b, "subdir", True)
        fixture.wait_directory(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == LABEL_B_SUBDIR
            and rows[0].get("device") == b["device_id"],
            "Host B subdirectory publication",
        )
        subdir_conversation = fixture.create_conversation(a)
        subdir_binding = connect_workspace(
            a,
            subdir_conversation,
            SUBDIR_CONNECT_PROBE,
            CALL_SUBDIR_LIST,
            CALL_SUBDIR_CONNECT,
            provider,
        )
        subdir_summary = git_summary(a, subdir_conversation)
        assert subdir_summary.get("success") is True, subdir_summary
        subdir_data = subdir_summary.get("data")
        assert isinstance(subdir_data, dict), subdir_summary
        assert subdir_data.get("has_git") is False, subdir_data
        assert subdir_data.get("files", []) == [], subdir_data
        subdir_remote = subdir_data.get("remote")
        assert subdir_remote == {
            "id": subdir_binding,
            "device": HOST_B_NAME,
            "workspace": LABEL_B_SUBDIR,
        }, subdir_remote
        subdir_diff = git_diff(a, subdir_conversation)
        assert subdir_diff.get("success") is True, subdir_diff
        subdir_diff_data = subdir_diff.get("data")
        assert isinstance(subdir_diff_data, dict), subdir_diff
        assert subdir_diff_data.get("has_git") is False, subdir_diff_data
        assert subdir_diff_data.get("files", []) == [], subdir_diff_data
        encoded = json.dumps(
            {"summary": subdir_summary, "diff": subdir_diff}, ensure_ascii=False
        )
        for forbidden in (PARENT_BRANCH, PARENT_SECRET_FILE, PARENT_MARKER, "parent-repo"):
            assert forbidden not in encoded, (forbidden, subdir_summary, subdir_diff)
        evidence_lines.append("subdir_git.has_git=false")
        evidence_lines.append("subdir_git.parent_branch_and_file_absent=ok")
        base.step("Shared subdirectory did not disclose the enclosing Git repository")

        assert not provider.errors, provider.errors
        evidence_lines.append("fake_model_errors=0")
        report = ["Astrion Remote Git/manual-disconnect E2E: PASS", *evidence_lines]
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
    if "ASTRION_RELAY_BIN" not in os.environ:
        debug_relay = ROOT / "backend-rust" / "target" / "debug" / "astrion-relay"
        if debug_relay.is_file():
            os.environ["ASTRION_RELAY_BIN"] = str(debug_relay)
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-git-disconnect-", dir=TMP_ROOT))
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
