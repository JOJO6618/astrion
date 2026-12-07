#!/usr/bin/env python3
"""Run the two-Host remote-workspace model checks against an external Relay.

This adapter intentionally does **not** start a Relay or read production
credentials.  It reuses the real fake-model/Host phase from
``remote_workspace_tool_e2e.py`` while replacing the local Relay bootstrap with:

* a fresh normal account registered with a one-time invite from stdin/file;
* two temporary Hosts paired under that new account;
* the existing same-conversation model probes;
* official Relay API cleanup (``POST /api/devices/{id}/revoke`` and logout).

The target Relay must be HTTPS.  For an isolated pre-release Relay with a
private CA, pass ``--ca-file``; the same file is also handed to both Hosts via
``ASTRION_REMOTE_CA_FILE``.  The invite is never printed or written to evidence.

Example::

    printf '%s\n' "$INVITE" | python3 -B \
      test/2026-12-02_AstrionRemote/remote_workspace_relay_adapter.py \
      --relay https://relay.pre-release.example \
      --ca-file /private/tmp/pre-release-ca.pem \
      --invite-stdin

or::

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_relay_adapter.py \
      --relay https://relay.pre-release.example \
      --ca-file /private/tmp/pre-release-ca.pem \
      --invite-file /private/tmp/invite.txt \
      --evidence test/2026-12-02_AstrionRemote/evidence/remote-external-{run_id}.txt

The adapter creates a random temporary account name, Host names and workspace
labels containing the run ID.  It stops Host B for real during the same
conversation, waits up to 75 seconds for the Relay to report it offline, and
checks the offline device still has no target.  On exit it revokes only devices
whose names carry this run's prefix through the official API, then logs out.
The temporary account itself is not deleted because the Relay has no
account-deletion API.
"""
from __future__ import annotations

import argparse
import getpass
import http.client
import json
import os
import re
import secrets
import shutil
import ssl
import stat
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402

TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"
INVITE_RE = re.compile(r"(?<![A-Za-z0-9_-])([A-Za-z0-9_-]{43})(?![A-Za-z0-9_-])")
RUN_ID_RE = re.compile(r"[a-z0-9][a-z0-9-]{0,39}")


class RelayClient:
    """Small HTTPS client for an arbitrary Relay origin.

    ``mobile_web_e2e.Client`` is deliberately pinned to 127.0.0.1 for the
    loopback fixture, so it cannot be used for a pre-release Relay hostname.
    """

    def __init__(self, origin: str, ca_file: Path | None):
        parts = urlsplit(origin)
        if parts.scheme != "https":
            raise ValueError("--relay must use https://")
        if not parts.hostname:
            raise ValueError("--relay is missing a hostname")
        if parts.username or parts.password:
            raise ValueError("--relay must not contain user information")
        if parts.path not in ("", "/") or parts.query or parts.fragment:
            raise ValueError("--relay must be an origin without a path/query/fragment")
        try:
            port = parts.port or 443
        except ValueError as error:
            raise ValueError("--relay has an invalid port") from error
        self.host = parts.hostname
        self.port = port
        self.origin = f"https://{parts.netloc}"
        self.host_header = parts.netloc
        self.context = ssl.create_default_context(cafile=str(ca_file) if ca_file else None)
        self.jar = base.CookieJar()

    def request(
        self,
        method: str,
        path: str,
        payload=None,
        *,
        headers: dict[str, str] | None = None,
        expected: tuple[int, ...] = (200,),
        timeout: float = base.CLIENT_TIMEOUT,
    ) -> base.Response:
        sent = {
            "Host": self.host_header,
            "Accept": "application/json",
            "Connection": "close",
            "User-Agent": "astrion-remote-workspace-adapter",
        }
        cookie = self.jar.header()
        if cookie:
            sent["Cookie"] = cookie
        if method not in ("GET", "HEAD", "OPTIONS"):
            sent["Origin"] = self.origin
        body = None
        if payload is not None:
            body = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
            sent["Content-Type"] = "application/json"
        if headers:
            sent.update(headers)
        connection = http.client.HTTPSConnection(
            self.host, self.port, timeout=timeout, context=self.context
        )
        try:
            connection.request(method, path, body=body, headers=sent)
            response = connection.getresponse()
            raw = response.read()
            received = [(key.lower(), value) for key, value in response.getheaders()]
        finally:
            connection.close()
        self.jar.update(received)
        result = base.Response(response.status, received, raw)
        if response.status not in expected:
            raise AssertionError(
                f"{method} {path} -> HTTP {response.status} "
                f"(expected {expected}): {base.safe_detail(raw)}"
            )
        return result


def read_invite(args) -> str:
    if args.invite_stdin:
        if sys.stdin.isatty():
            text = getpass.getpass("One-time invite code: ")
        else:
            text = sys.stdin.read()
    else:
        path = Path(args.invite_file).expanduser()
        assert path.is_file(), f"invite file is not a regular file: {path}"
        try:
            mode = stat.S_IMODE(path.stat().st_mode)
            if mode & 0o077:
                print(
                    f"warning: invite file {path} is group/world accessible ({mode:o})",
                    file=sys.stderr,
                )
        except OSError:
            pass
        text = path.read_text(encoding="utf-8")
    text = text.strip()
    if text.startswith(("http://", "https://")):
        parts = urlsplit(text)
        query = parse_qs(parts.query)
        for key in ("invite", "code", "token"):
            if query.get(key):
                text = query[key][0]
                break
        else:
            # Some registration links put the one-time token in the fragment.
            fragment = parse_qs(parts.fragment.lstrip("?!"))
            for key in ("invite", "code", "token"):
                if fragment.get(key):
                    text = fragment[key][0]
                    break
    match = INVITE_RE.search(text)
    assert match, "invite input does not contain a 43-character Relay invite code"
    return match.group(1)


def new_run_id() -> str:
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    return f"{stamp}-{secrets.token_hex(3)}"


def assert_listing(
    result: dict,
    device_id: str,
    device_name: str,
    open_label: str,
    secret_label: str,
    *,
    shared: bool,
    online: bool = True,
) -> None:
    assert set(result) == {"success", "devices"}, result
    assert result["success"] is True, result
    devices = result["devices"]
    assert isinstance(devices, list) and len(devices) == 1, devices
    device = devices[0]
    assert set(device) == {"device", "device_name", "online", "workspaces"}, device
    assert device["device"] == device_id, device
    assert device["device_name"] == device_name, device
    assert isinstance(device["online"], bool), device
    assert device["online"] is online, device
    workspaces = device["workspaces"]
    assert isinstance(workspaces, list), device
    encoded = json.dumps(result, ensure_ascii=False)
    assert secret_label not in encoded, result
    if not shared:
        assert workspaces == [], result
        assert "target" not in encoded, result
        assert open_label not in encoded, result
        return
    assert len(workspaces) == 1, workspaces
    workspace = workspaces[0]
    assert set(workspace) == {"name", "target", "remembered"}, workspace
    assert workspace["name"] == open_label, workspace
    assert workspace["remembered"] is False, workspace
    assert re.fullmatch(r"[0-9a-f]{32}", workspace["target"]), workspace
    assert open_label in encoded, result


def wait_rows(host: dict, predicate, label: str, timeout: float):
    def read():
        rows = fixture.directory(host)
        return rows if predicate(rows) else None

    return fixture.wait_for(label, read, timeout=timeout)


def revoke_run_devices(relay: RelayClient, run_id: str) -> int:
    """Revoke only the devices whose names belong to this dedicated run.

    The temporary account is fresh, but filtering by the run prefix makes the
    cleanup decision explicit: a reused or misconfigured account can never
    cause this adapter to revoke another run's devices.
    """
    prefix = f"rwx-{run_id}-"
    profile = relay.request("GET", "/api/me").json()
    devices = [
        device
        for device in profile.get("devices", [])
        if str(device.get("name", "")).startswith(prefix)
    ]
    for device in devices:
        device_id = device.get("id")
        assert isinstance(device_id, str) and device_id, device
        result = relay.request(
            "POST", f"/api/devices/{device_id}/revoke", {}
        ).json()
        assert result.get("ok") is True, result
    remaining = [
        device
        for device in relay.request("GET", "/api/me").json().get("devices", [])
        if str(device.get("name", "")).startswith(prefix)
    ]
    assert remaining == [], remaining
    return len(devices)


def run_checks(
    relay: RelayClient,
    run_id: str,
    account: str,
    password: str,
    invite: str,
    root: Path,
    host_binary: Path,
    args,
) -> list[str]:
    evidence: list[str] = []
    host_a_name = f"rwx-{run_id}-a"
    host_b_name = f"rwx-{run_id}-b"
    host_a_label = f"RWX {run_id} Host A"
    host_b_label = f"RWX {run_id} Host B"
    open_b_label = f"RWX {run_id} Open B"
    secret_b_label = f"RWX {run_id} Secret B"

    process_logs = root / "process-logs"
    process_logs.mkdir(parents=True, exist_ok=True)
    env_base = base.fixture_environment(root)
    for key in base.DESKTOP_ENV_KEYS:
        env_base.pop(key, None)
    static = ROOT / "static"
    assert (static / "index.html").is_file(), "built frontend is missing"

    hosts: dict[str, dict] = {}
    for key, label, name in (
        ("a", host_a_label, host_a_name),
        ("b", host_b_label, host_b_name),
    ):
        home = root / f"home-{key}"
        data = root / f"data-{key}"
        logs = root / f"logs-{key}"
        workspace = root / f"workspace-{key}"
        catalog = root / f"config-{key}" / "host_workspaces.json"
        for directory in (home, data, logs, workspace, catalog.parent):
            directory.mkdir(parents=True, exist_ok=True)
        host_env = {
            **env_base,
            "HOME": str(home),
            "USERPROFILE": str(home),
            "ASTRION_DATA_ROOT": str(root / f"astrion-{key}"),
            "DATA_DIR": str(data),
            "LOGS_DIR": str(logs),
            "HOST_WORKSPACES_FILE": str(catalog),
            "DEFAULT_PROJECT_PATH": str(workspace),
            "HOST_PROJECT_PATH": str(workspace),
            "ASTRION_DESKTOP_STOP_STDIN": "1",
            "ASTRION_RESOURCE_ROOT": str(ROOT),
        }
        if args.ca_file:
            host_env["ASTRION_REMOTE_CA_FILE"] = str(args.ca_file)
        no_proxy = [item for item in (host_env.get("NO_PROXY") or "").split(",") if item]
        for item in ("localhost", "127.0.0.1", "::1", relay.host):
            if item not in no_proxy:
                no_proxy.append(item)
        host_env["NO_PROXY"] = ",".join(no_proxy)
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

    b_closed = root / "workspace-b-closed"
    b_closed.mkdir(parents=True, exist_ok=True)
    fixture.write_catalog(
        hosts["a"]["catalog"], "default", [("default", host_a_label, hosts["a"]["workspace"])]
    )
    fixture.write_catalog(
        hosts["b"]["catalog"],
        "default",
        [
            ("default", open_b_label, hosts["b"]["workspace"]),
            ("private", secret_b_label, b_closed),
        ],
    )

    provider = fixture.RemoteToolServer(("127.0.0.1", 0))
    threading.Thread(target=provider.serve_forever, daemon=True).start()
    endpoint = f"http://127.0.0.1:{provider.server_address[1]}/v1/chat/completions"
    base.step(f"Fake model listening on {endpoint}")

    host_processes: dict[str, subprocess.Popen] = {}
    session_ready = False
    body_error: BaseException | None = None
    cleanup_errors: list[str] = []
    try:
        registered = relay.request(
            "POST",
            "/api/account/password",
            {"name": account, "password": password, "invite": invite},
        ).json()
        assert registered.get("ok") is True, registered
        session_ready = True
        profile = relay.request("GET", "/api/me").json()
        assert profile.get("name") == account, profile
        assert profile.get("admin") is False, (
            "the invite created an admin account; use a normal-account invite"
        )
        assert profile.get("devices") == [], profile
        evidence.append("relay_temp_account_registered=ok")
        evidence.append("relay_temp_account_normal_and_empty=ok")
        base.step(f"Registered temporary Relay account for run {run_id}")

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
                model_base_url=f"http://127.0.0.1:{provider.server_address[1]}/v1",
            )
            host_processes[key] = process
            host["direct"] = direct
            host["csrf"] = token
            before = direct.request("GET", "/api/remote/device").json()
            assert before.get("device") is None, (host["label"], before)
            host["device_id"] = fixture.base_pair(
                relay, direct, token, relay.origin, host["name"]
            )
            evidence.append(f"host_{key}_paired=ok")
            base.step(f"{host['label']} paired ({host['device_id']})")

        for key in ("a", "b"):
            fixture.wait_for(
                f"{hosts[key]['label']} Relay online",
                lambda key=key: fixture._online(relay, hosts[key]["device_id"]),
                timeout=45,
            )
        evidence.append("two_hosts_paired_and_online=ok")
        base.step("Both temporary Hosts are approved and online at the Relay")

        a = hosts["a"]
        b = hosts["b"]
        assert fixture.share_status(b, "default")["enabled"] is False
        assert fixture.share_status(b, "private")["enabled"] is False
        assert fixture.directory(a) == [], fixture.directory(a)

        conversation = fixture.create_conversation(a)
        default_message = f"{fixture.DEFAULT_PROBE} [{run_id}]"
        fixture.run_probe(a, conversation, default_message)
        default_result = fixture.wait_result(provider, fixture.CALL_DEFAULT, default_message)
        fixture.assert_disabled(default_result)
        evidence.append("remote_workspace_default_off_rejected=ok")
        base.step("Default-off remote_workspace rejected the model call")

        fixture.set_category(a, conversation, True)
        unshared_message = f"{fixture.UNSHARED_PROBE} [{run_id}]"
        fixture.run_probe(a, conversation, unshared_message)
        unshared = fixture.wait_result(provider, fixture.CALL_UNSHARED, unshared_message)
        assert_listing(
            unshared,
            b["device_id"],
            host_b_name,
            open_b_label,
            secret_b_label,
            shared=False,
        )
        evidence.append("remote_workspace_unshared_device_online_empty=ok")
        base.step("Unshared device is visible with online=true and no workspaces")

        fixture.set_share(b, "default", True)
        assert fixture.share_status(b, "private")["enabled"] is False
        listed = wait_rows(
            a,
            lambda rows: len(rows) == 1
            and rows[0].get("name") == open_b_label
            and rows[0].get("device") == b["device_id"],
            "relay open workspace publication",
            args.wait_timeout,
        )
        assert secret_b_label not in json.dumps(listed, ensure_ascii=False), listed
        evidence.append("peer_directory_only_open_workspace=ok")

        opened_message = f"{fixture.OPENED_PROBE} [{run_id}]"
        fixture.run_probe(a, conversation, opened_message)
        opened = fixture.wait_result(provider, fixture.CALL_OPENED, opened_message)
        assert_listing(
            opened,
            b["device_id"],
            host_b_name,
            open_b_label,
            secret_b_label,
            shared=True,
        )
        opened_request = next(
            item
            for item in provider.requests
            if item["user"] == opened_message
            and fixture.CALL_OPENED in item["results"]
        )
        assert fixture.LIST in opened_request["tools"], opened_request["tools"]
        assert fixture.CONNECT in opened_request["tools"], opened_request["tools"]
        assert all(name == fixture.LIST for name in provider.calls), provider.calls
        evidence.append("remote_workspace_opened_device_online_target=ok")
        evidence.append("remote_workspace_connect_available_without_command=ok")
        base.step("Opened workspace exposed a target in the same conversation")

        fixture.set_share(b, "default", False)
        assert fixture.share_status(b, "private")["enabled"] is False
        fixture.wait_for(
            "relay revoked workspace removal",
            lambda: not fixture.directory(a),
            timeout=args.wait_timeout,
        )
        revoked_message = f"{fixture.REVOKED_PROBE} [{run_id}]"
        fixture.run_probe(a, conversation, revoked_message)
        revoked = fixture.wait_result(provider, fixture.CALL_REVOKED, revoked_message)
        assert_listing(
            revoked,
            b["device_id"],
            host_b_name,
            open_b_label,
            secret_b_label,
            shared=False,
        )
        evidence.append("remote_workspace_revoked_device_online_empty=ok")
        base.step("Revoked workspace remains paired but has no target")

        # Stop Host B for real, wait for the Relay to mark it offline, then
        # verify the same conversation still sees the device with no target.
        b_process = host_processes["b"]
        base.stop_process(b_process, process_logs / "host-b.log", "Host B")
        assert b_process.poll() is not None, "Host B did not stop"
        host_processes.pop("b", None)

        def b_offline() -> bool:
            for item in relay.request("GET", "/api/me").json().get("devices", []):
                if item.get("id") == b["device_id"]:
                    return item.get("approved") is True and item.get("online") is False
            return False

        offline_started = time.monotonic()
        fixture.wait_for("Host B offline at Relay", b_offline, timeout=75)
        offline_elapsed = time.monotonic() - offline_started
        assert offline_elapsed <= 75.0, offline_elapsed
        offline_message = f"{fixture.OFFLINE_PROBE} [{run_id}]"
        fixture.run_probe(a, conversation, offline_message)
        offline = fixture.wait_result(provider, fixture.CALL_OFFLINE, offline_message)
        assert_listing(
            offline,
            b["device_id"],
            host_b_name,
            open_b_label,
            secret_b_label,
            shared=False,
            online=False,
        )
        evidence.append("remote_workspace_offline_device_visible_empty=ok")
        evidence.append(f"host_b_offline_after={offline_elapsed:.1f}s")
        evidence.append("host_b_stopped_offline_within_timeout=ok")
        base.step("Stopped Host B; same conversation saw it offline with no target")

        fixture.set_category(a, conversation, False)
        disabled_message = f"{fixture.DISABLED_PROBE} [{run_id}]"
        fixture.run_probe(a, conversation, disabled_message)
        disabled_result = fixture.wait_result(
            provider, fixture.CALL_DISABLED, disabled_message
        )
        fixture.assert_disabled(disabled_result)
        evidence.append("remote_workspace_same_conversation_disabled_rejected=ok")
        base.step("Same-conversation disable rejected the final model call")
        evidence.append("fake_model_errors=0" if not provider.errors else "fake_model_errors=1")
        assert not provider.errors, provider.errors
    except BaseException as error:
        body_error = error
        if provider.errors:
            print(f"fake model errors: {provider.errors}", file=sys.stderr)
    finally:
        for key, process in host_processes.items():
            base.stop_process(
                process, process_logs / f"host-{key}.log", f"Host {key.upper()}"
            )
        provider.shutdown()
        provider.server_close()
        if session_ready:
            try:
                count = revoke_run_devices(relay, run_id)
                evidence.append(f"relay_devices_revoked={count}")
                base.step(
                    f"Revoked {count} device(s) for run {run_id} through the official Relay API"
                )
            except BaseException as error:
                cleanup_errors.append(f"device revoke failed: {error!r}")
            try:
                relay.request("POST", "/api/account/logout", None)
                evidence.append("relay_logout=ok")
                base.step("Logged out of the temporary Relay account")
            except BaseException as error:
                cleanup_errors.append(f"logout failed: {error!r}")
        else:
            evidence.append("relay_session_not_established=ok")
    if cleanup_errors:
        if body_error is not None:
            print("cleanup also failed: " + "; ".join(cleanup_errors), file=sys.stderr)
            raise body_error
        raise RuntimeError("; ".join(cleanup_errors))
    if body_error is not None:
        raise body_error
    return evidence


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--relay", required=True, help="HTTPS Relay origin, e.g. https://relay.example"
    )
    parser.add_argument(
        "--ca-file",
        type=Path,
        default=None,
        help="PEM CA for an isolated pre-release Relay; also passed to both Hosts",
    )
    invite_source = parser.add_mutually_exclusive_group(required=True)
    invite_source.add_argument(
        "--invite-stdin",
        action="store_true",
        help="read the one-time invite code from stdin (prompted on a TTY)",
    )
    invite_source.add_argument(
        "--invite-file",
        type=Path,
        help="read the one-time invite code from a private file",
    )
    parser.add_argument(
        "--run-id",
        default=None,
        help="lowercase run label; generated when omitted",
    )
    parser.add_argument(
        "--host-binary",
        type=Path,
        default=ROOT / "backend-rust" / "target" / "debug" / "astrion-headless",
        help="Host binary to launch",
    )
    parser.add_argument(
        "--wait-timeout",
        type=float,
        default=60.0,
        help="seconds to wait for Relay directory propagation (default 60)",
    )
    parser.add_argument(
        "--evidence",
        type=Path,
        default=None,
        help="optional evidence path; {run_id} is expanded",
    )
    parser.add_argument(
        "--keep",
        action="store_true",
        help="keep the isolated temporary directory even after success",
    )
    args = parser.parse_args()

    run_id = args.run_id.lower() if args.run_id else new_run_id()
    if not RUN_ID_RE.fullmatch(run_id):
        parser.error("--run-id must match [a-z0-9][a-z0-9-]{0,39}")
    assert args.wait_timeout > 0, "--wait-timeout must be positive"
    host_binary = args.host_binary.expanduser().resolve()
    assert host_binary.is_file() and os.access(host_binary, os.X_OK), host_binary

    args.ca_file = args.ca_file.expanduser().resolve() if args.ca_file else None
    if args.ca_file:
        assert args.ca_file.is_file(), f"CA file does not exist: {args.ca_file}"
    invite = read_invite(args)
    relay = RelayClient(args.relay, args.ca_file)
    password = secrets.token_urlsafe(24)
    account = f"rwx-{run_id}@test"

    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-adapter-", dir=TMP_ROOT))
    keep = args.keep
    print(f"run_id: {run_id}", flush=True)
    print(f"account: {account}", flush=True)
    print(f"relay: {relay.origin}", flush=True)
    print(f"isolated root: {root}", flush=True)
    try:
        evidence = run_checks(
            relay,
            run_id,
            account,
            password,
            invite,
            root,
            host_binary,
            args,
        )
        report = [f"run_id={run_id}", f"account={account}", f"relay={relay.origin}"] + evidence
        report.append("result=PASS")
        if args.evidence:
            target = Path(str(args.evidence).format(run_id=run_id))
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text("\n".join(report) + "\n", encoding="utf-8")
            print(f"evidence: {target}", flush=True)
        print("\n".join(report), flush=True)
        return 0
    except BaseException:
        keep = True
        print(f"\nFAILED; isolated root kept for inspection: {root}", file=sys.stderr)
        report = traceback.format_exc()
        for secret in (invite, password):
            report = report.replace(secret, "<redacted>")
        print(report, file=sys.stderr)
        return 1
    finally:
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)


if __name__ == "__main__":
    raise SystemExit(main())
