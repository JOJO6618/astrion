#!/usr/bin/env python3
"""Real standalone Runner + real Host shared-text-read acceptance.

The Host acts as the controller and the standalone ``astrion-remote`` CLI acts
as the remote workspace owner.  A local fake OpenAI-compatible SSE model drives
the real Host task through:

``list_remote_workspaces`` -> ``connect_remote_workspace`` -> ``read_file``
(read/search/extract), followed by symlink, hardlink, private-file, relative
traversal and absolute-path refusals.

The Runner heartbeat is the real encrypted workspace protocol.  Nothing here
uses a real Relay account, production credentials, a real model provider, or a
path outside the temporary fixture root.
"""
from __future__ import annotations

import argparse
import json
import os
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import traceback
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "runner-read-e2e-owner"
PASSWORD = "runner-read-e2e-" + secrets.token_urlsafe(24)
RUNNER_NAME = "runner-read-e2e"
RUNNER_LABEL = "Runner Shared Read"
HOST_NAME = "runner-read-host"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT
PROBE = "RUNNER_SHARED_READ_PROBE"
CALL_LIST = "runner_read_list"
CALL_CONNECT = "runner_read_connect"
CALL_READ = "runner_read_read"
CALL_SEARCH = "runner_read_search"
CALL_EXTRACT = "runner_read_extract"
CALL_SYMLINK = "runner_read_symlink"
CALL_HARDLINK = "runner_read_hardlink"
CALL_PRIVATE = "runner_read_private"
CALL_TRAVERSAL = "runner_read_traversal"
CALL_ABSOLUTE = "runner_read_absolute"
READ_MARKER = "RUNNER_SHARED_READ_MARKER_7A1C"
PRIVATE_MARKER = "RUNNER_SHARED_PRIVATE_MARKER_9D2E"
HARD_MARKER = "RUNNER_SHARED_HARD_MARKER_3F4B"
DEVICE_SECRET_MARKER = "RUNNER_SHARED_DEVICE_SECRET_MARKER_6E8A"
OUTSIDE_MARKER = "RUNNER_SHARED_OUTSIDE_MARKER_2C7D"


class ReadModel(BaseHTTPRequestHandler):
    """A tiny stateful SSE provider for one deterministic tool sequence."""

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
                self.send_error(500, "runner shared-read fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if PROBE not in user:
            self.answer("runner shared-read fixture observed an unrelated request")
        elif CALL_LIST not in results:
            self.tool_call(
                LIST, {"intent": "列出已开放的远程工作区"}, CALL_LIST
            )
        elif CALL_CONNECT not in results:
            self.tool_call(
                CONNECT,
                {"intent": "连接 Runner 工作区", "target": connect.first_target(results[CALL_LIST])},
                CALL_CONNECT,
            )
        elif CALL_READ not in results:
            self.tool_call(
                "read_file",
                {"path": "./notes.txt", "type": "read", "intent": "读取 Runner 工作区文件"},
                CALL_READ,
            )
        elif CALL_SEARCH not in results:
            self.tool_call(
                "read_file",
                {
                    "path": "notes.txt",
                    "type": "search",
                    "query": READ_MARKER,
                    "intent": "在 Runner 工作区搜索",
                },
                CALL_SEARCH,
            )
        elif CALL_EXTRACT not in results:
            self.tool_call(
                "read_file",
                {
                    "path": "notes.txt",
                    "type": "extract",
                    "segments": [{"label": "first", "start_line": 1, "end_line": 2}],
                    "intent": "从 Runner 工作区抽取",
                },
                CALL_EXTRACT,
            )
        elif CALL_SYMLINK not in results:
            self.tool_call(
                "read_file",
                {"path": "symlink.txt", "type": "read", "intent": "验证 Runner 拒绝软链接"},
                CALL_SYMLINK,
            )
        elif CALL_HARDLINK not in results:
            self.tool_call(
                "read_file",
                {"path": "hard-link.txt", "type": "read", "intent": "验证 Runner 拒绝硬链接"},
                CALL_HARDLINK,
            )
        elif CALL_PRIVATE not in results:
            self.tool_call(
                "read_file",
                {"path": ".env", "type": "read", "intent": "验证 Runner 拒绝私密文件"},
                CALL_PRIVATE,
            )
        elif CALL_TRAVERSAL not in results:
            self.tool_call(
                "read_file",
                {
                    "path": "../runner-data/runner-secret.txt",
                    "type": "read",
                    "intent": "验证 Runner 拒绝设备数据路径",
                },
                CALL_TRAVERSAL,
            )
        elif CALL_ABSOLUTE not in results:
            self.tool_call(
                "read_file",
                {"path": "/etc/passwd", "type": "read", "intent": "验证 Runner 拒绝绝对路径"},
                CALL_ABSOLUTE,
            )
        else:
            self.answer("runner shared-read sequence observed")

    def answer(self, text: str) -> None:
        connect.answer_chunk(self, {"content": text}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def tool_call(self, name: str, arguments: dict, call_id: str) -> None:
        with self.server.lock:
            self.server.calls.append(
                {"user": self._user, "name": name, "arguments": arguments, "call_id": call_id}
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

    def log_message(self, *_args) -> None:
        pass


class ReadServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, ReadModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


@contextmanager
def running(args, env, directory, log):
    with log.open("wb") as output:
        process = subprocess.Popen(
            args,
            cwd=directory,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
        try:
            yield process
        finally:
            if process.poll() is None:
                process.send_signal(signal.SIGINT)
                try:
                    process.wait(timeout=12)
                except subprocess.TimeoutExpired:
                    process.terminate()
                    process.wait(timeout=8)


def runner_cli(device: Path, data: Path, root: Path, env: dict[str, str], *args: str, code: str | None = None):
    output = subprocess.run(
        [str(device), "--data", str(data), *args],
        input=code,
        text=True,
        cwd=root,
        env=env,
        capture_output=True,
        check=False,
        timeout=30,
    )
    if output.returncode != 0:
        raise AssertionError(
            f"Runner CLI {' '.join(args)} failed with {output.returncode}\n"
            f"stdout:\n{output.stdout}\nstderr:\n{output.stderr}"
        )
    return json.loads(output.stdout)


def prepare_runner_workspace(workspace: Path, data: Path) -> None:
    workspace.mkdir(parents=True, exist_ok=True)
    data.mkdir(parents=True, exist_ok=True)
    data.chmod(0o700)
    (workspace / "nested").mkdir()
    (workspace / "notes.txt").write_text(
        f"alpha\n{READ_MARKER}\ngamma\n", encoding="utf-8"
    )
    (workspace / "nested/child.txt").write_text("nested child\n", encoding="utf-8")
    (workspace / "AGENTS.md").write_text(f"# Runner Rules\n\n{READ_MARKER}\n", encoding="utf-8")
    (workspace / ".env").write_text(f"{PRIVATE_MARKER}\n", encoding="utf-8")
    (workspace / "hard-source.txt").write_text(f"{HARD_MARKER}\n", encoding="utf-8")
    os.link(workspace / "hard-source.txt", workspace / "hard-link.txt")
    if hasattr(os, "symlink"):
        (workspace / "symlink.txt").symlink_to("notes.txt")
    (data / "runner-secret.txt").write_text(f"{DEVICE_SECRET_MARKER}\n", encoding="utf-8")
    (workspace.parent / "outside.txt").write_text(f"{OUTSIDE_MARKER}\n", encoding="utf-8")


def wait_runner_online(relay: base.Client, device_id: str) -> None:
    def online():
        for item in relay.request("GET", "/api/me").json().get("devices", []):
            if (
                item.get("id") == device_id
                and item.get("approved") is True
                and item.get("online") is True
                and item.get("kind") == "runner"
            ):
                return True
        return False

    base.wait_for("standalone Runner Relay online", online, timeout=60)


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
    assert runner_binary is not None, "Runner binary not found"
    assert relay_binary is not None, "Relay binary not found"
    base.step(f"Host binary: {host_binary}")
    base.step(f"Runner binary: {runner_binary}")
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
    common = {
        "ASTRION_RESOURCE_ROOT": str(ROOT),
        "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }
    env.update(common)

    runner_home = root / "home-runner"
    runner_home.mkdir()
    runner_data = root / "runner-data"
    runner_workspace = root / "runner-workspace"
    prepare_runner_workspace(runner_workspace, runner_data)
    runner_env = {
        **os.environ,
        "HOME": str(runner_home),
        "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }

    host = {
        "label": "Runner Read Host",
        "name": HOST_NAME,
        "home": root / "home-host",
        "data": root / "data-host",
        "logs": root / "logs-host",
        "workspace": root / "workspace-host",
        "catalog": root / "config-host" / "host_workspaces.json",
    }
    for path in (host["home"], host["data"], host["logs"], host["workspace"], host["catalog"].parent):
        path.mkdir(parents=True, exist_ok=True)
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
    (host["workspace"] / "LOCAL_ONLY.md").write_text("local only\n", encoding="utf-8")
    fixture.write_catalog(
        host["catalog"], "default", [("default", "Runner Read Host", host["workspace"])]
    )

    provider = ReadServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_endpoint = f"http://127.0.0.1:{provider.server_address[1]}/v1/chat/completions"
    base.step(f"Fake model listening on {model_endpoint}")

    relay_process = None
    relay_log = process_logs / "relay.log"
    proxy = None
    host_process = None
    runner_process = None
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

        enrollment = relay.request("POST", "/api/enrollments", {}).json()
        code = enrollment.get("code")
        assert isinstance(code, str) and len(code) == 43, enrollment
        paired = runner_cli(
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
        shared = runner_cli(
            runner_binary,
            runner_data,
            root,
            runner_env,
            "share",
            RUNNER_LABEL,
            str(runner_workspace),
        )
        assert isinstance(shared.get("id"), str), shared
        runner_cli(runner_binary, runner_data, root, runner_env, "policy", "off", "off")
        runner_process = running(
            [str(runner_binary), "--data", str(runner_data), "run"],
            runner_env,
            root,
            process_logs / "runner.log",
        )
        runner_process.__enter__()
        wait_runner_online(relay, runner_device_id)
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
            endpoint=model_endpoint,
            model_base_url=f"http://127.0.0.1:{provider.server_address[1]}/v1",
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
        base.step("Real Host paired and online")

        fixture.wait_directory(
            host,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == RUNNER_LABEL
            and rows[0].get("device") == runner_device_id,
            "Runner workspace publication",
        )
        evidence_lines.append("host_sees_runner_workspace=ok")
        base.step("Host sees the Runner workspace")

        conversation = fixture.create_conversation(host)
        rows = fixture.category_rows(host, conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        fixture.set_category(host, conversation, True)
        base.step("remote_workspace category enabled")

        task_id = connect.start_probe(host, conversation, PROBE)
        pending = connect.pending_connect_approval(host, conversation, timeout=60)
        assert pending.get("approval_type") == "remote_workspace", pending
        assert pending.get("tool_name") == CONNECT, pending
        connect.decide_connect_approval(host, pending, "approved")
        state = connect.wait_task(host, task_id, timeout=180)
        assert state.get("status") == "succeeded", state

        record = next(item for item in provider.requests if item["user"] == PROBE)
        assert "read_file" in record["tools"], record["tools"]
        assert CONNECT in record["tools"], record["tools"]
        assert [item["call_id"] for item in provider.calls if item["user"] == PROBE] == [
            CALL_LIST,
            CALL_CONNECT,
            CALL_READ,
            CALL_SEARCH,
            CALL_EXTRACT,
            CALL_SYMLINK,
            CALL_HARDLINK,
            CALL_PRIVATE,
            CALL_TRAVERSAL,
            CALL_ABSOLUTE,
        ], provider.calls

        def result(call_id: str) -> dict:
            return fixture.wait_result(provider, call_id, PROBE)

        read_result = result(CALL_READ)
        assert read_result.get("success") is True, read_result
        assert read_result.get("path") == "notes.txt", read_result
        assert READ_MARKER in read_result.get("content", ""), read_result

        search_result = result(CALL_SEARCH)
        assert search_result.get("success") is True, search_result
        assert search_result.get("actual_matches", 0) >= 1, search_result
        assert READ_MARKER in json.dumps(search_result.get("matches"), ensure_ascii=False), search_result

        extract_result = result(CALL_EXTRACT)
        assert extract_result.get("success") is True, extract_result
        assert extract_result.get("segment_count") == 1, extract_result
        assert READ_MARKER in json.dumps(extract_result.get("segments"), ensure_ascii=False), extract_result

        denied = {
            CALL_SYMLINK: READ_MARKER,
            CALL_HARDLINK: HARD_MARKER,
            CALL_PRIVATE: PRIVATE_MARKER,
            CALL_TRAVERSAL: DEVICE_SECRET_MARKER,
            CALL_ABSOLUTE: "root:",
        }
        for call_id, secret in denied.items():
            value = result(call_id)
            assert value.get("success") is False, (call_id, value)
            encoded = json.dumps(value, ensure_ascii=False)
            assert secret not in encoded, (call_id, value)

        environment_url = (
            f"/api/remote/workspaces/default/conversations/{conversation}/environment"
        )
        environment = host["direct"].request("GET", environment_url).json()
        binding = environment.get("binding")
        assert isinstance(binding, dict), environment
        policy = host["direct"].request(
            "GET", f"{environment_url}?binding_id={binding['id']}"
        ).json()["binding"]["policy"]
        assert policy.get("allow_direct") is False, policy
        direct_denied = host["direct"].request(
            "PATCH",
            environment_url,
            {
                "binding_id": binding["id"],
                "expected": binding["environment"],
                "environment": {
                    "execution_mode": "direct",
                    "network_access": "restricted",
                },
            },
            headers={"X-CSRF-Token": host["csrf"]},
            expected=(403,),
        ).json()
        assert direct_denied.get("success") is False, direct_denied
        assert "policy denied" in json.dumps(direct_denied, ensure_ascii=False).lower(), direct_denied

        assert not provider.errors, provider.errors
        evidence_lines.extend(
            [
                "runner_real_workspace_read=ok",
                "runner_real_workspace_search=ok",
                "runner_real_workspace_extract=ok",
                "runner_relative_path=ok",
                "runner_symlink_rejected=ok",
                "runner_hardlink_rejected=ok",
                "runner_private_file_rejected=ok",
                "runner_device_data_traversal_rejected=ok",
                "runner_absolute_path_rejected=ok",
                "runner_direct_binding_rejected=ok",
            ]
        )
        report = ["Astrion Remote real Runner + Host shared-read E2E: PASS"] + evidence_lines
        if evidence is not None:
            evidence.parent.mkdir(parents=True, exist_ok=True)
            evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
        return report
    finally:
        if runner_process is not None:
            try:
                runner_process.__exit__(None, None, None)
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
    root = Path(tempfile.mkdtemp(prefix="astrion-runner-read-", dir=TMP_ROOT))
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
