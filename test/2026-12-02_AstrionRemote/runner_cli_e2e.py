"""Exercise the standalone device CLI against a real Relay on loopback HTTPS."""

import json
import os
from contextlib import contextmanager
from pathlib import Path
import secrets
import signal
import sqlite3
import subprocess
import tempfile

from mobile_web_e2e import Client, TlsAuthority, TlsProxy, free_port, locate_binary, wait_for, wait_port


@contextmanager
def running(args, env, directory, log):
    with log.open("wb") as output:
        process = subprocess.Popen(args, cwd=directory, env=env, stdin=subprocess.DEVNULL,
                                   stdout=output, stderr=subprocess.STDOUT)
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


def verify(root: Path) -> None:
    relay = locate_binary("ASTRION_RELAY_BIN", "astrion-relay").resolve()
    device = locate_binary("ASTRION_REMOTE_BIN", "astrion-remote").resolve()
    tls = TlsAuthority(root / "tls")
    port = free_port()
    proxy = TlsProxy(tls, port)
    origin = f"https://localhost:{proxy.port}"
    env = {**os.environ, "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert)}
    relay_data = root / "relay"
    device_data = root / "device"
    project = root / "example-project"
    project.mkdir()

    def cli(*args: str, code: str | None = None):
        command = [device, "--data", device_data, *args]
        output = subprocess.run(command, input=code, text=True, cwd=root, env=env,
                                capture_output=True, check=True, timeout=20)
        return json.loads(output.stdout)

    invite = subprocess.check_output([relay, "bootstrap", relay_data], cwd=root,
                                     env=env, text=True, timeout=10).strip()
    relay_log = root / "relay.log"
    proxy.start()
    try:
        with running([relay, "serve", relay_data, origin, str(port)], env, root, relay_log) as server:
            wait_port(port, server, relay_log)
            user = Client(https=True, port=proxy.port, host=f"localhost:{proxy.port}",
                          origin=origin, server_name="localhost", context=tls.client_context())
            user.request("POST", "/api/account/password", {
                "name": "cli-test", "invite": invite, "password": secrets.token_hex(24),
            })
            code = user.request("POST", "/api/enrollments", {}).json()["code"]
            paired = cli("pair", origin, "CLI test", code=code + "\n")
            listed = user.request("GET", "/api/me").json()["devices"]
            assert len(listed) == 1 and listed[0]["kind"] == "runner"
            assert listed[0]["fingerprint"] == paired["fingerprint"] and not listed[0]["approved"]
            device_id = paired["id"]
            user.request("POST", f"/api/devices/{device_id}/approve", {})
            share = cli("share", "Example", str(project))
            assert cli("status")["workspaces"][0]["id"] == share["id"]
            cli("policy", "on", "off")
            assert cli("status")["policy"] == {"allow_direct": True, "allow_single_full_access": False}
            with running([device, "--data", device_data, "run"], env, root, root / "device.log"):
                wait_for("runner heartbeat", lambda: user.request("GET", "/api/me").json()["devices"][0]["online"])
                with sqlite3.connect((relay_data / "relay.sqlite3").as_uri() + "?mode=ro", uri=True) as db:
                    query = "SELECT share, name FROM shares WHERE device=?"
                    assert db.execute(query, (device_id,)).fetchall() == [(share["id"], "Example")]
                    assert cli("unshare", share["id"])["removed"]
                    wait_for("share withdrawal", lambda: not db.execute(query, (device_id,)).fetchone())
            user.request("POST", f"/api/devices/{device_id}/revoke", {})
            assert not user.request("GET", "/api/me").json()["devices"]
            cli("forget")
            assert cli("status")["device"] is None
    finally:
        proxy.close()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="astrion-runner-cli-") as temporary:
        verify(Path(temporary))
    print("PASS CLI pairing, fingerprint confirmation, online status, share publication and withdrawal, policy, revoke and forget")
