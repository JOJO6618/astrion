#!/usr/bin/env python3
"""Real two-Host ``view_image`` E2E over the shared remote-workspace fixture.

The two real Hosts, loopback Relay and synthetic account come from the same
fixture used by ``two_host_knowledge_routing_e2e.py`` (via
``two_host_project_memory_write_e2e.prepare_hosts``).  Host A and Host B both
contain ``assets/same-name.png`` with different valid PNGs.  Host A connects to
Host B and calls the real ``view_image`` tool.  Host B's PNG is deliberately
larger than the 480 KiB shared-media chunk, so the target-side media protocol
must assemble more than one chunk.

Assertions:

* the model received one ``image_url`` whose decoded bytes are byte-identical
  to Host B's PNG (SHA-256 and length), not Host A's;
* the tool result carries a verified remote media reference and the target
  device/workspace/path;
* Host A's same-name PNG is byte-for-byte unchanged;
* the target PNG is byte-for-byte unchanged.

No product source or Git state is modified; only an isolated temporary root and
the optional evidence file are written.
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
import two_host_project_memory_write_e2e as memory_fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
ACCOUNT = "remote-view-image-e2e-owner"
PASSWORD = "remote-view-image-e2e-" + secrets.token_urlsafe(18)
MODEL_KEY = fixture.MODEL_KEY
CUSTOM_MODEL_KEY = "vision-e2e"
LIST = fixture.LIST
CONNECT = fixture.CONNECT
VIEW = "view_image"
IMAGE_PATH = "assets/same-name.png"
CHUNK = 480 * 1024
PROBE = "REMOTE_VIEW_IMAGE_PROBE"
CALL_LIST = "view_image_list"
CALL_CONNECT = "view_image_connect"
CALL_VIEW = "view_image_call"


class MediaProfile:
    """Describes one shared-media variant (image or video) for the same fixture."""

    def __init__(
        self,
        *,
        kind: str,
        tool: str,
        path: str,
        mime: str,
        model_key: str,
        multimodal: str,
        probe: str,
        part_type: str,
        noun: str,
        bytes_label: str,
        write_files,
    ):
        self.kind = kind
        self.tool = tool
        self.path = path
        self.mime = mime
        self.model_key = model_key
        self.multimodal = multimodal
        self.probe = probe
        self.part_type = part_type
        self.noun = noun
        self.bytes_label = bytes_label
        self.write_files = write_files


def png_bytes(width: int, height: int, seed: int) -> bytes:
    """Build a valid RGB PNG with deterministic, poorly compressible pixels."""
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


class MediaModel(BaseHTTPRequestHandler):
    """Deterministic provider that records the media bytes actually sent."""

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
            messages = body.get("messages", [])
            tools = [tool["function"]["name"] for tool in body.get("tools", [])]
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
            media = []
            for message in messages:
                if not isinstance(message.get("content"), list):
                    continue
                for part in message["content"]:
                    part_type = part.get("type")
                    if part_type not in ("image_url", "video_url"):
                        continue
                    assert message.get("role") == "tool" and message.get("tool_call_id") == CALL_VIEW
                    block = part.get(part_type)
                    url = block.get("url", "") if isinstance(block, dict) else ""
                    if not isinstance(url, str) or not url.startswith("data:"):
                        continue
                    header, _, payload = url.partition(",")
                    mime = header.removeprefix("data:").split(";", 1)[0]
                    data = base64.b64decode(payload)
                    media.append(
                        {
                            "type": part_type,
                            "mime": mime,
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
                        "media": media,
                    }
                )
            self._user = user
            self._media = media
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            self.respond(user, results, media)
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception as error:
            self.server.errors.append(repr(error))
            try:
                self.send_error(500, f"{self.server.profile.tool} fixture rejected the request")
            except (BrokenPipeError, ConnectionResetError):
                pass

    def respond(self, user: str, results: dict[str, dict | None], media: list) -> None:
        profile = self.server.profile
        if profile.probe not in user:
            self.answer(f"{profile.tool} fixture observed an unrelated request")
        elif CALL_LIST not in results:
            self.tool(LIST, {"intent": "列出 Host B 工作区"}, CALL_LIST)
        elif CALL_CONNECT not in results:
            self.tool(
                CONNECT,
                {
                    "intent": "连接 Host B 工作区",
                    "target": connect.first_target(results[CALL_LIST]),
                },
                CALL_CONNECT,
            )
        elif CALL_VIEW not in results:
            self.tool(
                profile.tool,
                {"path": profile.path, "intent": "查看 Host B 同名远程媒体"},
                CALL_VIEW,
            )
        elif not media:
            raise AssertionError(
                f"{profile.tool} result was followed by no {profile.part_type}"
            )
        else:
            self.answer(f"{profile.tool} bytes observed")

    def tool(self, name: str, arguments: dict, call_id: str) -> None:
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


class MediaServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, address, profile: MediaProfile):
        super().__init__(address, MediaModel)
        self.profile = profile
        self.lock = threading.Lock()
        self.requests: list[dict] = []
        self.errors: list[str] = []


def write_custom_model(host: dict, endpoint: str, profile: MediaProfile) -> None:
    """Register a catalog model with the requested media capability."""
    deploy = Path(host["env"].get("DEPLOY_CONFIG_DIR", Path(host["env"]["ASTRION_DATA_ROOT"]) / "config"))
    base.write_json(
        deploy / "custom_models.json",
        {
            "models": [
                {
                    "model_name": profile.model_key,
                    "description": f"{profile.tool} fixture model",
                    "visible": True,
                    "url": endpoint.rsplit("/", 2)[0],
                    "apikey": "not-required",
                    "multimodal": profile.multimodal,
                    "thinkmode_status": {
                        "type": "param_toggle",
                        "model_id": MODEL_KEY,
                    },
                }
            ]
        },
    )


def write_image_host_files(hosts: dict[str, dict]) -> tuple[bytes, bytes]:
    a_image = png_bytes(32, 32, 1)
    b_image = png_bytes(800, 800, 2)
    assert len(b_image) > CHUNK, len(b_image)
    for key, data in (("a", a_image), ("b", b_image)):
        path = hosts[key]["workspace"] / IMAGE_PATH
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    return a_image, b_image


def image_profile() -> MediaProfile:
    return MediaProfile(
        kind="image",
        tool=VIEW,
        path=IMAGE_PATH,
        mime="image/png",
        model_key=CUSTOM_MODEL_KEY,
        multimodal="image",
        probe=PROBE,
        part_type="image_url",
        noun="image",
        bytes_label="png",
        write_files=write_image_host_files,
    )


def find_request(provider: MediaServer, predicate) -> dict | None:
    with provider.lock:
        return next((item for item in provider.requests if predicate(item)), None)


def run_acceptance(root: Path, evidence: Path | None = None, profile: MediaProfile | None = None) -> list[str]:
    profile = profile or image_profile()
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
    hosts = memory_fixture.prepare_hosts(root, env)
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )
    a_media, b_media = profile.write_files(hosts)
    a_hash = hashlib.sha256(a_media).hexdigest()
    b_hash = hashlib.sha256(b_media).hexdigest()
    assert a_hash != b_hash

    provider = MediaServer(("127.0.0.1", 0), profile)
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    model_port = provider.server_address[1]
    endpoint = f"http://127.0.0.1:{model_port}/v1/chat/completions"
    for host in hosts.values():
        write_custom_model(host, endpoint, profile)
    base.step(f"Fake model listening on {endpoint}")
    base.step(
        f"Host B {profile.bytes_label.upper()}: {len(b_media)} bytes "
        f"(chunks={(len(b_media)+CHUNK-1)//CHUNK})"
    )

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
                fixed_model=False,
            )
            host_processes[key] = process
            host["direct"] = direct
            host["csrf"] = token
            direct.model_key = profile.model_key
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

        fixture.set_share(hosts["b"], "default", True)
        fixture.wait_directory(
            hosts["a"],
            lambda rows: len(rows) == 1
            and rows[0].get("name") == hosts["b"]["label"]
            and rows[0].get("device") == hosts["b"]["device_id"],
            "Host B opened workspace publication",
        )
        evidence_lines.append("host_b_open_workspace_visible=ok")
        base.step("Host A sees Host B's opened workspace")

        hosts["a"]["direct"].model_key = profile.model_key
        conversation = fixture.create_conversation(hosts["a"])
        fixture.set_category(hosts["a"], conversation, True)
        task = connect.start_probe(hosts["a"], conversation, profile.probe)
        pending = connect.pending_connect_approval(hosts["a"], conversation, timeout=60)
        assert pending.get("approval_type") == "remote_workspace", pending
        assert pending.get("tool_name") == CONNECT, pending
        connect.decide_connect_approval(hosts["a"], pending, "approved")
        state = connect.wait_task(hosts["a"], task, timeout=180)
        assert state.get("status") == "succeeded", state
        base.step(f"Conversation connected and {profile.tool} completed")

        call_request = find_request(provider, lambda item: CALL_VIEW in item["results"])
        assert call_request is not None, provider.requests
        assert profile.tool in call_request["tools"], call_request["tools"]
        result = call_request["results"][CALL_VIEW]
        assert result.get("success") is True, result
        assert result.get("size") == len(b_media), result
        reference = result.get("media_ref")
        assert isinstance(reference, dict), result
        assert reference.get("kind") == profile.kind, reference
        assert reference.get("mime_type") == profile.mime, reference
        source = reference.get("remote_source", {})
        assert source.get("device") == hosts["b"]["name"], reference
        assert source.get("workspace") == hosts["b"]["label"], reference
        assert source.get("path") == profile.path, reference
        evidence_lines.append(f"{profile.tool}_remote_result=ok")

        final = find_request(
            provider,
            lambda item: CALL_VIEW in item["results"] and bool(item["media"]),
        )
        assert final is not None, provider.requests
        assert len(final["media"]) == 1, final["media"]
        media = final["media"][0]
        assert media["type"] == profile.part_type, media
        assert media["mime"] == profile.mime, media
        assert media["length"] == len(b_media), media
        assert media["sha256"] == b_hash, media
        assert media["sha256"] != a_hash, media
        evidence_lines.append(f"model_{profile.kind}_bytes_match_b=ok")

        assert (hosts["a"]["workspace"] / profile.path).read_bytes() == a_media
        assert (hosts["b"]["workspace"] / profile.path).read_bytes() == b_media
        evidence_lines.append(f"host_a_same_name_{profile.kind}_unchanged=ok")
        evidence_lines.append(f"host_b_source_{profile.kind}_unchanged=ok")
        assert not provider.errors, provider.errors
        evidence_lines.append(f"host_b_{profile.bytes_label}_bytes={len(b_media)}")
        evidence_lines.append(f"host_b_{profile.bytes_label}_chunks={(len(b_media)+CHUNK-1)//CHUNK}")
        evidence_lines.append("fake_model_errors=0")

        report = [f"Astrion Remote two-Host {profile.tool} E2E: PASS"] + evidence_lines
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
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-view-image-", dir=TMP_ROOT))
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
