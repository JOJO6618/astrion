#!/usr/bin/env python3
"""Exercise the bound-remote-workspace environment API on two real Hosts.

This test reuses the isolated loopback Relay/TLS/Host fixture from
``remote_workspace_connect_e2e.py``.  A local fake OpenAI-compatible model is
used only to create and later disconnect the conversation binding through the
real ``list_remote_workspaces`` / ``connect_remote_workspace`` tools and the
real tool-approval HTTP route.  The environment API itself is called with the
authenticated Host A browser session.

Checks, all against two production ``astrion-headless`` Hosts:

* ``GET  .../environment`` returns the new ``binding.id`` and default
  ``{sandbox, restricted}`` environment;
* ``GET  .../environment?binding_id=<id>`` returns the target's current policy;
* ``PATCH`` saves a network setting (``restricted`` -> ``full``);
* ``PATCH`` requesting ``execution_mode=direct`` is rejected with 403 while the
  target policy forbids direct execution;
* a stale ``expected`` environment and a stale ``binding_id`` are rejected with
  409;
* Host A's own conversation metadata (execution/network/permission settings)
  and device policy are unchanged;
* after ``connect_remote_workspace @disconnect``, ``GET`` reports
  ``{"binding": null}``.

Evidence is written as two separate files because the fixture has two distinct
actors: the fake model (tool calls/approvals) and the two real Hosts (HTTP API
status and payloads).  Nothing here uses a real Relay account, production
credentials, a real model provider, or any path outside the temporary fixture
root.

Run with the freshly built debug Host and debug Relay::

    ASTRION_RELAY_BIN="$PWD/backend-rust/target/debug/astrion-relay" \
      python3 -B test/2026-12-02_AstrionRemote/remote_workspace_environment_e2e.py \
      --evidence-dir test/2026-12-02_AstrionRemote/evidence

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
import remote_workspace_connect_e2e as connect  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
PASSWORD = "remote-env-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "remote-env-e2e-owner"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT
DISCONNECT = connect.DISCONNECT

ENV_CONNECT_PROBE = "REMOTE_ENV_CONNECT_PROBE"
ENV_DISCONNECT_PROBE = "REMOTE_ENV_DISCONNECT_PROBE"
CALL_ENV_LIST = "env_connect_list"
CALL_ENV_CONNECT = "env_connect"
CALL_ENV_DISCONNECT = "env_disconnect"


class EnvModel(BaseHTTPRequestHandler):
    """A tiny stateful SSE provider used only to create/disconnect a binding."""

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
        except Exception as error:  # record rather than hanging the Host task
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, "remote environment fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None]) -> None:
        if ENV_CONNECT_PROBE in user:
            if results.get(CALL_ENV_CONNECT) is not None:
                self.answer("environment binding created")
            elif results.get(CALL_ENV_LIST) is not None:
                self.tool_call(
                    CONNECT,
                    {
                        "intent": "连接列表中的远程工作区以读取环境设置",
                        "target": connect.first_target(results[CALL_ENV_LIST]),
                    },
                    CALL_ENV_CONNECT,
                )
            else:
                self.tool_call(
                    LIST,
                    {"intent": "列出已开放的远程工作区"},
                    CALL_ENV_LIST,
                )
        elif ENV_DISCONNECT_PROBE in user:
            if results.get(CALL_ENV_DISCONNECT) is not None:
                self.answer("environment binding disconnected")
            else:
                self.tool_call(
                    CONNECT,
                    {"intent": "断开远程工作区绑定", "target": DISCONNECT},
                    CALL_ENV_DISCONNECT,
                )
        else:
            self.answer("environment fixture observed an unrelated request")

    def answer(self, text: str) -> None:
        connect.answer_chunk(self, {"content": text}, "stop")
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


class EnvServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, EnvModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def environment_path(conversation: str) -> str:
    return (
        "/api/remote/workspaces/default/conversations/"
        + quote(conversation, safe="")
        + "/environment"
    )


def conversation_metadata(host: dict, conversation: str) -> dict:
    data = host["direct"].request(
        "GET",
        f"/api/conversations/{quote(conversation, safe='')}?workspace_id=default",
    ).json()
    assert data.get("success") is True, data
    metadata = data["data"].get("metadata")
    assert isinstance(metadata, dict), data
    return metadata


def source_configuration(host: dict, conversation: str) -> dict:
    metadata = conversation_metadata(host, conversation)
    return {
        "conversation.execution_mode": metadata.get("execution_mode"),
        "conversation.network_permission": metadata.get("network_permission"),
        "conversation.permission_mode": metadata.get("permission_mode"),
        "device.policy": host["direct"].request("GET", "/api/remote/device").json().get(
            "policy"
        ),
    }


def environment_snapshot(host: dict, conversation: str, binding_id: str | None = None) -> dict:
    path = environment_path(conversation)
    if binding_id is not None:
        path += "?" + urlencode({"binding_id": binding_id})
    result = host["direct"].request("GET", path).json()
    assert isinstance(result, dict), result
    return result


def patch_environment(
    host: dict,
    conversation: str,
    body: dict,
    *,
    expected: tuple[int, ...] = (200,),
) -> dict:
    result = host["direct"].request(
        "PATCH",
        environment_path(conversation),
        body,
        headers={"X-CSRF-Token": host["csrf"]},
        expected=expected,
    ).json()
    assert isinstance(result, dict), result
    return result


def assert_environment(
    binding: dict,
    *,
    execution_mode: str,
    network_access: str,
) -> None:
    environment = binding.get("environment")
    assert environment == {
        "execution_mode": execution_mode,
        "network_access": network_access,
    }, binding


def run_acceptance(root: Path, evidence_dir: Path | None = None) -> list[str]:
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
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )

    provider = EnvServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    host_processes: dict[str, subprocess.Popen] = {}
    relay_process = None
    proxy = None
    fake_model_evidence: list[str] = []
    host_evidence: list[str] = []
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
        profile = relay.request("GET", "/api/me").json()
        assert profile.get("name") == ACCOUNT and profile.get("admin") is True, profile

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
        fixture.set_share(b, "default", True)
        fixture.wait_directory(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == connect.LABEL_B
            and rows[0].get("device") == b["device_id"],
            "Host B workspace publication",
        )
        host_evidence.extend(
            [
                "host_count=2",
                f"host_a={connect.HOST_A_NAME}",
                f"host_b={connect.HOST_B_NAME}",
                "hosts_paired=ok",
                "host_b_workspace_shared=ok",
            ]
        )
        base.step("Two real Hosts paired and Host B's workspace is open")

        conversation = fixture.create_conversation(a)
        rows = fixture.category_rows(a, conversation)
        assert rows["remote_workspace"]["enabled"] is False, rows["remote_workspace"]
        fixture.set_category(a, conversation, True)

        connect_task = connect.start_probe(a, conversation, ENV_CONNECT_PROBE)
        pending = connect.pending_connect_approval(a, conversation)
        assert pending.get("approval_type") == "remote_workspace", pending
        assert pending.get("tool_name") == CONNECT, pending
        connect.decide_connect_approval(a, pending, "approved")
        connect.wait_task(a, connect_task)
        connect_result = connect.wait_model_result(
            provider, CALL_ENV_CONNECT, ENV_CONNECT_PROBE
        )
        assert connect_result.get("success") is True, connect_result
        assert connect_result.get("device_name") == connect.HOST_B_NAME, connect_result
        assert connect_result.get("workspace_name") == connect.LABEL_B, connect_result
        fake_model_evidence.extend(
            [
                "actor=fake_model",
                f"connect_probe={ENV_CONNECT_PROBE}",
                "connect_tool_sequence=list_remote_workspaces,connect_remote_workspace",
                "connect_approval_type=remote_workspace",
                "connect_approval_decision=approved",
                "connect_result.success=true",
                f"connect_result.device_name={connect.HOST_B_NAME}",
                f"connect_result.workspace_name={connect.LABEL_B}",
            ]
        )
        base.step("Fake model created the remote binding with user approval")

        path = environment_path(conversation)
        snapshot = environment_snapshot(a, conversation)
        binding = snapshot.get("binding")
        assert isinstance(binding, dict), snapshot
        binding_id = binding.get("id")
        assert isinstance(binding_id, str) and binding_id, binding
        assert binding.get("device") == connect.HOST_B_NAME, binding
        assert binding.get("workspace") == connect.LABEL_B, binding
        assert_environment(binding, execution_mode="sandbox", network_access="restricted")
        assert binding.get("policy") is None, binding
        host_evidence.append("GET.environment.binding_id=present")
        host_evidence.append("GET.environment.default=sandbox,restricted")
        base.step("GET environment returned the new binding and default environment")

        policy_snapshot = environment_snapshot(a, conversation, binding_id)
        policy_binding = policy_snapshot.get("binding")
        assert isinstance(policy_binding, dict), policy_snapshot
        assert policy_binding.get("id") == binding_id, policy_snapshot
        policy = policy_binding.get("policy")
        assert isinstance(policy, dict), policy_snapshot
        assert policy.get("allow_direct") is False, policy
        assert policy.get("allow_single_full_access") is False, policy
        host_evidence.append("GET.environment.policy.allow_direct=false")
        host_evidence.append("GET.environment.policy.allow_single_full_access=false")
        base.step("GET with binding_id returned the target policy")

        before_source = source_configuration(a, conversation)
        host_evidence.append("source_a.before=" + json.dumps(before_source, ensure_ascii=False))

        saved = patch_environment(
            a,
            conversation,
            {
                "binding_id": binding_id,
                "expected": {"execution_mode": "sandbox", "network_access": "restricted"},
                "environment": {"execution_mode": "sandbox", "network_access": "full"},
            },
        )
        saved_binding = saved.get("binding")
        assert isinstance(saved_binding, dict), saved
        assert saved_binding.get("id") == binding_id, saved
        assert_environment(saved_binding, execution_mode="sandbox", network_access="full")
        assert saved_binding.get("policy") == policy, saved
        persisted = environment_snapshot(a, conversation)
        assert isinstance(persisted.get("binding"), dict), persisted
        assert_environment(
            persisted["binding"], execution_mode="sandbox", network_access="full"
        )
        persisted_policy = environment_snapshot(a, conversation, binding_id)
        assert isinstance(persisted_policy.get("binding"), dict), persisted_policy
        assert_environment(
            persisted_policy["binding"],
            execution_mode="sandbox",
            network_access="full",
        )
        assert persisted_policy["binding"].get("policy") == policy, persisted_policy
        host_evidence.append("PATCH.environment.network_access=full.status=200")
        host_evidence.append("GET.environment.after_patch=sandbox,full")
        host_evidence.append("GET.environment.after_patch.with_binding_id=sandbox,full")
        base.step("PATCH saved the network setting and GET returned it")

        direct = patch_environment(
            a,
            conversation,
            {
                "binding_id": binding_id,
                "expected": {"execution_mode": "sandbox", "network_access": "full"},
                "environment": {"execution_mode": "direct", "network_access": "full"},
            },
            expected=(403,),
        )
        assert direct.get("success") is False, direct
        host_evidence.append("PATCH.environment.execution_mode=direct.status=403")
        base.step("PATCH direct was rejected with 403 by the target policy")

        stale_expected = patch_environment(
            a,
            conversation,
            {
                "binding_id": binding_id,
                "expected": {"execution_mode": "sandbox", "network_access": "restricted"},
                "environment": {"execution_mode": "sandbox", "network_access": "restricted"},
            },
            expected=(409,),
        )
        assert stale_expected.get("success") is False, stale_expected
        host_evidence.append("PATCH.environment.stale_expected.status=409")
        base.step("PATCH with a stale expected environment was rejected with 409")

        stale_binding = patch_environment(
            a,
            conversation,
            {
                "binding_id": secrets.token_hex(16),
                "expected": {"execution_mode": "sandbox", "network_access": "full"},
                "environment": {"execution_mode": "sandbox", "network_access": "full"},
            },
            expected=(409,),
        )
        assert stale_binding.get("success") is False, stale_binding
        host_evidence.append("PATCH.environment.stale_binding.status=409")
        base.step("PATCH with a stale binding_id was rejected with 409")

        # None of the three rejected patches may have mutated the saved value.
        after_rejections = environment_snapshot(a, conversation)
        assert isinstance(after_rejections.get("binding"), dict), after_rejections
        assert_environment(
            after_rejections["binding"], execution_mode="sandbox", network_access="full"
        )
        host_evidence.append("GET.environment.after_rejected_patches=sandbox,full")

        after_source = source_configuration(a, conversation)
        assert after_source == before_source, (before_source, after_source)
        host_evidence.append("source_a.after=" + json.dumps(after_source, ensure_ascii=False))
        host_evidence.append("source_a.local_configuration_unchanged=ok")
        base.step("Host A's local conversation metadata and device policy are unchanged")

        disconnect_task = connect.start_probe(a, conversation, ENV_DISCONNECT_PROBE)
        connect.wait_task(a, disconnect_task)
        disconnect_result = connect.wait_model_result(
            provider, CALL_ENV_DISCONNECT, ENV_DISCONNECT_PROBE
        )
        assert disconnect_result.get("success") is True, disconnect_result
        assert disconnect_result.get("disconnected") is True, disconnect_result
        fake_model_evidence.extend(
            [
                f"disconnect_probe={ENV_DISCONNECT_PROBE}",
                "disconnect_tool_sequence=connect_remote_workspace",
                "disconnect_result.success=true",
                "disconnect_result.disconnected=true",
            ]
        )

        after_disconnect = environment_snapshot(a, conversation)
        assert after_disconnect == {"binding": None}, after_disconnect
        after_disconnect_stale = environment_snapshot(a, conversation, binding_id)
        assert after_disconnect_stale == {"binding": None}, after_disconnect_stale
        host_evidence.append("GET.environment.after_disconnect.binding=null")
        base.step("GET after disconnect returned binding=null")

        assert not provider.errors, provider.errors
        fake_model_evidence.append("fake_model_errors=0")
        host_evidence.append("provider_errors=0")
        report = [
            "Astrion Remote bound environment E2E: PASS",
            "--- fake model evidence ---",
            *fake_model_evidence,
            "--- two real Hosts evidence ---",
            *host_evidence,
        ]
        if evidence_dir is not None:
            evidence_dir.mkdir(parents=True, exist_ok=True)
            (evidence_dir / "remote_workspace_environment_fake_model.txt").write_text(
                "\n".join(["Astrion Remote environment fake-model evidence: PASS", *fake_model_evidence])
                + "\n",
                encoding="utf-8",
            )
            (evidence_dir / "remote_workspace_environment_real_hosts.txt").write_text(
                "\n".join(["Astrion Remote environment two-real-Host evidence: PASS", *host_evidence])
                + "\n",
                encoding="utf-8",
            )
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
        "--evidence-dir",
        type=Path,
        default=None,
        help="write separate fake-model and real-Host evidence files here",
    )
    args = parser.parse_args()
    if "ASTRION_RELAY_BIN" not in os.environ:
        debug_relay = ROOT / "backend-rust" / "target" / "debug" / "astrion-relay"
        if debug_relay.is_file():
            os.environ["ASTRION_RELAY_BIN"] = str(debug_relay)
    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-env-", dir=TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        report = run_acceptance(root, evidence_dir=args.evidence_dir)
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
