#!/usr/bin/env python3
"""Real isolated Relay + Host A + packaged Runner media/project acceptance.

This is the standalone single-Host Runner counterpart to the two-Host media
checks.  It reuses the loopback Relay/TLS/Host/Runner setup from
``runner_host_shared_read_e2e.py`` and keeps its media/topic helpers local.

The fixture is intentionally small and independent of the two-Host checks:

* one real Host A (``astrion-headless``) is paired on an isolated loopback
  Relay;
* one freshly packaged macOS ``astrion-remote`` Runner is paired and exposes
  two workspaces, A and B;
* both Runner workspaces contain ``assets/same-name.png`` and the same project
  topic name, with different contents; Host A's local workspace also contains
  an A copy as a fallback trap;
* the fake OpenAI-compatible model connects to Runner workspace B, calls the
  real ``view_image`` tool, and then recalls and creates project topics.

Assertions:

* the model request contains one ``image_url`` whose decoded bytes equal
  Runner workspace B's PNG exactly (not A's), and the PNG crosses two 480 KiB
  shared-media chunks;
* ``recall_project_memory`` reads Runner B's topic, not Host A's local topic;
* ``update_project_memory`` creates a new topic in Runner B's data directory,
  and the same-named file is absent from Host A's data directory;
* both Runner source PNGs and Host A's local PNG remain byte-for-byte
  unchanged.

Only temporary fixture files and the optional evidence file are written.  No
product source, Git state, or existing release artifact is touched.
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import secrets
import shutil
import struct
import sys
import tempfile
import threading
import traceback
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_connect_e2e as connect  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402
import runner_host_shared_read_e2e as runner_fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "runner-media-project-e2e-owner"
PASSWORD = "runner-media-project-e2e-" + secrets.token_urlsafe(24)
HOST_NAME = "runner-media-project-host-a"
RUNNER_NAME = "runner-media-project-runner"
LABEL_A = "Runner Media A"
LABEL_B = "Runner Media B"
MODEL_KEY = fixture.MODEL_KEY
LIST = fixture.LIST
CONNECT = fixture.CONNECT
VIEW = "view_image"
RECALL = "recall_project_memory"
UPDATE = "update_project_memory"
IMAGE_PATH = "assets/same-name.png"
CHUNK = 480 * 1024
PROBE = "RUNNER_MEDIA_PROJECT_PROBE"
CALL_LIST = "runner_media_list"
CALL_CONNECT = "runner_media_connect"
CALL_VIEW = "runner_media_view"
CALL_RECALL = "runner_media_recall"
CALL_UPDATE = "runner_media_update"
TOPIC = "shared_runner_topic"
NEW_TOPIC = "runner_created_topic"
A_TOPIC_MARKER = "RUNNER_MEDIA_PROJECT_TOPIC_A_MARKER_3D71"
B_TOPIC_MARKER = "RUNNER_MEDIA_PROJECT_TOPIC_B_MARKER_8C42"
CREATED_MARKER = "RUNNER_MEDIA_PROJECT_CREATED_MARKER_F6A9"
AGENTS_MARKER = "RUNNER_MEDIA_PROJECT_AGENTS_MARKER_1B27"


class MediaProjectModel(BaseHTTPRequestHandler):
    """Deterministic SSE provider that records the exact image bytes sent."""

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
            images = []
            for message in messages:
                if not isinstance(message.get("content"), list):
                    continue
                for part in message["content"]:
                    if part.get("type") != "image_url":
                        continue
                    assert message.get("role") == "tool" and message.get("tool_call_id") == CALL_VIEW
                    url = part.get("image_url", {}).get("url", "")
                    if not isinstance(url, str) or not url.startswith("data:"):
                        continue
                    header, _, payload = url.partition(",")
                    mime = header.removeprefix("data:").split(";", 1)[0]
                    data = base64.b64decode(payload)
                    images.append(
                        {
                            "mime": mime,
                            "data": data,
                            "length": len(data),
                            "sha256": hashlib.sha256(data).hexdigest(),
                        }
                    )
            with self.server.lock:
                self.server.requests.append(
                    {
                        "user": user,
                        "tools": tools,
                        "results": results,
                        "images": images,
                    }
                )
            self._user = user
            self._images = images
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            self.respond(user, results, images)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception as error:
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, "runner media/project fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None], images: list) -> None:
        if PROBE not in user:
            self.answer("runner media/project fixture observed an unrelated request")
        elif CALL_LIST not in results:
            self.tool(LIST, {"intent": "列出 Runner 的两个工作区"}, CALL_LIST)
        elif CALL_CONNECT not in results:
            self.tool(
                CONNECT,
                {
                    "intent": "连接 Runner 工作区 B",
                    "target": target_named(results[CALL_LIST], LABEL_B),
                },
                CALL_CONNECT,
            )
        elif CALL_VIEW not in results:
            self.tool(
                VIEW,
                {"path": IMAGE_PATH, "intent": "查看 Runner B 同名图片"},
                CALL_VIEW,
            )
        elif not images:
            raise AssertionError("view_image result was followed by no image_url")
        elif CALL_RECALL not in results:
            self.tool(
                RECALL,
                {"intent": "读取 Runner B 专题全文", "name": TOPIC},
                CALL_RECALL,
            )
        elif CALL_UPDATE not in results:
            self.tool(
                UPDATE,
                {
                    "intent": "在 Runner B 目录创建专题",
                    "name": NEW_TOPIC,
                    "description": "created by the real Runner media/project acceptance",
                    "content": f"# Runner created topic\n\n{CREATED_MARKER}\n",
                },
                CALL_UPDATE,
            )
        else:
            self.answer("runner media/project sequence observed")

    def answer(self, text: str) -> None:
        connect.answer_chunk(self, {"content": text}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()

    def tool(self, name: str, arguments: dict, call_id: str) -> None:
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


class MediaProjectServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address):
        super().__init__(address, MediaProjectModel)
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.calls: list[dict] = []
        self.errors: list[str] = []


def target_named(result: dict, label: str) -> str:
    assert result.get("success") is True, result
    for device in result.get("devices", []):
        for workspace in device.get("workspaces", []):
            if workspace.get("name") == label:
                target = workspace.get("target")
                assert isinstance(target, str) and len(target) == 32, workspace
                return target
    raise AssertionError(f"workspace {label!r} not found in {result}")


def png_bytes(width: int, height: int, seed: int) -> bytes:
    """Build a valid deterministic RGB PNG for this isolated fixture."""
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # no filter
        for x in range(width):
            value = ((x + 17) * 2654435761 + (y + 31) * 2246822519 + seed) & 0xFFFFFFFF
            raw.extend(((value >> 16) & 0xFF, (value >> 8) & 0xFF, value & 0xFF))
    compressed = zlib.compress(bytes(raw), 0)

    def chunk(kind: bytes, payload: bytes) -> bytes:
        return (
            struct.pack(">I", len(payload))
            + kind
            + payload
            + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", compressed)
        + chunk(b"IEND", b"")
    )


def memory_namespace(workspace: Path) -> str:
    """Mirror the Runner's workspace topic namespace for fixture setup."""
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


def prepare_workspace(path: Path, data: Path, image: bytes, topic_marker: str) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    data.mkdir(parents=True, exist_ok=True)
    data.chmod(0o700)
    (path / "assets").mkdir(parents=True, exist_ok=True)
    (path / IMAGE_PATH).write_bytes(image)
    (path / "AGENTS.md").write_text(
        f"# Runner Media Project Workspace\n\n{AGENTS_MARKER}\n", encoding="utf-8"
    )
    topics = data / "memory" / memory_namespace(path) / "topics"
    topics.mkdir(parents=True, exist_ok=True)
    topic_path = topics / f"{TOPIC}.md"
    topic_path.write_text(
        "---\n"
        f"name: {TOPIC}\n"
        f"description: {topic_marker}\n"
        "---\n\n"
        f"{topic_marker}\n",
        encoding="utf-8",
    )
    return topic_path


def find_request(provider: MediaProjectServer, predicate) -> dict | None:
    with provider.lock:
        return next((item for item in provider.requests if predicate(item)), None)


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
            ROOT
            / "backend-rust"
            / "target"
            / "runner-project-knowledge"
            / "astrion-remote-0.1.0-project-knowledge-media-aarch64-apple-darwin",
        )
    ).resolve()
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary
    assert runner_binary.is_file() and os.access(runner_binary, os.X_OK), runner_binary
    assert relay_binary is not None, "Relay binary not found"
    runner_hash = hashlib.sha256(runner_binary.read_bytes()).hexdigest()
    base.step(f"Host binary: {host_binary}")
    base.step(f"Runner binary: {runner_binary}")
    base.step(f"Runner SHA-256: {runner_hash}")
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
    runner_workspace_a = root / "runner-workspace-a"
    runner_workspace_b = root / "runner-workspace-b"
    a_image = png_bytes(64, 64, 1)
    b_image = png_bytes(512, 512, 2)
    assert len(b_image) > CHUNK, len(b_image)
    assert (len(b_image) + CHUNK - 1) // CHUNK == 2, len(b_image)
    runner_topic_a = prepare_workspace(
        runner_workspace_a, runner_data, a_image, A_TOPIC_MARKER
    )
    runner_topic_b = prepare_workspace(
        runner_workspace_b, runner_data, b_image, B_TOPIC_MARKER
    )
    runner_env = {
        **os.environ,
        "HOME": str(runner_home),
        "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
        "NO_PROXY": "localhost,127.0.0.1,::1",
    }

    host = {
        "label": "Runner Media Project Host A",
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
    host_topic_a = prepare_workspace(
        host["workspace"], host["data"], a_image, A_TOPIC_MARKER
    )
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

    provider = MediaProjectServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    # The provider discovery response does not advertise image input.  Use a
    # custom catalog model with multimodal=image so the Host exposes the real
    # view_image tool schema to the deterministic fake model.
    base.write_json(
        Path(host_env["DEPLOY_CONFIG_DIR"]) / "custom_models.json",
        {
            "models": [
                {
                    "model_name": "runner-media-local",
                    "display_name": "Runner Media Local",
                    "url": f"http://127.0.0.1:{model_port}/v1",
                    "apikey": "fixture-only",
                    "model_id": "runner-media-local",
                    "multimodal": "image",
                    "max_output_tokens": 4096,
                }
            ]
        },
    )
    base.step(f"Fake model listening on {endpoint}")
    base.step(f"Runner B PNG: {len(b_image)} bytes (chunks={(len(b_image)+CHUNK-1)//CHUNK})")

    relay_process = None
    relay_log = process_logs / "relay.log"
    proxy = None
    host_process = None
    runner_context = None
    runner_process = None
    evidence_lines: list[str] = [
        f"runner_packaged_binary={runner_binary.relative_to(ROOT)}",
        f"runner_binary_sha256={runner_hash}",
    ]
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
        shared_a = runner_fixture.runner_cli(
            runner_binary,
            runner_data,
            root,
            runner_env,
            "share",
            LABEL_A,
            str(runner_workspace_a),
        )
        shared_b = runner_fixture.runner_cli(
            runner_binary,
            runner_data,
            root,
            runner_env,
            "share",
            LABEL_B,
            str(runner_workspace_b),
        )
        assert isinstance(shared_a.get("id"), str), shared_a
        assert isinstance(shared_b.get("id"), str), shared_b
        assert shared_a.get("id") != shared_b.get("id"), (shared_a, shared_b)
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
        evidence_lines.append("runner_cli_pair_approve_share_two_workspaces_run=ok")
        base.step("Packaged Runner paired, approved, two workspaces shared and online")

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
            # A fixed CLI model reports "text" capabilities even when the same
            # key exists as an image-capable catalog model.  Leave the legacy
            # fixed model off so the conversation's catalog model is selected.
            fixed_model=False,
        )
        host["direct"] = direct
        host["csrf"] = token
        direct.model_key = "runner-media-local"
        before = direct.request("GET", "/api/remote/device").json()
        assert before.get("device") is None, before
        host_device_id = fixture.base_pair(relay, direct, token, relay_origin, HOST_NAME)
        fixture.wait_for(
            "Host A Relay online",
            lambda: fixture._online(relay, host_device_id),
            timeout=60,
        )
        evidence_lines.append("host_pair_online=ok")
        base.step("Real Host A paired and online")

        rows = fixture.wait_directory(
            host,
            lambda values: {row.get("name") for row in values} == {LABEL_A, LABEL_B}
            and all(row.get("device") == runner_device_id for row in values),
            "Runner two workspace publications",
        )
        assert len(rows) == 2, rows
        evidence_lines.append("host_sees_runner_two_workspaces=ok")
        base.step("Host A sees both Runner workspaces")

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
        base.step("Conversation connected to Runner B and completed media/project sequence")

        record = next(item for item in provider.requests if item["user"] == PROBE)
        for name in (VIEW, RECALL, UPDATE):
            assert name in record["tools"], (name, record["tools"])
        call_ids = [item["call_id"] for item in provider.calls if item["user"] == PROBE]
        assert call_ids == [
            CALL_LIST,
            CALL_CONNECT,
            CALL_VIEW,
            CALL_RECALL,
            CALL_UPDATE,
        ], call_ids

        def result(call_id: str) -> dict:
            return fixture.wait_result(provider, call_id, PROBE)

        view_result = result(CALL_VIEW)
        assert view_result.get("success") is True, view_result
        assert view_result.get("size") == len(b_image), view_result
        reference = view_result.get("media_ref")
        assert isinstance(reference, dict), view_result
        assert reference.get("kind") == "image", reference
        assert reference.get("mime_type") == "image/png", reference
        assert reference.get("remote_source", {}).get("device") == RUNNER_NAME, reference
        assert reference.get("remote_source", {}).get("workspace") == LABEL_B, reference
        assert reference.get("remote_source", {}).get("path") == IMAGE_PATH, reference
        evidence_lines.append("view_image_remote_result=ok")

        final = find_request(
            provider,
            lambda item: CALL_VIEW in item["results"] and bool(item["images"]),
        )
        assert final is not None, provider.requests
        assert len(final["images"]) == 1, final["images"]
        image = final["images"][0]
        assert image["mime"] == "image/png", image
        assert image["length"] == len(b_image), image
        assert image["data"] == b_image, "model image bytes differ from Runner B PNG"
        assert image["sha256"] == hashlib.sha256(b_image).hexdigest(), image
        assert image["sha256"] != hashlib.sha256(a_image).hexdigest(), image
        evidence_lines.append("model_image_bytes_match_runner_b=ok")
        evidence_lines.append(f"runner_b_png_bytes={len(b_image)}")
        evidence_lines.append(f"runner_b_png_chunks={(len(b_image)+CHUNK-1)//CHUNK}")

        recall_result = result(CALL_RECALL)
        assert recall_result.get("success") is True, recall_result
        assert B_TOPIC_MARKER in recall_result.get("content", ""), recall_result
        assert A_TOPIC_MARKER not in json.dumps(recall_result, ensure_ascii=False), recall_result
        recall_path = recall_result.get("path", "")
        assert str(runner_data) in recall_path, recall_result
        assert str(host["data"]) not in recall_path, recall_result
        evidence_lines.append("recall_project_memory_reads_runner_b=ok")

        update_result = result(CALL_UPDATE)
        assert update_result.get("success") is True, update_result
        assert update_result.get("memory_name") == NEW_TOPIC, update_result
        created_path = (
            runner_data
            / "memory"
            / memory_namespace(runner_workspace_b)
            / "topics"
            / f"{NEW_TOPIC}.md"
        )
        assert created_path.is_file(), created_path
        created_text = created_path.read_text(encoding="utf-8")
        assert CREATED_MARKER in created_text, created_text
        assert update_result.get("path", "").endswith(f"/{NEW_TOPIC}.md"), update_result
        assert str(runner_data) in update_result.get("path", ""), update_result
        host_created_path = (
            host["data"]
            / "memory"
            / memory_namespace(host["workspace"])
            / "topics"
            / f"{NEW_TOPIC}.md"
        )
        assert not host_created_path.exists(), host_created_path
        assert host_topic_a.is_file(), host_topic_a
        assert A_TOPIC_MARKER in host_topic_a.read_text(encoding="utf-8")
        evidence_lines.append("update_project_memory_creates_runner_directory_topic=ok")
        evidence_lines.append("host_a_created_topic_absent=ok")
        evidence_lines.append("host_a_existing_topic_unchanged=ok")

        assert (runner_workspace_a / IMAGE_PATH).read_bytes() == a_image
        assert (runner_workspace_b / IMAGE_PATH).read_bytes() == b_image
        assert (host["workspace"] / IMAGE_PATH).read_bytes() == a_image
        assert runner_topic_a.read_text(encoding="utf-8").find(A_TOPIC_MARKER) >= 0
        assert runner_topic_b.read_text(encoding="utf-8").find(B_TOPIC_MARKER) >= 0
        assert runner_process.poll() is None, "Runner exited during the acceptance"
        assert not provider.errors, provider.errors
        evidence_lines.extend(
            [
                "runner_a_source_image_unchanged=ok",
                "runner_b_source_image_unchanged=ok",
                "host_a_same_name_image_unchanged=ok",
                "runner_a_topic_unchanged=ok",
                "runner_b_topic_unchanged=ok",
                "fake_model_errors=0",
            ]
        )

        report = [
            "Astrion standalone Runner + Host A media/project E2E: PASS"
        ] + evidence_lines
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
            base.stop_process(host_process, process_logs / "host.log", "Host A")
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
    root = Path(tempfile.mkdtemp(prefix="astrion-runner-media-project-", dir=TMP_ROOT))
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
