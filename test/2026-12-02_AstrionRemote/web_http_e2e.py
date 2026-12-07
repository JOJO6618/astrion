#!/usr/bin/env python3
"""Browserless HTTP acceptance for the path-based Astrion Remote Web bridge.

This fixture deliberately starts no Chromium, no browser bridge and no model
provider.  It runs the production Relay plus two production Host processes in
one isolated temporary directory, then acts as the browser with plain HTTPS
requests:

* Relay account registration/password login;
* two separate Hosts paired and approved under the same Relay account;
* the path-based ticket (``/d/<id>/.astrion/open#...``), claim, context and
  ``/http`` bridge;
* the two-cookie requirement (Relay account + per-device cookie) and the
  independent ``X-Astrion-View`` / ``X-Astrion-Window`` bookmarks;
* a Host password login and a trusted application page marker;
* built frontend resources fetched through the per-device asset grant,
  including the Relay's root-relative CSS rewrite;
* each Host's own workspace content and isolation from the other Host;
* each device's logout, then both devices' revocation.

Everything is loopback-only and temporary.  Credentials are synthetic and are
never written to the sanitized evidence report.  On failure the isolated root
is kept for inspection under ``backend-rust/target/tmp`` (never the workspace
root); it is removed after a successful run unless ``--keep`` is supplied.

Usage::

    python3 -B test/2026-12-02_AstrionRemote/web_http_e2e.py
    python3 -B test/2026-12-02_AstrionRemote/web_http_e2e.py --self-check
    python3 -B test/2026-12-02_AstrionRemote/web_http_e2e.py \
        --evidence test/2026-12-02_AstrionRemote/web_http_e2e_evidence.txt
"""
from __future__ import annotations

import argparse
import json
import re
import secrets
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import traceback
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from urllib.parse import quote, urlsplit

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

# Reuse the low-level TLS proxy, pinned HTTP client and process helpers from the
# existing mobile acceptance.  Importing the module only defines helpers; its
# main guard means no Host, Relay or browser is started here.
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402

PASSWORD = "http-e2e-" + secrets.token_urlsafe(18)
ACCOUNT = "http-e2e-owner"
HOST_A_NAME = "http-e2e-a"
HOST_B_NAME = "http-e2e-b"
LABEL_A = "HTTP E2E Host A"
LABEL_B = "HTTP E2E Host B"
VIEW_MARKER = "1"
ONLINE_TIMEOUT = 45.0
TMP_ROOT = ROOT / "backend-rust" / "target" / "tmp"


def cookie_jar(*pairs: tuple[str, str]) -> base.CookieJar:
    jar = base.CookieJar()
    jar.values = {name: value for name, value in pairs}
    return jar


def relay_cookie_name() -> str:
    return "__Host-astrion_relay"


def device_cookie_name(device_id: str) -> str:
    return f"__Host-astrion_web_{device_id}"


def make_client(relay: base.Client, jar: base.CookieJar | None = None) -> base.Client:
    return base.Client(
        https=True,
        port=relay.port,
        host=relay.host,
        origin=relay.origin,
        server_name=relay.server_name,
        context=relay.context,
        jar=jar,
    )


def host_http(
    web: "WebSession",
    path: str,
    *,
    method: str = "GET",
    payload=None,
    headers: dict[str, str] | None = None,
    expected: tuple[int, ...] = (200,),
) -> base.Response:
    """Issue one frame-style request through the Relay's ``/http`` bridge."""
    sent = {
        "X-Astrion-View": VIEW_MARKER,
        "X-Astrion-Window": web.view,
        "Sec-Fetch-Site": "same-origin",
    }
    if headers:
        sent.update(headers)
    query = quote(path, safe="")
    return web.client.request(
        method,
        f"/d/{web.device_id}/.astrion/http?path={query}",
        payload,
        headers=sent,
        expected=expected,
    )


class WebSession:
    def __init__(
        self,
        client: base.Client,
        device_id: str,
        view: str,
        assets: str,
        *,
        label: str,
    ) -> None:
        self.client = client
        self.device_id = device_id
        self.view = view
        self.assets = assets
        self.label = label

    @property
    def device_cookie(self) -> str | None:
        return self.client.jar.get(device_cookie_name(self.device_id))

    @property
    def relay_cookie(self) -> str | None:
        return self.client.jar.get(relay_cookie_name())

    def has_both_cookies(self) -> bool:
        return bool(self.device_cookie and self.relay_cookie)


def open_and_claim(
    relay: base.Client, device_id: str, *, label: str
) -> tuple[WebSession, dict]:
    """Fetch a path-based ticket, verify the open page, then claim it."""
    ticket = relay.request(
        "POST", f"/api/devices/{device_id}/open", {}, expected=(200,)
    ).json()
    url = ticket.get("url", "")
    parsed = urlsplit(url)
    assert parsed.scheme == "https", f"{label}: ticket is not HTTPS: {url}"
    assert parsed.netloc == relay.host, f"{label}: ticket authority changed: {parsed.netloc}"
    expected_path = f"/d/{device_id}/.astrion/open"
    assert parsed.path == expected_path, f"{label}: ticket path changed: {parsed.path}"
    assert len(parsed.fragment) == 43, f"{label}: ticket code has unexpected length"
    assert "d-" not in parsed.netloc, f"{label}: ticket used a per-device hostname"

    # The fragment is never present in the Relay-owned bootstrap HTML.
    anonymous = make_client(relay)
    opened = anonymous.request("GET", parsed.path, expected=(200,))
    assert (opened.header("content-type") or "").startswith("text/html"), (
        label,
        opened.headers,
    )
    opened_text = opened.body.decode("utf-8", "replace")
    assert parsed.fragment not in opened_text, (
        f"{label}: ticket fragment leaked into the open page"
    )

    # Claim needs the Relay account cookie.  Use a copy so each device gets its
    # own per-device cookie without mixing the two browsers.
    jar = relay.jar.copy()
    claim_client = make_client(relay, jar)
    claimed = claim_client.request(
        "POST",
        f"/d/{device_id}/.astrion/claim",
        {"code": parsed.fragment},
        headers={"Sec-Fetch-Site": "same-origin"},
        expected=(200,),
    ).json()
    assert claimed.get("ok") is True, (label, claimed)
    assert claimed.get("resumed") is False, (label, "first claim was resumed")
    view = claimed.get("view")
    assert isinstance(view, str) and len(view) == 43, (label, "bad claim view")
    cookie = claim_client.jar.get(device_cookie_name(device_id))
    assert cookie, f"{label}: claim did not set the per-device cookie"
    assert claim_client.jar.get(relay_cookie_name()), (
        f"{label}: claim lost the Relay account cookie"
    )
    assert claim_client.jar.get("__Host-astrion_web") is None, (
        f"{label}: claim used the shared legacy cookie"
    )

    context = claim_client.request(
        "GET",
        f"/d/{device_id}/.astrion/context",
        headers={
            "X-Astrion-View": VIEW_MARKER,
            "Sec-Fetch-Site": "same-origin",
        },
        expected=(200,),
    ).json()
    assert context.get("view") == view, (label, "context view differs from claim")
    assets = context.get("assets")
    assert isinstance(assets, str) and assets.startswith(
        f"/d/{device_id}/.astrion/assets/"
    ) and assets.endswith("/"), (label, "bad asset grant", assets)
    session = WebSession(claim_client, device_id, view, assets, label=label)
    return session, claimed


def login_host(web: WebSession) -> str:
    """Host password login over the Relay bridge; returns the post-login CSRF token."""
    status = host_http(web, "/api/session-status").json()
    assert status.get("logged_in") is False, (web.label, "already logged in", status)

    token = host_http(web, "/api/csrf-token").json()["token"]
    rejected = host_http(
        web,
        "/host-login",
        method="POST",
        payload={"password": ""},
        headers={"X-CSRF-Token": token},
        expected=(401,),
    ).json()
    assert "password" in str(rejected.get("error", "")).lower(), (
        web.label,
        "empty password was not rejected",
        rejected,
    )
    assert host_http(web, "/api/session-status").json().get("logged_in") is False

    token = host_http(web, "/api/csrf-token").json()["token"]
    accepted = host_http(
        web,
        "/host-login",
        method="POST",
        payload={"password": PASSWORD},
        headers={"X-CSRF-Token": token},
    ).json()
    assert accepted.get("success") is True, (web.label, "Host login failed", accepted)
    status = host_http(web, "/api/session-status").json()
    assert status.get("logged_in") is True, (web.label, "Host login not active", status)
    return host_http(web, "/api/csrf-token").json()["token"]


def assert_application_page(web: WebSession, path: str, *, marker: bool = True) -> str:
    page = host_http(web, path)
    assert page.header("x-astrion-host-status") == "200", (
        web.label,
        path,
        page.header("x-astrion-host-status"),
    )
    assert (page.header("content-type") or "").startswith("text/html"), (
        web.label,
        path,
        page.header("content-type"),
    )
    assert (page.header("x-astrion-application-page") == "1") is marker, (
        web.label,
        path,
        "unexpected application-page marker",
        page.header("x-astrion-application-page"),
    )
    return page.body.decode("utf-8", "replace")


def assert_workspace_content(web: WebSession, expected_label: str) -> None:
    data = host_http(web, "/api/host/workspaces").json()
    assert data.get("success") is True, (web.label, data)
    rows = data.get("data", {}).get("workspaces", [])
    labels = [row.get("label") for row in rows]
    assert expected_label in labels, (web.label, "own content missing", labels)
    other = LABEL_B if expected_label == LABEL_A else LABEL_A
    assert other not in labels, (web.label, "saw the other Host's content", labels)
    device = host_http(web, "/api/remote/device").json()
    assert device.get("device", {}).get("id") == web.device_id, (
        web.label,
        "Host reports the wrong device",
        device,
    )


def assert_startup_assets(relay: base.Client, web: WebSession, dist: Path, manifest: dict) -> tuple[int, int]:
    """Request the entry, its async roots and their Vite imports in one burst."""
    entry = "static/src/main.ts"
    pending = [entry, *manifest[entry].get("dynamicImports", [])]
    visited: set[str] = set()
    files: set[str] = set()
    while pending:
        key = pending.pop()
        if key in visited:
            continue
        visited.add(key)
        chunk = manifest[key]
        files.add(chunk["file"])
        files.update(chunk.get("css", []))
        pending.extend(chunk.get("imports", []))

    def verify(name: str) -> None:
        is_style = name.endswith(".css")
        response = make_client(relay).request(
            "GET",
            web.assets + "dist/" + name,
            headers={"Accept": "*/*", "Sec-Fetch-Dest": "style" if is_style else "script"},
            expected=tuple(range(200, 600)),
        )
        assert response.status == 200, (name, response.status)
        mime = (response.header("content-type") or "").split(";")[0]
        expected_mimes = ("text/css",) if is_style else ("application/javascript", "text/javascript")
        assert mime in expected_mimes, (name, mime)
        assert response.header("access-control-allow-origin") == "*", name
        assert response.header("x-astrion-application-page") is None, name
        original = (dist / name).read_bytes()
        assert original and response.body.replace(web.assets.encode(), b"/static/") == original, name

    with ThreadPoolExecutor(max_workers=min(48, len(files))) as workers:
        list(workers.map(verify, sorted(files)))
    styles = sum(name.endswith(".css") for name in files)
    return len(files) - styles, styles


def assert_resource_grant(
    relay: base.Client,
    web: WebSession,
    other_device: str,
    static: Path,
) -> tuple[str, str | None, int, int]:
    """Fetch built JS/CSS without cookies and prove the grant is device-bound."""
    anonymous = make_client(relay)
    manifest_path = static / "dist" / ".vite" / "manifest.json"
    assert manifest_path.is_file(), f"missing built manifest: {manifest_path}"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    entry = manifest.get("static/src/main.ts", {}).get("file")
    assert isinstance(entry, str) and entry, "manifest has no main entry"
    js_rel = "dist/" + entry
    scripts, styles = assert_startup_assets(relay, web, static / "dist", manifest)

    # The generated style entry contains root-relative imports, which the Relay
    # must rewrite into this device's grant path.
    style_entry = next(iter(sorted((static / "dist").glob("style-*.css"))), None)
    css_rel = None
    if style_entry is not None:
        css_rel = "dist/" + style_entry.name
        css = anonymous.request("GET", web.assets + css_rel, headers={"Accept": "*/*"})
        text = css.body.decode("utf-8", "replace")
        assert web.assets + "dist/assets/" in text, (
            web.label,
            "CSS root-relative imports were not rewritten",
        )
        assert "/static/dist/" not in text, (
            web.label,
            "CSS still points straight at the Host static root",
        )

    # A different device must not be able to spend this device's asset token.
    cross_path = web.assets.replace(
        f"/d/{web.device_id}/.astrion/assets/",
        f"/d/{other_device}/.astrion/assets/",
        1,
    )
    assert anonymous.request(
        "GET", cross_path + js_rel, headers={"Accept": "*/*"}, expected=(403,)
    )
    return js_rel, css_rel, scripts, styles


def expect_status(
    client: base.Client,
    method: str,
    path: str,
    *,
    expected: int | tuple[int, ...],
    headers: dict[str, str] | None = None,
    payload=None,
) -> base.Response:
    wanted = expected if isinstance(expected, tuple) else (expected,)
    return client.request(method, path, payload, headers=headers, expected=wanted)


def assert_cookie_and_view_constraints(
    relay: base.Client, web: WebSession, other_device: str
) -> None:
    context_path = f"/d/{web.device_id}/.astrion/context"
    http_path = (
        f"/d/{web.device_id}/.astrion/http?path=" + quote("/api/session-status", safe="")
    )
    full_headers = {
        "X-Astrion-View": VIEW_MARKER,
        "X-Astrion-Window": web.view,
        "Sec-Fetch-Site": "same-origin",
    }

    assert web.has_both_cookies(), (web.label, "claim/context did not provide both cookies")
    expect_status(
        web.client, "GET", context_path, expected=200, headers=full_headers
    )
    expect_status(
        web.client,
        "GET",
        http_path,
        expected=200,
        headers=full_headers,
    )

    # Missing or wrong view marker is denied before any Host request.
    expect_status(
        web.client,
        "GET",
        context_path,
        expected=403,
        headers={"Sec-Fetch-Site": "same-origin"},
    )
    expect_status(
        web.client,
        "GET",
        http_path,
        expected=403,
        headers={
            "X-Astrion-Window": web.view,
            "Sec-Fetch-Site": "same-origin",
        },
    )
    expect_status(
        web.client,
        "GET",
        http_path,
        expected=403,
        headers={
            "X-Astrion-View": VIEW_MARKER,
            "X-Astrion-Window": "x" * 43,
            "Sec-Fetch-Site": "same-origin",
        },
    )
    expect_status(
        web.client,
        "GET",
        http_path,
        expected=403,
        headers={
            "X-Astrion-View": VIEW_MARKER,
            "Sec-Fetch-Site": "same-origin",
        },
    )

    # Both cookies are required: Relay account + this device's cookie.
    relay_only = make_client(
        relay, cookie_jar((relay_cookie_name(), web.relay_cookie or ""))
    )
    expect_status(
        relay_only,
        "GET",
        context_path,
        expected=403,
        headers={"X-Astrion-View": VIEW_MARKER, "Sec-Fetch-Site": "same-origin"},
    )
    device_only = make_client(
        relay,
        cookie_jar((device_cookie_name(web.device_id), web.device_cookie or "")),
    )
    expect_status(
        device_only,
        "GET",
        context_path,
        expected=403,
        headers={"X-Astrion-View": VIEW_MARKER, "Sec-Fetch-Site": "same-origin"},
    )

    # A cookie for device A cannot be replayed on device B.
    expect_status(
        web.client,
        "GET",
        f"/d/{other_device}/.astrion/context",
        expected=403,
        headers={"X-Astrion-View": VIEW_MARKER, "Sec-Fetch-Site": "same-origin"},
    )

    # A document request to an asset grant is not accepted either.
    expect_status(
        make_client(relay),
        "GET",
        web.assets + "dist/.vite/manifest.json",
        expected=(403,),
        headers={"Sec-Fetch-Dest": "document"},
    )


def logout_host(web: WebSession) -> None:
    token = web.csrf
    response = host_http(
        web,
        "/logout",
        method="POST",
        headers={"X-CSRF-Token": token},
    )
    assert response.json().get("success") is True, (web.label, "logout was not successful")
    assert web.device_cookie is None, (
        web.label,
        "logout did not clear its own device cookie",
    )
    expect_status(
        web.client,
        "GET",
        f"/d/{web.device_id}/.astrion/http?path=" + quote("/api/session-status", safe=""),
        expected=403,
        headers={
            "X-Astrion-View": VIEW_MARKER,
            "X-Astrion-Window": web.view,
            "Sec-Fetch-Site": "same-origin",
        },
    )


def launch_host(
    binary: Path,
    env: dict[str, str],
    *,
    data: Path,
    workspace: Path,
    static: Path,
    label: str,
    log: Path,
    port: int,
) -> subprocess.Popen:
    data.mkdir(parents=True, exist_ok=True)
    workspace.mkdir(parents=True, exist_ok=True)
    with log.open("wb") as output:
        process = subprocess.Popen(
            [
                str(binary),
                "--port",
                str(port),
                "--bind",
                "127.0.0.1",
                "--workspace",
                str(workspace),
                "--data-dir",
                str(data),
                "--web",
                "--static-root",
                str(static),
                "--endpoint",
                "http://127.0.0.1:9/v1/chat/completions",
                "--model",
                "http-e2e",
            ],
            env=env,
            cwd=workspace,
            stdin=subprocess.PIPE,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    try:
        base.wait_port(port, process, log)
    except Exception:
        base.stop_process(process, log, label)
        raise
    return process


def configure_host(
    binary: Path,
    env: dict[str, str],
    data: Path,
    workspace: Path,
    label: str,
    log_path: Path,
) -> tuple[subprocess.Popen, base.Client, str]:
    data.mkdir(parents=True, exist_ok=True)
    configured = subprocess.run(
        [str(binary), "host-password", "--data-dir", str(data), "--password", PASSWORD],
        env=env,
        cwd=workspace,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=120,
    )
    assert configured.returncode == 0, (
        label,
        "host-password failed",
        configured.stdout,
        configured.stderr,
    )
    assert (data / "host_auth.json").is_file(), f"{label}: no host_auth.json"

    port = base.free_port()
    process = launch_host(
        binary,
        env,
        data=data,
        workspace=workspace,
        static=ROOT / "static",
        label=label,
        log=log_path,
        port=port,
    )
    try:
        listener = base.wait_for(
            f"{label} listener line",
            lambda: (
                match.group(1)
                if (
                    match := re.search(
                        r"Astrion Rust server listening on (127\.0\.0\.1:\d+)",
                        base.tail(log_path),
                    )
                )
                else None
            ),
            timeout=15,
        )
    except Exception:
        base.stop_process(process, log_path, label)
        raise
    host_port = int(listener.rsplit(":", 1)[1])
    host = base.Client(
        https=False,
        port=host_port,
        host=f"127.0.0.1:{host_port}",
        origin=f"http://127.0.0.1:{host_port}",
    )
    token = base.browser_login(host, PASSWORD, reject_empty=True, label=label)
    status = host.request("GET", "/api/session-status").json()
    assert status.get("logged_in") is True, (label, status)
    return process, host, token


def pair_host(
    relay: base.Client,
    host: base.Client,
    token: str,
    relay_origin: str,
    name: str,
) -> str:
    enrollment = relay.request("POST", "/api/enrollments", {}).json()
    code = enrollment.get("code")
    assert isinstance(code, str) and len(code) == 43, "bad enrollment code"
    paired = host.request(
        "POST",
        "/api/remote/device/pair",
        {"relay": relay_origin, "name": name, "code": code},
        headers={"X-CSRF-Token": token},
    ).json()
    assert paired.get("success") is True, (name, "pairing failed", paired)
    device = paired.get("device") or {}
    device_id = device.get("id")
    assert isinstance(device_id, str) and re.fullmatch(r"[0-9a-f]{32}", device_id), (
        name,
        "bad device id",
    )
    assert device.get("name") == name and device.get("role") == "host", (name, device)
    approved = relay.request(
        "POST", f"/api/devices/{device_id}/approve", {}
    ).json()
    assert approved.get("ok") is True, (name, "approval failed", approved)
    return device_id


def wait_online(relay: base.Client, device_id: str, name: str) -> None:
    def find():
        devices = relay.request("GET", "/api/me").json().get("devices", [])
        for item in devices:
            if (
                item.get("id") == device_id
                and item.get("approved") is True
                and item.get("online") is True
                and item.get("kind") == "host"
            ):
                return item
        return None

    base.wait_for(f"{name} online heartbeat", find, timeout=ONLINE_TIMEOUT)


def write_workspace_catalog(path: Path, workspace: Path, label: str) -> None:
    base.write_json(
        path,
        {
            "default_workspace_id": "default",
            "workspaces": [
                {"workspace_id": "default", "label": label, "path": str(workspace)}
            ],
        },
    )


def check_shared_workspaces(owner: dict, peer: dict) -> None:
    direct = owner["direct"]
    csrf = {"X-CSRF-Token": owner["csrf"]}
    endpoint = "/api/remote/workspaces/default/sharing"
    status = direct.request("GET", endpoint).json()
    assert status["enabled"] is False
    path = status["path"]

    def toggle(enabled: bool) -> None:
        result = direct.request("PUT", endpoint, {"path": path, "enabled": enabled}, headers=csrf).json()
        assert result["enabled"] is enabled
        assert direct.request("GET", endpoint).json()["enabled"] is enabled

    def directory() -> list[dict]:
        return peer["direct"].request("GET", "/api/remote/workspaces").json()["workspaces"]

    assert directory() == []
    direct.request("PUT", endpoint, {"path": path, "enabled": True}, expected=(403,))
    direct.request("PUT", endpoint, {"path": path + "-other", "enabled": True}, headers=csrf, expected=(409,))
    toggle(True)
    listed = base.wait_for("published Host workspace", directory)
    assert len(listed) == 1
    assert listed[0]["device"] == owner["device_id"] and listed[0]["name"] == owner["label"]
    assert "path" not in listed[0]
    verify = "/api/remote/workspaces/verify"
    target = {key: listed[0][key] for key in ("device", "share")}
    peer_csrf = {"X-CSRF-Token": peer["csrf"]}
    peer["direct"].request("POST", verify, target, expected=(403,))
    proof = peer["direct"].request("POST", verify, target, headers=peer_csrf).json()
    assert proof == {"success": True, "verified": True, **target}, proof
    assert direct.request("GET", "/api/remote/workspaces").json()["workspaces"] == []
    toggle(False)
    base.wait_for("withdrawn Host workspace", lambda: not directory())
    peer["direct"].request("POST", verify, target, headers=peer_csrf, expected=(404,))
    toggle(True)
    reopened = base.wait_for("reopened Host workspace", directory)
    assert reopened == listed
    toggle(False)
    base.wait_for("withdrawn reopened workspace", lambda: not directory())


def seed_legacy_grants(host: dict) -> str:
    # Seed the old schema before this isolated Host starts. Production must migrate it on open.
    source = str(uuid.uuid4())
    catalog_path = host["catalog"]
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    catalog["workspaces"][0]["remote_share_id"] = source
    catalog_path.write_text(json.dumps(catalog), encoding="utf-8")
    directory = host["data"] / "remote-device"
    directory.mkdir(mode=0o700)
    db = sqlite3.connect(directory / "device.sqlite3")
    try:
        with db:
            db.execute("CREATE TABLE grants(source TEXT,relay TEXT,peer_key TEXT,share TEXT,"
                       "PRIMARY KEY(source,relay,peer_key,share))")
            db.executemany("INSERT INTO grants VALUES(?,?,?,?)", [
                (source, "https://retired.example.invalid", "old-peer", share) for share in ("first", "second")
            ])
    finally:
        db.close()
    return source


def check_grant_revocation(host: dict, peer: dict, source: str) -> None:
    client = host["direct"]
    endpoint = "/api/remote/device"
    snapshot = client.request("GET", endpoint).json()
    first, second = snapshot["grants"]
    assert first["id"] != second["id"]
    assert all(row["source"] == source and row["source_name"] == host["label"] for row in (first, second))
    assert peer["direct"].request("GET", endpoint).json()["grants"] == []
    revoke = f"{endpoint}/grants/{first['id']}"
    client.request("DELETE", revoke, expected=(403,))
    assert client.request("GET", endpoint).json()["grants"] == [first, second]
    headers = {"X-CSRF-Token": host["csrf"]}
    for _ in range(2):
        assert client.request("DELETE", revoke, headers=headers).json()["grants"] == [second]
    assert client.request("GET", endpoint).json()["grants"] == [second]


def run_acceptance(root: Path, *, evidence: Path | None = None) -> list[str]:
    host_binary = base.locate_binary("ASTRION_HEADLESS_BIN", "astrion-headless")
    relay_binary = base.locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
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

    # Give each Host its own HOME, data root, logs and workspace catalog.  A
    # shared HOME or DATA_DIR would make the isolation acceptance ambiguous.
    hosts: dict[str, dict] = {}
    for key, label, name in (
        ("a", LABEL_A, HOST_A_NAME),
        ("b", LABEL_B, HOST_B_NAME),
    ):
        home = root / f"home-{key}"
        data = root / f"data-{key}"
        logs = root / f"logs-{key}"
        workspace = root / f"workspace-{key}"
        catalog = root / f"config-{key}" / "host_workspaces.json"
        for directory in (home, data, logs, workspace, catalog.parent):
            directory.mkdir(parents=True, exist_ok=True)
        write_workspace_catalog(catalog, workspace, label)
        host_env = {
            **env,
            "HOME": str(home),
            "USERPROFILE": str(home),
            "ASTRION_DATA_ROOT": str(root / f"astrion-{key}"),
            "DATA_DIR": str(data),
            "LOGS_DIR": str(logs),
            "HOST_WORKSPACES_FILE": str(catalog),
            "DEFAULT_PROJECT_PATH": str(workspace),
            "HOST_PROJECT_PATH": str(workspace),
            "ASTRION_DESKTOP_STOP_STDIN": "1",
        }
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

    grant_source = seed_legacy_grants(hosts["a"])
    tls = base.TlsAuthority(root / "tls")
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    for host in hosts.values():
        host["env"].update(
            {
                "ASTRION_RESOURCE_ROOT": str(ROOT),
                "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
                "NO_PROXY": "localhost,127.0.0.1,::1",
            }
        )

    relay_data = root / "relay-data"
    relay_log = process_logs / "relay.log"
    relay_process = None
    host_processes: dict[str, subprocess.Popen] = {}
    proxy = None
    evidence_lines: list[str] = []
    try:
        bootstrap = subprocess.run(
            [str(relay_binary), "bootstrap", str(relay_data)],
            env=env,
            cwd=root,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=60,
        )
        assert bootstrap.returncode == 0, bootstrap.stdout + bootstrap.stderr
        invite = next(
            (
                line.strip()
                for line in reversed(bootstrap.stdout.splitlines())
                if line.strip()
            ),
            "",
        )
        assert len(invite) == 43, "Relay bootstrap did not print an invite"

        relay_port = base.free_port()
        proxy = base.TlsProxy(tls, relay_port)
        proxy.start()
        relay_origin = f"https://localhost:{proxy.port}"
        relay_log.write_text("", encoding="utf-8")
        with relay_log.open("wb") as output:
            relay_process = subprocess.Popen(
                [
                    str(relay_binary),
                    "serve",
                    str(relay_data),
                    relay_origin,
                    str(relay_port),
                ],
                env=env,
                cwd=root,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
        base.wait_port(relay_port, relay_process, relay_log)
        base.step(f"Relay listening on loopback HTTP {relay_port}")

        relay = base.Client(
            https=True,
            port=proxy.port,
            host=f"localhost:{proxy.port}",
            origin=relay_origin,
            server_name="localhost",
            context=tls.client_context(),
        )

        # Relay account registration and password login.
        registered = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD, "invite": invite},
        ).json()
        assert registered.get("ok") is True, "Relay registration failed"
        logged_in = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD},
        ).json()
        assert logged_in.get("ok") is True, "Relay password login failed"
        me = relay.request("GET", "/api/me").json()
        assert me.get("name") == ACCOUNT and me.get("admin") is True, me
        evidence_lines.append("relay_password_registration_and_login=ok")
        base.step("Relay account registration and password login passed")

        # Start and pair both Hosts.
        for key in ("a", "b"):
            host = hosts[key]
            process, direct, token = configure_host(
                host_binary,
                host["env"],
                host["data"],
                host["workspace"],
                host["label"],
                process_logs / f"host-{key}.log",
            )
            host_processes[key] = process
            host["direct"] = direct
            host["csrf"] = token
            before = direct.request("GET", "/api/remote/device").json()
            assert before.get("device") is None, (host["label"], before)
            host["device_id"] = pair_host(
                relay, direct, token, relay_origin, host["name"]
            )
            base.step(f"{host['label']} paired")

        for key in ("a", "b"):
            wait_online(relay, hosts[key]["device_id"], hosts[key]["label"])
        evidence_lines.append(f"paired_and_online_hosts={len(hosts)}")
        base.step("Both Hosts are approved and online at the Relay")

        check_grant_revocation(hosts["a"], hosts["b"], grant_source)
        evidence_lines.append("legacy_grant_http_revoke_isolated_and_idempotent=ok")
        check_shared_workspaces(hosts["a"], hosts["b"])
        evidence_lines.append("remote_workspace_publish_withdraw_reopen=ok")
        base.step("Workspace sharing, peer directory and stable identity passed")

        # Each Host has its own direct content, independent of Relay.
        for key in ("a", "b"):
            host = hosts[key]
            data = host["direct"].request("GET", "/api/host/workspaces").json()
            labels = [
                row.get("label") for row in data.get("data", {}).get("workspaces", [])
            ]
            assert host["label"] in labels, (host["label"], labels)
            other = LABEL_B if host["label"] == LABEL_A else LABEL_A
            assert other not in labels, (host["label"], "shared workspace catalog", labels)
        evidence_lines.append("per_host_workspace_content=distinct")
        base.step("Each Host serves its own workspace content")

        # Claim both browser sessions.  This is the path-based flow: no device
        # hostname is used anywhere.
        session_a, claim_a = open_and_claim(
            relay, hosts["a"]["device_id"], label=LABEL_A
        )
        session_b, claim_b = open_and_claim(
            relay, hosts["b"]["device_id"], label=LABEL_B
        )
        evidence_lines.append("path_ticket_claim=ok")
        evidence_lines.append("per_device_cookies=distinct")
        assert session_a.device_cookie != session_b.device_cookie
        assert session_a.view != session_b.view
        base.step("Path-based ticket claim produced two independent device cookies")

        # Trusted application page before login.
        login_html = assert_application_page(session_a, "/login")
        assert "<title>" in login_html.lower(), "login page is not HTML"
        evidence_lines.append("application_page_marker=/login")
        base.step("Host login page carries x-astrion-application-page: 1")

        # Host login over the Relay bridge.
        session_a.csrf = login_host(session_a)
        session_b.csrf = login_host(session_b)
        evidence_lines.append("host_password_login_over_relay=ok")
        base.step("Both Host passwords were accepted through the Relay bridge")

        # Authenticated application page and home redirect.
        redirect = host_http(session_a, "/")
        assert redirect.header("x-astrion-host-status") == "302", (
            "Host root did not redirect",
            redirect.header("x-astrion-host-status"),
        )
        assert redirect.header("x-astrion-host-location") == "/new", (
            "Host root redirect changed",
            redirect.header("x-astrion-host-location"),
        )
        page_html = assert_application_page(session_a, "/new")
        assert "/static/dist/" in page_html, "built page has no static references"
        evidence_lines.append("application_page_marker=/new")
        evidence_lines.append("host_root_redirect=/new")
        base.step("Authenticated /new is marked as a trusted application page")

        # Each browser sees only its own Host content and device identity.
        assert_workspace_content(session_a, LABEL_A)
        assert_workspace_content(session_b, LABEL_B)
        evidence_lines.append("web_workspace_isolation=ok")
        base.step("Both Web sessions read their own Host content only")

        # Resource grant, CSS rewrite and cross-device denial.
        js_rel, css_rel, scripts, styles = assert_resource_grant(
            relay,
            session_a,
            session_b.device_id,
            static,
        )
        evidence_lines.append(f"built_startup_burst={scripts} JS + {styles} CSS, status/MIME/body/CORS verified")
        evidence_lines.append("asset_grant=ok")
        evidence_lines.append(f"asset_js={js_rel}")
        if css_rel:
            evidence_lines.append(f"asset_css={css_rel}")
            evidence_lines.append("asset_root_relative_rewrite=ok")
        evidence_lines.append("cross_device_asset_token=denied")
        base.step("Built assets loaded without cookies; cross-device token denied")

        # Cookie and view/window constraints.
        assert_cookie_and_view_constraints(relay, session_a, session_b.device_id)
        evidence_lines.append("two_cookie_requirement=ok")
        evidence_lines.append("missing_or_wrong_view_marker=denied")
        evidence_lines.append("missing_or_wrong_window_bookmark=denied")
        evidence_lines.append("cross_device_context=denied")
        base.step("Two-cookie and view/window constraints were all enforced")

        # Device A logs out; device B remains alive.
        logout_host(session_a)
        expect_status(
            session_b.client,
            "GET",
            f"/d/{session_b.device_id}/.astrion/http?path="
            + quote("/api/session-status", safe=""),
            expected=200,
            headers={
                "X-Astrion-View": VIEW_MARKER,
                "X-Astrion-Window": session_b.view,
                "Sec-Fetch-Site": "same-origin",
            },
        )
        evidence_lines.append("device_a_logout=ok")
        evidence_lines.append("device_b_after_a_logout=ok")
        base.step("Device A logout did not disturb device B")

        # Device B logs out.
        logout_host(session_b)
        evidence_lines.append("device_b_logout=ok")
        base.step("Device B logout cleared its own session")

        # Fresh sessions for the revocation half.
        session_a, _ = open_and_claim(relay, hosts["a"]["device_id"], label=LABEL_A)
        session_b, _ = open_and_claim(relay, hosts["b"]["device_id"], label=LABEL_B)
        session_a.csrf = login_host(session_a)
        session_b.csrf = login_host(session_b)
        base.step("Fresh Web sessions logged in for the revocation checks")

        revoked = relay.request(
            "POST", f"/api/devices/{hosts['a']['device_id']}/revoke", {}
        ).json()
        assert revoked.get("ok") is True, revoked
        expect_status(
            session_a.client,
            "GET",
            f"/d/{session_a.device_id}/.astrion/http?path="
            + quote("/api/session-status", safe=""),
            expected=403,
            headers={
                "X-Astrion-View": VIEW_MARKER,
                "X-Astrion-Window": session_a.view,
                "Sec-Fetch-Site": "same-origin",
            },
        )
        assert (
            session_b.client.request(
                "GET",
                f"/d/{session_b.device_id}/.astrion/http?path="
                + quote("/api/session-status", safe=""),
                headers={
                    "X-Astrion-View": VIEW_MARKER,
                    "X-Astrion-Window": session_b.view,
                    "Sec-Fetch-Site": "same-origin",
                },
            ).status
            == 200
        )
        evidence_lines.append("device_a_revoke=ok")
        evidence_lines.append("device_b_after_a_revoke=ok")
        base.step("Revoking device A invalidated only device A")

        revoked_b = relay.request(
            "POST", f"/api/devices/{hosts['b']['device_id']}/revoke", {}
        ).json()
        assert revoked_b.get("ok") is True, revoked_b
        expect_status(
            session_b.client,
            "GET",
            f"/d/{session_b.device_id}/.astrion/http?path="
            + quote("/api/session-status", safe=""),
            expected=403,
            headers={
                "X-Astrion-View": VIEW_MARKER,
                "X-Astrion-Window": session_b.view,
                "Sec-Fetch-Site": "same-origin",
            },
        )
        devices = relay.request("GET", "/api/me").json().get("devices", [])
        assert devices == [], devices
        evidence_lines.append("device_b_revoke=ok")
        base.step("Revoking device B invalidated the last Web session")

        # A revoked device cannot open a new ticket either.
        expect_status(
            relay,
            "POST",
            f"/api/devices/{hosts['a']['device_id']}/open",
            expected=403,
            payload={},
        )
        evidence_lines.append("revoked_device_ticket=denied")
        base.step("A revoked device cannot obtain a new ticket")

        account_logout = relay.request("POST", "/api/account/logout", {}).json()
        assert account_logout.get("ok") is True, account_logout
        expect_status(relay, "GET", "/api/me", expected=401)
        evidence_lines.append("relay_account_logout=ok")
        base.step("Relay account logout passed")
    finally:
        for key, process in host_processes.items():
            base.stop_process(
                process, process_logs / f"host-{key}.log", f"Host {key.upper()}"
            )
        if relay_process is not None:
            base.stop_process(relay_process, relay_log, "Relay")
        if proxy is not None:
            proxy.close()
        for pid, label, log in base.LEFTOVER_PROCESSES:
            print(
                f"cleanup required: {label} pid {pid} is still running; log: {log}",
                flush=True,
            )

    report = ["Astrion Remote path-based HTTP E2E: PASS"] + evidence_lines
    if evidence is not None:
        evidence.parent.mkdir(parents=True, exist_ok=True)
        evidence.write_text("\n".join(report) + "\n", encoding="utf-8")
    return report


def self_check() -> None:
    """Validate the HTTPS proxy/client plumbing without any Rust process."""
    base.self_check()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--keep",
        action="store_true",
        help="keep the isolated temporary directory even after success",
    )
    parser.add_argument(
        "--self-check",
        action="store_true",
        help="only validate the isolated CA/proxy/client plumbing",
    )
    parser.add_argument(
        "--evidence",
        type=Path,
        default=None,
        help="write a sanitized PASS report to this path",
    )
    args = parser.parse_args()
    if args.self_check:
        self_check()
        return 0

    TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-http-e2e-", dir=TMP_ROOT))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        report = run_acceptance(root, evidence=args.evidence)
    except Exception:
        keep = True
        print(f"\nFAILED; isolated root kept for inspection: {root}", file=sys.stderr, flush=True)
        traceback.print_exc()
        return 1
    finally:
        if base.LEFTOVER_PROCESSES:
            keep = True
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)
            for pid, label, _log in base.LEFTOVER_PROCESSES:
                print(f"  stop {label}: kill -TERM {pid}", flush=True)

    print("\n".join(report), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
