"""Run a native client test against a disposable HTTPS Relay + HTTPS Rust Host."""
import argparse
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "test/2026-12-02_AstrionRemote"))
import mobile_web_e2e as fixture  # noqa: E402


class Model(fixture.FixtureModel):
    """Flush real SSE chunks with a gap, so a polling test can observe partial text."""
    def answer(self, text):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for part in ("Mobile ", "web fixture reply: ", "the task survived ", "the disconnected client."):
            item = {"index": 0, "delta": {"content": part},
                    "finish_reason": "stop" if part.endswith(".") else None}
            self.wfile.write(("data: " + json.dumps({"choices": [item]}) + "\n\n").encode())
            self.wfile.flush()
            if not part.endswith("."):
                time.sleep(0.55)
        self.wfile.write(b"data: [DONE]\n\n")


def large_conversation(data: Path, workspace: str) -> None:
    folder = data / "conversations/default"
    folder.mkdir(parents=True, exist_ok=True)
    cid = "conv_20261227_034500_731"
    with closing(sqlite3.connect(folder / "conversations.sqlite3")) as db, db:
        db.executescript((ROOT / "backend-rust/src/conversation_db/schema.sql").read_text())
        db.execute("INSERT INTO conversations VALUES(?,?,?,?)", (
            cid, json.dumps({"id": cid, "title": "Mobile long conversation"}), 1, 0))
        for scope, key, value in [("root", "id", cid), ("root", "metadata", {}),
                                  ("metadata", "project_path", workspace)]:
            db.execute("INSERT INTO fields VALUES(?,?,?,?)", (cid, scope, key, json.dumps(value)))
        row = {"message_id": "msg_big", "role": "user", "content": "验证分块" * 1_450_000 + "END"}
        db.execute("INSERT INTO messages VALUES(?,?,?,?,?)",
                   (cid, 0, row["message_id"], row["role"], json.dumps(row, ensure_ascii=False)))


def run(root: Path, test: Path, flutter: bool) -> None:
    host = fixture.locate_binary("ASTRION_HEADLESS_BIN", "astrion-headless")
    relay = fixture.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    sdk = Path(shutil.which("flutter")).resolve().parents[1]
    dart = sdk / "bin/cache/dart-sdk/bin/dart"
    project = ROOT / "mobile"
    env = fixture.fixture_environment(root)
    tls = fixture.TlsAuthority(root / "tls")
    env.update(ASTRION_REMOTE_CA_FILE=str(tls.ca_cert), ASTRION_RESOURCE_ROOT=str(
                   Path(os.environ.get("ASTRION_TEST_STATIC", ROOT / "static")).resolve().parent),
               NO_PROXY="localhost,127.0.0.1,::1", ASTRION_DESKTOP_STOP_STDIN="1")
    data = Path(env["DATA_DIR"])
    data.mkdir(exist_ok=True)
    Path(env["LOGS_DIR"]).mkdir(exist_ok=True)
    fixture.write_json(data / "personalization.json", {"auto_generate_title": False})
    if test == HERE / "relay.dart":
        large_conversation(data, env["HOST_PROJECT_PATH"])
    relay_data = root / "relay"
    password = fixture.PASSWORD
    invite = subprocess.run([relay, "bootstrap", relay_data], cwd=root, env=env,
                            check=True, capture_output=True, text=True).stdout.strip().splitlines()[-1]
    subprocess.run([host, "host-password", "--data-dir", data, "--password", password],
                   cwd=root, env=env, check=True, capture_output=True)
    with ExitStack() as cleanup:
        model = fixture.FixtureModelServer(("127.0.0.1", 0), Model)
        model.hold_reply("unused-gate", fixture.MODEL_REPLY)
        model.phone_disconnected.set()
        threading.Thread(target=model.serve_forever, daemon=True).start()
        cleanup.callback(model.server_close)
        cleanup.callback(model.shutdown)
        endpoint = f"http://127.0.0.1:{model.server_port}/v1"
        fixture.write_json(Path(env["DEPLOY_CONFIG_DIR"]) / "custom_models.json", {
            "models": [{"model_name": fixture.MODEL_KEY, "model_id": "test-model", "multimodal": "image",
                        "url": endpoint, "apikey": "isolated-fixture-only"}]
        })

        def start(name, port, cmd):
            log = root / f"{name}.log"
            with log.open("wb") as file:
                process = subprocess.Popen(cmd, stdin=subprocess.PIPE, env=env, cwd=root,
                                           stdout=file, stderr=subprocess.STDOUT)
            def stop():
                if process.poll() is None and name == 'relay':
                    process.terminate()
                fixture.stop_process(process, log, name)
            cleanup.callback(stop)
            fixture.wait_port(port, process, log)
            if name == "host":
                def ready():
                    if process.poll() is not None:
                        raise AssertionError(fixture.tail(log))
                    return "server listening on" in fixture.tail(log)
                fixture.wait_for("host ready", ready, timeout=30)

        def proxy_for(port):
            proxy = fixture.TlsProxy(tls, port)
            proxy.start()
            cleanup.callback(proxy.close)
            return f"https://localhost:{proxy.port}"

        relay_port = fixture.free_port()
        origin = proxy_for(relay_port)
        start("relay", relay_port, [relay, "serve", relay_data, origin, str(relay_port)])
        host_port = fixture.free_port()
        direct = proxy_for(host_port)
        env["ASTRION_ALLOWED_ORIGINS"] = direct
        static = Path(os.environ.get("ASTRION_TEST_STATIC", ROOT / "static")).resolve()
        start("host", host_port, [
            host, "--web", "--port", str(host_port), "--bind", "127.0.0.1",
            "--workspace", env["HOST_PROJECT_PATH"], "--static-root", static,
            "--data-dir", data, "--endpoint", endpoint + "/chat/completions",
            "--model", fixture.MODEL_KEY,
        ])
        test_env = dict(os.environ, MOBILE_TEST_RELAY=origin, MOBILE_TEST_HOST=direct,
                        MOBILE_TEST_CA=str(tls.ca_cert), MOBILE_TEST_INVITE=invite,
                        MOBILE_TEST_PASSWORD=password, NO_PROXY="localhost,127.0.0.1,::1")
        run_test = (["flutter", "test", "--no-pub", "--timeout", "5m", str(test)]
                    if flutter else [dart, "--packages=.dart_tool/package_config.json", test])
        subprocess.run(run_test, env=test_env, cwd=project, check=True, timeout=360)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("test", type=Path, nargs="?", default=HERE / "relay.dart")
    parser.add_argument("--flutter", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="mobile-remote-") as sandbox:
        run(Path(sandbox).resolve(), args.test.resolve(), args.flutter)
