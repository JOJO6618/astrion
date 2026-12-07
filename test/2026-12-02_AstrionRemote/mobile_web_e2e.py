#!/usr/bin/env python3
"""Isolated end-to-end acceptance for Astrion Remote mobile Web access.

What this exercises, using the production Rust Host and Relay binaries:

* a private test CA and TLS certificate (localhost and *.localhost);
* a loopback-only HTTPS reverse proxy that preserves the Host header, so the
  Relay can keep its HTTPS origin while listening on plain loopback HTTP;
* Relay account registration, password login, enrollment, approval and revoke;
* the Host's browser CSRF login plus ``GET/POST /api/remote/device[/pair]``;
* the Relay browser ticket, ``/.astrion/claim`` and the <device>.localhost
  subdomain forwarding real Host routes;
* a Host password login and a CSRF rejection over that forwarded channel;
* with ``--desktop-host``, the real ``ASTRION_DESKTOP_VERSION`` parent marker:
  the direct loopback browser is passwordless while the paired Web origin still
  requires the Host password;
* one static resource larger than 256 KiB;
* a plain-text task through a local fake model, a disconnected phone client,
  and recovery of the same conversation/task IDs in a new browser ticket;
* Relay revoke/logout and the Host's local forget.

Everything runs from one temporary directory: HOME, DEPLOY_CONFIG_DIR,
ASTRION_DATA_ROOT, DATA_DIR, LOGS_DIR, the workspace and both databases.
Only loopback sockets are used; no personal credentials or external services
are touched.  ``--self-check`` validates the CA/proxy/SNI plumbing without any
Rust binary.  Release binaries in this worktree are preferred over debug
builds; ``ASTRION_HEADLESS_BIN`` and ``ASTRION_RELAY_BIN`` override both.

Usage::

    python3 -B test/2026-12-02_AstrionRemote/mobile_web_e2e.py
    python3 -B test/2026-12-02_AstrionRemote/mobile_web_e2e.py --keep
    python3 -B test/2026-12-02_AstrionRemote/mobile_web_e2e.py --self-check
    python3 -B test/2026-12-02_AstrionRemote/mobile_web_e2e.py --desktop-host
    python3 -B test/2026-12-02_AstrionRemote/mobile_web_e2e.py \\
        --browser-check test/2026-12-02_AstrionRemote/browser_reopen.mjs
"""
from __future__ import annotations

import argparse
import http.client
import json
import os
import re
import secrets
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from collections.abc import Callable
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

HERE = Path(__file__).resolve()
ROOT = HERE.parents[2]

MODEL_KEY = "mobile-e2e"
MODEL_REPLY = "Mobile web fixture reply: the task survived the disconnected client."
MESSAGE = "Astrion mobile web recovery probe"
ACCOUNT = "mobile-e2e-owner"
HOST_NAME = "mobile-e2e-host"
PASSWORD = "mobile-web-e2e-" + secrets.token_urlsafe(12)

# The debug Relay hashes account passwords with scrypt log_n=17 (N=131072),
# while the Host uses log_n=15.  In an unoptimised build one Relay password
# hash can exceed 50 seconds, so the test proxy must wait much longer than a
# normal HTTP request; this is a fixture tolerance, not a product change.
UPSTREAM_TIMEOUT = 300.0
CLIENT_TIMEOUT = UPSTREAM_TIMEOUT + 10.0

# The fixture must not inherit a desktop identity from the caller.  Only the
# --desktop-host Host process opts in, and it deliberately omits the browser
# bridge descriptor so DesktopBrowser::from_parent follows its no-bridge path.
DESKTOP_ENV_KEYS = (
    "ASTRION_DESKTOP_VERSION",
    "ASTRION_DESKTOP_BROWSER_TOKEN_FD",
    "ASTRION_DESKTOP_BRIDGE_PORT",
)

# These headers are meaningful to the TLS terminator only; everything else is
# copied to the Relay without rewriting the Host header.
HOP_HEADERS = {
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "content-length",
}

_step_started = time.monotonic()
LEFTOVER_PROCESSES: list[tuple[int, str, Path]] = []


def step(message: str) -> None:
    elapsed = time.monotonic() - _step_started
    print(f"[{elapsed:6.1f}s] {message}", flush=True)


def wait_for(label: str, read, *, timeout: float = 40.0, interval: float = 0.2):
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        try:
            value = read()
        except AssertionError:
            raise
        except Exception as error:  # transient connection during startup
            last = error
        else:
            if value:
                return value
        time.sleep(interval)
    detail = f" (last error: {last})" if last else ""
    raise AssertionError(f"timed out after {timeout:.0f}s waiting for {label}{detail}")


# ---------------------------------------------------------------------------
# TLS material


class TlsAuthority:
    """A throwaway CA plus a localhost certificate reissued after pairing."""

    def __init__(self, directory: Path):
        self.directory = directory
        self.directory.mkdir(parents=True, exist_ok=True)
        self.ca_cert = self.directory / "ca.pem"
        self.ca_key = self.directory / "ca.key"
        self.server_cert = self.directory / "server.pem"
        self.server_key = self.directory / "server.key"
        self._write_ca()
        self.issue()

    @staticmethod
    def _openssl() -> str:
        value = os.environ.get("OPENSSL")
        if value:
            return value
        found = shutil.which("openssl")
        if not found:
            raise RuntimeError("openssl is required to create the isolated test certificate")
        return found

    def _run(self, args: list[str]) -> None:
        result = subprocess.run(
            [self._openssl(), *args],
            cwd=self.directory,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=60,
        )
        if result.returncode != 0:
            raise AssertionError(
                f"openssl {' '.join(args)} failed:\n{result.stdout}\n{result.stderr}"
            )

    def _write_ca(self) -> None:
        (self.directory / "ca.cnf").write_text(
            "[req]\n"
            "prompt=no\n"
            "distinguished_name=dn\n"
            "x509_extensions=v3_ca\n"
            "[dn]\n"
            "CN=Astrion Mobile Web E2E Test CA\n"
            "[v3_ca]\n"
            "basicConstraints=critical,CA:TRUE\n"
            "keyUsage=critical,keyCertSign,cRLSign\n"
            "subjectKeyIdentifier=hash\n"
            "authorityKeyIdentifier=keyid:always\n",
            encoding="utf-8",
        )
        self._run(
            [
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                "ca.key",
                "-out",
                "ca.pem",
                "-days",
                "2",
                "-sha256",
                "-config",
                "ca.cnf",
            ]
        )

    def issue(self, extra_hosts: tuple[str, ...] = ()) -> None:
        """Issue a fresh server certificate from the same CA.

        ``*.localhost`` covers ordinary device-subdomain clients; after the
        Relay has assigned a device ID we additionally embed the exact
        ``d-<id>.localhost`` name so no client has to depend on wildcard rules.
        """
        names = ["localhost", "*.localhost", *extra_hosts]
        (self.directory / "server-req.cnf").write_text(
            "[req]\n"
            "prompt=no\n"
            "distinguished_name=dn\n"
            "[dn]\n"
            "CN=localhost\n",
            encoding="utf-8",
        )
        san = ",".join(f"DNS:{name}" for name in names)
        (self.directory / "server-ext.cnf").write_text(
            "basicConstraints=critical,CA:FALSE\n"
            "keyUsage=critical,digitalSignature,keyEncipherment\n"
            "extendedKeyUsage=serverAuth\n"
            f"subjectAltName={san}\n",
            encoding="utf-8",
        )
        self._run(
            [
                "req",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                "server.key",
                "-out",
                "server.csr",
                "-config",
                "server-req.cnf",
            ]
        )
        self._run(
            [
                "x509",
                "-req",
                "-in",
                "server.csr",
                "-CA",
                "ca.pem",
                "-CAkey",
                "ca.key",
                "-CAcreateserial",
                "-out",
                "server.pem",
                "-days",
                "2",
                "-sha256",
                "-extfile",
                "server-ext.cnf",
            ]
        )

    def context(self) -> ssl.SSLContext:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.minimum_version = ssl.TLSVersion.TLSv1_2
        context.load_cert_chain(str(self.server_cert), str(self.server_key))
        return context

    def client_context(self) -> ssl.SSLContext:
        # Certificate and hostname verification stay on.  Only the private test
        # CA is trusted, and the Host receives the same file via
        # ASTRION_REMOTE_CA_FILE.
        return ssl.create_default_context(cafile=str(self.ca_cert))


# ---------------------------------------------------------------------------
# Loopback HTTPS reverse proxy


class _ProxyHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def _forward(self) -> None:
        length = int(self.headers.get("Content-Length") or "0")
        body = self.rfile.read(length) if length else b""
        # Keep a path-only request trace for the Android browser diagnostics.
        # Never record cookie/credential values.
        proxy = self.server.proxy
        records = getattr(proxy, "request_records", None)
        if records is not None:
            record = {
                "method": self.command,
                "path": self.path.split("?", 1)[0],
                "host": self.headers.get("Host", ""),
                "user_agent": self.headers.get("User-Agent", ""),
                "authenticated": bool(
                    self.headers.get("Cookie") or self.headers.get("Authorization")
                ),
                "time": time.time(),
            }
            with proxy.request_lock:
                records.append(record)
        headers: dict[str, str] = {}
        for name, value in self.headers.items():
            if name.lower() in HOP_HEADERS or name.lower() == "host":
                continue
            headers[name] = value
        # Preserve the externally visible Host header exactly: the Relay uses
        # it to route between its own origin and per-device subdomains.
        headers["Host"] = self.headers.get("Host", "")
        headers["Connection"] = "close"
        connection = http.client.HTTPConnection(
            "127.0.0.1", self.server.upstream_port, timeout=UPSTREAM_TIMEOUT
        )
        stage = "connect"
        started = time.monotonic()
        try:
            # Split connect/send/headers/body so a 502 reports which phase
            # failed and how long it waited, without logging request contents.
            connection.connect()
            stage = "send"
            connection.request(self.command, self.path, body=body, headers=headers)
            stage = "response-headers"
            response = connection.getresponse()
            if records is not None:
                with proxy.request_lock:
                    record["status"] = response.status
            stage = "response-body"
            payload = response.read()
            self.send_response(response.status)
            for name, value in response.getheaders():
                if name.lower() in HOP_HEADERS:
                    continue
                self.send_header(name, value)
            if response.status not in (204, 304):
                self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(payload)
        except Exception as error:  # noqa: BLE001 - report proxy failures locally
            elapsed = time.monotonic() - started
            errno = getattr(error, "errno", None)
            print(
                "proxy upstream failure: "
                f"stage={stage} type={type(error).__name__} errno={errno} "
                f"upstream=127.0.0.1:{self.server.upstream_port} "
                f"elapsed={elapsed:.1f}s method={self.command} path={self.path}",
                file=sys.stderr,
                flush=True,
            )
            try:
                self.send_error(
                    502,
                    "isolated HTTPS proxy failed at "
                    f"{stage}: {type(error).__name__}",
                )
            except Exception:
                pass
        finally:
            connection.close()

    do_GET = _forward
    do_HEAD = _forward
    do_POST = _forward
    do_PUT = _forward
    do_PATCH = _forward
    do_DELETE = _forward
    do_OPTIONS = _forward

    def log_message(self, *_args) -> None:
        pass


class _TlsProxyServer(ThreadingHTTPServer):
    daemon_threads = True

    def get_request(self):
        sock, address = super().get_request()
        sock.settimeout(CLIENT_TIMEOUT)
        try:
            tls = self.proxy.context.wrap_socket(sock, server_side=True)
        except Exception:
            sock.close()
            raise
        return tls, address


class _TlsProxyServer6(_TlsProxyServer):
    address_family = socket.AF_INET6

    def server_bind(self):
        self.socket.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
        super().server_bind()


class TlsProxy:
    """HTTPS on 127.0.0.1 and ::1, plain HTTP to the Relay on loopback."""

    def __init__(self, authority: TlsAuthority, upstream_port: int):
        self.authority = authority
        self.upstream_port = upstream_port
        self.context = authority.context()
        # Path-only trace used by the Android browser test on failure.  Values
        # of cookies and Authorization headers are deliberately not stored.
        self.request_records: list[dict] = []
        self.request_lock = threading.Lock()
        self.httpd4 = _TlsProxyServer(("127.0.0.1", 0), _ProxyHandler)
        self.port = self.httpd4.server_address[1]
        self.httpd6 = _TlsProxyServer6(("::1", self.port), _ProxyHandler)
        for server in (self.httpd4, self.httpd6):
            server.proxy = self
            server.upstream_port = upstream_port
        self.threads = [
            threading.Thread(target=server.serve_forever, daemon=True)
            for server in (self.httpd4, self.httpd6)
        ]

    def start(self) -> None:
        for thread in self.threads:
            thread.start()

    def reload(self) -> None:
        # New TLS handshakes use the newly issued certificate; established
        # Host connections and the trusted CA remain untouched.
        self.context = self.authority.context()

    def clone_context(self) -> ssl.SSLContext:
        return self.authority.client_context()

    def requests(self) -> list[dict]:
        with self.request_lock:
            return [record.copy() for record in self.request_records]

    def close(self) -> None:
        for server in (self.httpd4, self.httpd6):
            try:
                server.shutdown()
            except Exception:
                pass
            try:
                server.server_close()
            except Exception:
                pass


# ---------------------------------------------------------------------------
# TLS-pinned test client


class CookieJar:
    def __init__(self) -> None:
        self.values: dict[str, str] = {}

    def update(self, headers: list[tuple[str, str]]) -> None:
        for name, value in headers:
            if name.lower() != "set-cookie":
                continue
            first = value.split(";", 1)[0].strip()
            if "=" not in first:
                continue
            key, token = first.split("=", 1)
            if not token or "max-age=0" in value.lower():
                self.pop(key)
            else:
                self.values[key] = token

    def pop(self, key: str) -> None:
        self.values.pop(key, None)

    def header(self) -> str | None:
        if not self.values:
            return None
        return "; ".join(f"{key}={value}" for key, value in self.values.items())

    def get(self, key: str) -> str | None:
        return self.values.get(key)

    def copy(self) -> "CookieJar":
        other = CookieJar()
        other.values = dict(self.values)
        return other


class _PinnedConnection(http.client.HTTPConnection):
    """Connect to loopback but verify the certificate for a chosen name."""

    def __init__(self, port: int, server_name: str, context: ssl.SSLContext, timeout: float):
        super().__init__("127.0.0.1", port, timeout=timeout)
        self._server_name = server_name
        self._ssl_context = context

    def connect(self) -> None:
        raw = socket.create_connection((self.host, self.port), self.timeout)
        self.sock = self._ssl_context.wrap_socket(raw, server_hostname=self._server_name)


class Response:
    def __init__(self, status: int, headers: list[tuple[str, str]], body: bytes):
        self.status = status
        self.headers = headers
        self.body = body

    def header(self, name: str) -> str | None:
        name = name.lower()
        for key, value in self.headers:
            if key == name:
                return value
        return None

    def json(self):
        if not self.body:
            raise AssertionError(f"HTTP {self.status} returned an empty body")
        try:
            return json.loads(self.body)
        except json.JSONDecodeError as error:
            raise AssertionError(
                f"HTTP {self.status} returned non-JSON ({len(self.body)} bytes)"
            ) from error


def safe_detail(raw: bytes) -> str:
    """Surface status/error fields without echoing cookies, tokens or ticket URLs."""
    try:
        value = json.loads(raw)
    except json.JSONDecodeError:
        return f"body omitted ({len(raw)} bytes)"
    if not isinstance(value, dict):
        return f"body omitted ({len(raw)} bytes)"
    safe = {
        key: value[key]
        for key in ("success", "error", "message", "code", "status")
        if isinstance(value.get(key), (str, bool, int))
    }
    return json.dumps(safe, ensure_ascii=False)[:500] if safe else f"body omitted ({len(raw)} bytes)"


class Client:
    def __init__(
        self,
        *,
        https: bool,
        port: int,
        host: str,
        origin: str,
        jar: CookieJar | None = None,
        server_name: str | None = None,
        context: ssl.SSLContext | None = None,
    ):
        self.https = https
        self.port = port
        self.host = host
        self.origin = origin
        self.jar = jar or CookieJar()
        self.server_name = server_name
        self.context = context

    def request(
        self,
        method: str,
        path: str,
        payload=None,
        *,
        headers: dict[str, str] | None = None,
        expected: tuple[int, ...] = (200,),
        timeout: float = CLIENT_TIMEOUT,
        send_origin: bool = True,
    ) -> Response:
        sent = {
            "Host": self.host,
            "Accept": "application/json",
            "Connection": "close",
            "User-Agent": "astrion-mobile-web-e2e",
        }
        cookie = self.jar.header()
        if cookie:
            sent["Cookie"] = cookie
        if send_origin and method not in ("GET", "HEAD", "OPTIONS"):
            sent["Origin"] = self.origin
        body = None
        if payload is not None:
            body = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
            sent["Content-Type"] = "application/json"
        if headers:
            sent.update(headers)
        if self.https:
            if not self.server_name or not self.context:
                raise AssertionError("HTTPS clients require a server name and context")
            connection = _PinnedConnection(self.port, self.server_name, self.context, timeout)
        else:
            connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=timeout)
        try:
            connection.request(method, path, body=body, headers=sent)
            response = connection.getresponse()
            raw = response.read()
            received = [(key.lower(), value) for key, value in response.getheaders()]
        finally:
            connection.close()
        self.jar.update(received)
        result = Response(response.status, received, raw)
        if response.status not in expected:
            raise AssertionError(
                f"{method} {path} -> HTTP {response.status} (expected {expected}): "
                f"{safe_detail(raw)}"
            )
        return result


# ---------------------------------------------------------------------------
# Fake model fixture
#
# The repository already keeps a deterministic SSE provider fixture in
# test/2026-11-26_RustChat交接/handoff_http.py.  Reuse its response writer and
# only add the gate this acceptance needs: hold the plain-text task open, drop
# the phone session, then let the Host finish in the background.
sys.path.insert(0, str(ROOT / "test" / "2026-11-26_RustChat交接"))
sys.path.insert(0, str(ROOT / "test" / "2026-11-24_Rust后端"))
from handoff_http import Provider as _SseProvider  # noqa: E402
from instance_lock_e2e import fixture_environment  # noqa: E402


class FixtureModel(_SseProvider):
    def do_POST(self) -> None:
        length = int(self.headers.get("Content-Length") or "0")
        raw = self.rfile.read(length) if length else b"{}"
        try:
            body = json.loads(raw)
        except json.JSONDecodeError:
            body = {"raw": raw.decode("utf-8", "replace")}
        if self.server.held_message in json.dumps(body, ensure_ascii=False):
            self.server.task_arrived.set()
            if not self.server.phone_disconnected.wait(self.server.disconnect_timeout):
                self.server.disconnect_wait_expired.set()
                self.send_error(400, "Test phone did not disconnect before the deadline")
                return
        try:
            self.answer(self.server.reply)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *_args) -> None:
        pass


class FixtureModelServer(ThreadingHTTPServer):
    daemon_threads = True

    def hold_reply(self, message: str, reply: str, *, timeout: float = 30) -> None:
        self.held_message = message
        self.reply = reply
        self.disconnect_timeout = timeout
        self.task_arrived = threading.Event()
        self.phone_disconnected = threading.Event()
        self.disconnect_wait_expired = threading.Event()


# ---------------------------------------------------------------------------
# Process / environment helpers


def locate_binary(env_name: str, file_name: str, *, required: bool = True) -> Path | None:
    candidates: list[Path] = []
    configured = os.environ.get(env_name)
    if configured:
        candidates.append(Path(configured))
    if file_name == "astrion-relay":
        # The Relay side of the remote-workspace protocol changes together
        # with the Host.  The release binary can be older than the debug Host
        # and then lacks the device-directory API the Host now requires, so
        # test fixtures prefer the freshly built debug Relay.
        candidates.extend(
            [
                ROOT / "backend-rust" / "target" / "debug" / file_name,
                ROOT / "backend-rust" / "target" / "release" / file_name,
            ]
        )
    else:
        candidates.extend(
            [
                # Prefer the optimised binary for ordinary test Hosts.  The
                # debug Relay uses scrypt log_n=17 for account passwords,
                # which is slow enough in an unoptimised build to exceed
                # ordinary request timeouts; that case is handled above now
                # that the protocol requires the debug Relay.
                ROOT / "backend-rust" / "target" / "release" / file_name,
                ROOT / "backend-rust" / "target" / "debug" / file_name,
            ]
        )
    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate
    if required:
        raise AssertionError(
            f"cannot find {file_name}; build it or set {env_name} (looked at "
            + ", ".join(str(candidate) for candidate in candidates)
            + ")"
        )
    return None


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_port(port: int, process: subprocess.Popen, log: Path, timeout: float = 30) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise AssertionError(
                f"process exited with {process.returncode} while waiting for port {port}:\n"
                + tail(log)
            )
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.25):
                return
        except OSError:
            time.sleep(0.05)
    raise AssertionError(f"port {port} did not open:\n{tail(log)}")


def tail(path: Path, limit: int = 5000) -> str:
    try:
        data = path.read_text(errors="replace")
    except OSError:
        return "<no log>"
    return data[-limit:]


def write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def stop_process(process: subprocess.Popen, log: Path, label: str) -> None:
    if process.poll() is not None:
        return
    try:
        if process.stdin:
            process.stdin.close()
    except Exception:
        pass
    try:
        process.wait(timeout=20)
        return
    except subprocess.TimeoutExpired:
        pass
    try:
        process.terminate()
    except PermissionError:
        # This sandbox denies signals even to our own children.  Record the
        # exact PID so the caller can stop it with a normal signal under the
        # master's one-shot permission; do not try to bypass the sandbox.
        LEFTOVER_PROCESSES.append((process.pid, label, log))
        return
    try:
        process.wait(timeout=8)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=8)
    if process.poll() not in (0, -15, -9, 1):
        print(f"warning: {label} exited with {process.returncode}\n{tail(log)}", flush=True)


# ---------------------------------------------------------------------------
# The acceptance run


def static_content_type(path: Path) -> str:
    """Mirror Host static_file.rs for the extension actually selected."""
    return {
        ".html": "text/html; charset=utf-8",
        ".css": "text/css; charset=utf-8",
        ".js": "text/javascript; charset=utf-8",
        ".mjs": "text/javascript; charset=utf-8",
        ".txt": "text/plain; charset=utf-8",
        ".json": "application/json",
        ".map": "application/json",
        ".wasm": "application/wasm",
        ".svg": "image/svg+xml",
        ".ico": "image/vnd.microsoft.icon",
        ".gif": "image/gif",
        ".png": "image/png",
        ".jpg": "image/jpeg",
        ".jpeg": "image/jpeg",
        ".webp": "image/webp",
        ".avif": "image/avif",
        ".woff": "font/woff",
        ".woff2": "font/woff2",
        ".otf": "font/otf",
        ".ttf": "font/ttf",
        ".mp3": "audio/mpeg",
        ".ogg": "audio/ogg",
        ".wav": "audio/wav",
        ".mp4": "video/mp4",
        ".webm": "video/webm",
    }.get(path.suffix.lower(), "application/octet-stream")


def large_static(static: Path) -> tuple[Path, bytes]:
    """Select a large resource from the same tree served by this Host."""
    preferred = static / "logo" / "CE1A1E3CA33E0D437557D3EF099D88F8.png"
    if preferred.is_file() and preferred.stat().st_size > 256 * 1024:
        return preferred, preferred.read_bytes()
    candidates = sorted(
        (
            path
            for path in static.rglob("*")
            if path.is_file() and path.stat().st_size > 256 * 1024
        ),
        key=lambda path: path.stat().st_size,
        reverse=True,
    )
    if not candidates:
        raise AssertionError("static/ has no file larger than 256 KiB for the transfer check")
    return candidates[0], candidates[0].read_bytes()


def reject_empty_host_password(client: Client, token: str, label: str) -> None:
    """Prove an empty password is refused with a valid CSRF challenge."""
    rejected = client.request(
        "POST",
        "/host-login",
        {"password": ""},
        headers={"X-CSRF-Token": token},
        expected=(401,),
    ).json()
    assert "password" in str(rejected.get("error", "")).lower(), rejected
    session = client.request("GET", "/api/session-status").json()
    assert session.get("logged_in") is False, session
    step(f"{label} rejected an empty Host password with valid CSRF")


def browser_login(
    client: Client,
    password: str | None,
    *,
    reject_empty: bool = False,
    label: str = "Host",
) -> str:
    """Host browser login; returns the post-rotation CSRF token.

    ``password=None`` deliberately sends no password and is used to prove the
    desktop direct-loopback exemption.  ``reject_empty`` first proves the same
    challenge refuses an empty string before the real password is accepted.
    """
    token = client.request("GET", "/api/csrf-token").json()["token"]
    if reject_empty:
        reject_empty_host_password(client, token, label)
    result = client.request(
        "POST",
        "/host-login",
        {} if password is None else {"password": password},
        headers={"X-CSRF-Token": token},
        expected=(200,),
    ).json()
    assert result.get("success") is True, result
    # The session cookie rotates on login; read the new CSRF token from the
    # authenticated session instead of reusing the challenge token.
    return client.request("GET", "/api/csrf-token").json()["token"]


def assert_password_settings(client: Client, *, desktop: bool, label: str) -> None:
    """Check the real /api/host-password management response for this mode."""
    status = client.request("GET", "/api/host-password").json()
    assert status.get("success") is True, status
    if desktop:
        assert status.get("applicable") is False, status
        step(f"{label} password settings are not applicable in desktop mode")
    else:
        assert status.get("applicable") is True, status
        assert status.get("enabled") is True, status
        step(f"{label} password settings keep the normal web behavior")


def claim_ticket(
    relay: Client,
    device_id: str,
    proxy: TlsProxy,
    context: ssl.SSLContext,
    jar: CookieJar | None = None,
):
    ticket = relay.request(
        "POST", f"/api/devices/{device_id}/open", {}, expected=(200,)
    ).json()
    parsed = urlsplit(ticket["url"])
    expected_host = f"d-{device_id}.localhost:{proxy.port}"
    assert parsed.scheme == "https", "ticket is not HTTPS"
    assert parsed.netloc == expected_host, "ticket authority is not the device subdomain"
    assert parsed.path == "/.astrion/open", "ticket path changed"
    code = parsed.fragment
    assert len(code) == 43, "ticket code has an unexpected length"
    web = Client(
        https=True,
        port=proxy.port,
        host=expected_host,
        origin=f"https://{expected_host}",
        server_name=f"d-{device_id}.localhost",
        context=context,
        jar=jar,
    )
    claimed = web.request("POST", "/.astrion/claim", {"code": code}, expected=(200,)).json()
    assert claimed.get("ok") is True, "ticket claim was rejected"
    assert web.jar.get("__Host-astrion_web"), "claim did not set a Relay web session cookie"
    return web, claimed


def run_browser_check(
    script: Path,
    payload: dict,
    process_logs: Path,
    timeout: float,
) -> None:
    """Hand the live fixture to an optional Chromium reopen acceptance.

    The child receives synthetic credentials only on stdin, never through argv
    or the environment.  Its output goes to a private log so a browser console
    message cannot echo a ticket or cookie into this acceptance output.
    """
    node = shutil.which("node")
    if not node:
        raise AssertionError("node was not found in PATH for --browser-check")
    log = process_logs / "browser-check.log"
    command = [node, str(script)]
    child_env = {**os.environ, "ASTRION_E2E_ROOT": payload["e2e_root"]}
    for key in DESKTOP_ENV_KEYS:
        child_env.pop(key, None)
    completed = subprocess.run(
        command,
        input=json.dumps(payload, ensure_ascii=False),
        text=True,
        cwd=ROOT,
        env=child_env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=timeout,
    )
    log.write_text(completed.stdout or "", encoding="utf-8")
    if completed.returncode != 0:
        raise AssertionError(
            f"browser reopen check failed with exit {completed.returncode}; "
            f"output is in {log}"
        )
    step(f"Optional browser reopen check passed (output: {log})")


def run_acceptance(
    root: Path,
    *,
    browser_check: Path | None = None,
    browser_check_timeout: float = 240.0,
    browser_observer: Callable[[TlsProxy, dict, Client, FixtureModelServer], None] | None = None,
    desktop_host: bool = False,
) -> None:
    host_binary = locate_binary("ASTRION_HEADLESS_BIN", "astrion-headless")
    relay_binary = locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    step(f"Host binary: {host_binary}")
    step(f"Relay binary: {relay_binary}")
    step(f"Host web mode: {'desktop' if desktop_host else 'normal'}")

    process_logs = root / "process-logs"
    process_logs.mkdir(parents=True, exist_ok=True)

    # Reuse the established isolated-environment fixture (HOME, data roots,
    # deploy config, workspace) instead of maintaining a second copy of it.
    env = fixture_environment(root)
    # Never inherit a desktop shell identity from the caller.  This keeps the
    # normal Host and the host-password setup command genuinely non-desktop;
    # the --desktop-host branch adds the marker only to the Host launch env.
    for key in DESKTOP_ENV_KEYS:
        env.pop(key, None)
    assert "ASTRION_DESKTOP_VERSION" not in env
    deploy = Path(env["DEPLOY_CONFIG_DIR"])
    data = Path(env["DATA_DIR"])
    workspace = Path(env["HOST_PROJECT_PATH"])
    packaged_static = host_binary.parent / "static"
    static = packaged_static if (packaged_static / "index.html").is_file() else ROOT / "static"
    step(f"Host frontend: {static}")
    data.mkdir(parents=True, exist_ok=True)
    Path(env["LOGS_DIR"]).mkdir(parents=True, exist_ok=True)
    write_json(
        deploy / "host_workspaces.json",
        {
            "default_workspace_id": "default",
            "workspaces": [
                {"workspace_id": "default", "label": "Mobile E2E", "path": str(workspace)}
            ],
        },
    )
    write_json(data / "personalization.json", {"auto_generate_title": False})
    large_path, large_payload = large_static(static)
    large_type = static_content_type(large_path)
    # Host serves the static root under /static/{*filename}; without this
    # prefix /logo/<file> is a frontend route and returns 404.
    large_url = "/static/" + large_path.relative_to(static).as_posix()

    # The model fixture has to exist before the Host starts because both the
    # fixed endpoint and the catalog entry point at its port.
    fixture = FixtureModelServer(("127.0.0.1", 0), FixtureModel)
    fixture.hold_reply(MESSAGE, MODEL_REPLY)
    # The Android observer may arm a second gate after the first task is saved.
    fixture_thread = threading.Thread(target=fixture.serve_forever, daemon=True)
    fixture_thread.start()
    model_port = fixture.server_address[1]
    write_json(
        deploy / "custom_models.json",
        {
            "models": [
                {
                    "model_name": MODEL_KEY,
                    "model_id": MODEL_KEY + "-upstream",
                    "url": f"http://127.0.0.1:{model_port}/v1",
                    "apikey": "isolated-fixture-only",
                }
            ]
        },
    )

    tls = TlsAuthority(root / "tls")
    env.update(
        {
            "ASTRION_RESOURCE_ROOT": str(ROOT),
            "ASTRION_REMOTE_CA_FILE": str(tls.ca_cert),
            "NO_PROXY": "localhost,127.0.0.1,::1",
        }
    )
    assert env["ASTRION_REMOTE_CA_FILE"] == str(tls.ca_cert)

    relay_data = root / "relay-data"
    relay_log = process_logs / "relay.log"
    host_log = process_logs / "host.log"
    relay_proc = None
    host_proc = None
    proxy = None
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
            (line.strip() for line in reversed(bootstrap.stdout.splitlines()) if line.strip()),
            "",
        )
        assert len(invite) == 43, f"unexpected bootstrap invite: {invite!r}"

        relay_port = free_port()
        proxy = TlsProxy(tls, relay_port)
        proxy.start()
        relay_origin = f"https://localhost:{proxy.port}"
        relay_log.write_text("", encoding="utf-8")
        with relay_log.open("w") as output:
            relay_proc = subprocess.Popen(
                [str(relay_binary), "serve", str(relay_data), relay_origin, str(relay_port)],
                env=env,
                cwd=root,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
        wait_port(relay_port, relay_proc, relay_log)
        step(f"Relay listening on loopback HTTP {relay_port}, HTTPS origin {relay_origin}")

        # Host password is synthetic and scoped to this temporary data root.
        configured = subprocess.run(
            [
                str(host_binary),
                "host-password",
                "--data-dir",
                str(data),
                "--password",
                PASSWORD,
            ],
            env=env,
            cwd=root,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=120,
        )
        assert configured.returncode == 0, configured.stdout + configured.stderr
        assert (data / "host_auth.json").is_file(), "host-password did not write credentials"

        host_env = {**env, "ASTRION_DESKTOP_STOP_STDIN": "1"}
        if desktop_host:
            # The real flag used by the desktop launcher.  No browser bridge
            # descriptor is supplied: DesktopBrowser::from_parent must return
            # Ok(None) and the Host must still start normally.
            host_env["ASTRION_DESKTOP_VERSION"] = "mobile-e2e-desktop"
            assert "ASTRION_DESKTOP_BROWSER_TOKEN_FD" not in host_env
            assert "ASTRION_DESKTOP_BRIDGE_PORT" not in host_env
            step(
                "Desktop Host launch uses ASTRION_DESKTOP_VERSION with no "
                "browser bridge descriptor"
            )
        else:
            host_env.pop("ASTRION_DESKTOP_VERSION", None)

        host_log.write_text("", encoding="utf-8")
        with host_log.open("w") as output:
            host_proc = subprocess.Popen(
                [
                    str(host_binary),
                    "--port",
                    "0",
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
                    f"http://127.0.0.1:{model_port}/v1/chat/completions",
                    "--model",
                    MODEL_KEY,
                ],
                env=host_env,
                cwd=root,
                stdin=subprocess.PIPE,
                stdout=output,
                stderr=subprocess.STDOUT,
            )
        host_url = wait_for(
            "Host web listener",
            lambda: (
                match.group(0)
                if (
                    match := re.search(
                        r"Astrion Rust server listening on (127\.0\.0\.1:\d+)", tail(host_log)
                    )
                )
                else None
            ),
            timeout=30,
        )
        assert host_proc.poll() is None, tail(host_log)
        host_port = int(host_url.rsplit(":", 1)[1])
        step(
            f"Host listening on {host_url} (isolated data root, "
            f"{'desktop' if desktop_host else 'normal'} mode)"
        )

        client_context = tls.client_context()
        host = Client(
            https=False,
            port=host_port,
            host=f"127.0.0.1:{host_port}",
            origin=f"http://127.0.0.1:{host_port}",
        )
        relay = Client(
            https=True,
            port=proxy.port,
            host=f"localhost:{proxy.port}",
            origin=relay_origin,
            server_name="localhost",
            context=client_context,
        )

        # --- Direct Host browser CSRF login --------------------------------
        direct_mode = host.request("GET", "/api/host-mode-enabled").json()
        assert direct_mode.get("success") is True, direct_mode
        if desktop_host:
            assert direct_mode["password_required"] is False, direct_mode
            # The desktop parent flag is trusted for direct loopback only.
            host_token = browser_login(host, None, label="Desktop direct Host")
            step("Desktop direct Host login passed without a password")
        else:
            assert direct_mode["password_required"] is True, direct_mode
            host_token = browser_login(
                host, PASSWORD, reject_empty=True, label="Direct Host"
            )
            step("Normal direct Host login with CSRF passed")
        session = host.request("GET", "/api/session-status").json()
        assert session["logged_in"] is True, session
        assert_password_settings(host, desktop=desktop_host, label="Direct Host")

        before = host.request("GET", "/api/remote/device").json()
        assert before["success"] is True, before
        assert before["device"] is None, before
        step("Host reports no paired relay device")

        # --- Relay account registration and password login -----------------
        registered = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD, "invite": invite},
            expected=(200,),
        ).json()
        assert registered.get("ok") is True, registered
        logged_in = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD},
            expected=(200,),
        ).json()
        assert logged_in.get("ok") is True, logged_in
        profile = relay.request("GET", "/api/me").json()
        assert profile["name"] == ACCOUNT and profile["admin"] is True, profile
        step("Relay account registration and password login passed")

        enrollment = relay.request(
            "POST", "/api/enrollments", {}, expected=(200,)
        ).json()
        enrollment_code = enrollment["code"]
        assert len(enrollment_code) == 43, enrollment

        # --- Pair the Host through its browser-authenticated API -----------
        paired = host.request(
            "POST",
            "/api/remote/device/pair",
            {"relay": relay_origin, "name": HOST_NAME, "code": enrollment_code},
            headers={"X-CSRF-Token": host_token},
            expected=(200,),
        ).json()
        assert paired["success"] is True, paired
        device = paired["device"]
        assert isinstance(device, dict), paired
        device_id = device["id"]
        assert re.fullmatch(r"[0-9a-f]{32}", device_id), device
        assert device["relay"] == relay_origin, device
        assert device["name"] == HOST_NAME and device["role"] == "host", device
        assert len(device["fingerprint"]) == 43, device
        step(f"Host paired with Relay as {device_id}")

        # Add the exact device subdomain to the same CA's certificate before
        # the browser ticket is used.  *.localhost already covers it, but this
        # removes any client-side wildcard policy from the acceptance.
        tls.issue((f"d-{device_id}.localhost",))
        proxy.reload()
        step("TLS certificate reissued with the exact d-<id>.localhost SAN")

        snapshot = host.request("GET", "/api/remote/device").json()
        assert snapshot["device"]["id"] == device_id, snapshot

        # --- Relay approval and online heartbeat ---------------------------
        approved = relay.request(
            "POST", f"/api/devices/{device_id}/approve", {}, expected=(200,)
        ).json()
        assert approved.get("ok") is True, approved
        online = wait_for(
            "Relay online heartbeat",
            lambda: next(
                (
                    item
                    for item in relay.request("GET", "/api/me").json()["devices"]
                    if item["id"] == device_id and item["approved"] and item["online"]
                ),
                None,
            ),
            timeout=40,
        )
        assert online["kind"] == "host", online
        def observed_host_online():
            snapshot = host.request("GET", "/api/remote/device").json()
            return snapshot if snapshot.get("online") is True else None

        host_online = wait_for(
            "Host online status",
            observed_host_online,
            timeout=40,
        )
        assert host_online["device"]["id"] == device_id, host_online
        step("Relay approval and Host heartbeat online passed")

        # --- Browser ticket and device-subdomain forwarding ----------------
        web, opening = claim_ticket(relay, device_id, proxy, client_context)
        assert opening["resumed"] is False, "the first ticket must not be resumed"
        initial_view = opening["view"]

        host_mode = web.request("GET", "/api/host-mode-enabled").json()
        assert host_mode["success"] is True and host_mode["paired_browser"] is True, host_mode
        assert host_mode["password_required"] is True, host_mode
        unauthenticated = web.request("GET", "/api/session-status").json()
        assert unauthenticated["logged_in"] is False, unauthenticated
        step("Browser ticket claim and Host forwarding through the device subdomain passed")

        # --- Host password login over the relayed phone channel ------------
        # The paired web origin must still demand the password in desktop mode;
        # only the direct loopback parent gets the exemption.
        mobile_token = browser_login(
            web, PASSWORD, reject_empty=True, label="Paired web"
        )
        mobile_session = web.request("GET", "/api/session-status").json()
        assert mobile_session["logged_in"] is True, mobile_session
        assert_password_settings(web, desktop=desktop_host, label="Paired web")
        remote_snapshot = web.request("GET", "/api/remote/device").json()
        assert remote_snapshot["device"]["id"] == device_id, remote_snapshot
        step("Host password login and authenticated API through mobile Web passed")

        # A mutation without X-CSRF-Token must be rejected and must not end the
        # browser session.  /logout is intercepted by the Relay itself, so use
        # the Host's password-disable route as the CSRF canary.
        rejected = web.request(
            "POST",
            "/api/host-password/disable",
            {"password": PASSWORD},
            expected=(403,),
        ).json()
        assert "csrf" in str(rejected.get("error", "")).lower(), rejected
        still = web.request("GET", "/api/session-status").json()
        assert still["logged_in"] is True, still
        step("CSRF rejection on a forwarded Host mutation passed")

        # --- Built frontend pages and static resources ---------------------
        root_page = web.request("GET", "/", expected=(302,))
        assert root_page.header("location") == "/new", root_page.header("location")
        page = web.request("GET", "/new")
        assert (page.header("content-type") or "").startswith("text/html"), page.headers
        html = page.body.decode("utf-8", "replace")
        assert "<title>Astrion</title>" in html and "/static/dist/" in html
        assets = re.findall(r'(?:src|href)="(/static/dist/[^"?]+)', html)
        assert assets, "built page has no static/dist asset references"
        asset = web.request("GET", assets[0])
        assert asset.body, "built asset is empty"

        large = web.request("GET", large_url)
        assert len(large.body) == len(large_payload) > 256 * 1024, (
            len(large.body),
            len(large_payload),
        )
        assert large.body == large_payload, "large static body changed in transit"
        assert (large.header("content-type") or "").startswith(large_type), (
            large_url,
            large_type,
            large.header("content-type"),
        )
        step(
            f"Built page, {len(assets)} asset references and "
            f"{len(large.body)}-byte static transfer passed"
        )

        # --- Plain-text task, disconnect, and recovery ---------------------
        task_payload = {
            "first_submission_id": secrets.token_hex(16),
            "message": MESSAGE,
            "message_source": "user",
            "conversation_settings": {
                "model_key": MODEL_KEY,
                "run_mode": "fast",
                "thinking_mode": False,
                "reasoning_effort": None,
                "work_mode": "execute",
                "permission_mode": "approval",
                "execution_mode": "sandbox",
                "network_permission": "restricted",
            },
        }
        accepted = web.request(
            "POST",
            "/api/tasks?workspace_id=default",
            task_payload,
            headers={"X-CSRF-Token": mobile_token},
            expected=(202,),
        ).json()
        assert accepted["success"] is True, accepted
        task_data = accepted["data"]
        conversation_id = task_data["conversation_id"]
        task_id = task_data["task_id"]
        assert conversation_id and task_id, accepted

        assert fixture.task_arrived.wait(25), "model did not receive the plain-text task"
        running = web.request(
            "GET", f"/api/tasks/{task_id}?workspace_id=default"
        ).json()["data"]
        assert running["status"] not in ("succeeded", "failed", "cancelled"), running

        # Kill the phone: every request above used Connection: close, so no
        # phone connection is left open.  Keep both device cookies, stop all
        # phone polling, and release the fake model independently of the
        # browser.  No /logout here: the Host session must survive the kill.
        live_jar = web.jar.copy()
        stale_jar = web.jar.copy()
        web = None
        killed_at = time.time()
        step(f"Phone client killed while task {task_id} was running; cookies retained")
        fixture.phone_disconnected.set()

        # While the phone is gone, the original direct Host client proves the
        # task really finished.  No request in this block goes through Relay or
        # the device origin.
        def observed_terminal():
            state = host.request(
                "GET", f"/api/tasks/{task_id}?workspace_id=default"
            ).json()["data"]
            if state.get("status") in ("succeeded", "failed", "cancelled"):
                return state
            return None

        terminal = wait_for(
            "direct Host observer to see the task finish while the phone is offline",
            observed_terminal,
            timeout=40,
        )
        assert not fixture.disconnect_wait_expired.is_set(), "model timed out awaiting disconnect"
        assert terminal["status"] == "succeeded", terminal
        assert float(terminal["updated_at"]) >= killed_at, (
            "task terminal timestamp predates the phone disconnect",
            float(terminal["updated_at"]),
            killed_at,
        )
        observed_messages = host.request(
            "GET", f"/api/conversations/{conversation_id}/messages?workspace_id=default"
        ).json()["data"]["messages"]
        assert any(
            message.get("role") == "user" and MESSAGE in str(message.get("content"))
            for message in observed_messages
        ), observed_messages
        assert any(
            message.get("role") == "assistant"
            and MODEL_REPLY in str(message.get("content"))
            for message in observed_messages
        ), observed_messages
        step(
            f"Direct Host observer confirmed {task_id} succeeded and persisted the reply "
            "while the phone was offline"
        )

        # Both browsers receive the exact task already verified by the direct observer.
        if browser_observer is not None or browser_check is not None:
            browser_fixture = {
                "relay_origin": relay_origin,
                "relay_account": ACCOUNT,
                "relay_password": PASSWORD,
                "host_origin": f"http://127.0.0.1:{host_port}",
                "host_password": PASSWORD,
                "device_id": device_id,
                "device_origin": f"https://d-{device_id}.localhost:{proxy.port}",
                "device_name": HOST_NAME,
                "ca_file": str(tls.ca_cert),
                "workspace_id": "default",
                "conversation_id": conversation_id,
                "task_id": task_id,
                "message": MESSAGE,
                "reply": MODEL_REPLY,
                "model_key": MODEL_KEY,
                "e2e_root": str(root),
            }
            if browser_observer is not None:
                browser_observer(proxy, browser_fixture, host, fixture)
            if browser_check is not None:
                script = browser_check if browser_check.is_absolute() else ROOT / browser_check
                assert script.is_file(), f"browser check script not found: {script}"
                browser_ticket = relay.request(
                    "POST", f"/api/devices/{device_id}/open", {}, expected=(200,)
                ).json()
                profile_dir = root / "browser-profile"
                profile_dir.mkdir(parents=True, exist_ok=True)
                run_browser_check(
                    script,
                    {
                        **browser_fixture,
                        "ticket_url": browser_ticket["url"],
                        "view": initial_view,
                        "profile_dir": str(profile_dir),
                    },
                    process_logs,
                    browser_check_timeout,
                )

        # Only now is a new browser ticket allowed.  The old device cookies are
        # presented with no password login; claim must resume the same view.
        recovered, resumed = claim_ticket(
            relay, device_id, proxy, client_context, jar=live_jar
        )
        assert resumed["resumed"] is True, "claim did not resume the previous browser session"
        assert resumed["view"] == initial_view, "resumed view differs from the original"
        stale = Client(
            https=True,
            port=proxy.port,
            host=f"d-{device_id}.localhost:{proxy.port}",
            origin=f"https://d-{device_id}.localhost:{proxy.port}",
            server_name=f"d-{device_id}.localhost",
            context=client_context,
            jar=stale_jar,
        )
        stale.request("GET", "/api/session-status", expected=(403,))
        assert recovered.request("GET", "/api/session-status").json()["logged_in"] is True

        # Read the same IDs and text back from the device origin, not from the
        # direct observer object used above.
        recovered_task = recovered.request(
            "GET", f"/api/tasks/{task_id}?workspace_id=default"
        ).json()["data"]
        assert recovered_task["task_id"] == task_id, recovered_task
        assert recovered_task["conversation_id"] == conversation_id, recovered_task
        assert recovered_task["status"] == "succeeded", recovered_task
        messages = recovered.request(
            "GET", f"/api/conversations/{conversation_id}/messages?workspace_id=default"
        ).json()["data"]["messages"]
        assert any(
            message.get("role") == "user" and MESSAGE in str(message.get("content"))
            for message in messages
        ), messages
        assert any(
            message.get("role") == "assistant"
            and MODEL_REPLY in str(message.get("content"))
            for message in messages
        ), messages
        step(
            f"Reopened ticket resumed view and returned the same task {task_id} / "
            f"conversation {conversation_id}; old web cookie rejected"
        )

        # --- Host logout over the device channel --------------------------
        logout_token = recovered.request("GET", "/api/csrf-token").json()["token"]
        logged_out = recovered.request(
            "POST",
            "/logout",
            headers={"X-CSRF-Token": logout_token},
            expected=(200,),
        ).json()
        assert logged_out.get("success") is True, logged_out
        recovered.request("GET", "/api/session-status", expected=(403,))
        step("Host logout with CSRF returned JSON and dropped the mobile session")

        # --- Relay revoke / logout and Host forget -------------------------
        revoked = relay.request(
            "POST", f"/api/devices/{device_id}/revoke", {}, expected=(200,)
        ).json()
        assert revoked.get("ok") is True, revoked
        devices = relay.request("GET", "/api/me").json()["devices"]
        assert all(item["id"] != device_id for item in devices), devices
        recovered.request("GET", "/api/session-status", expected=(403,))
        step("Relay revocation invalidated the live mobile Web session")

        forgotten = host.request(
            "POST",
            "/api/remote/device/forget",
            {"id": device_id},
            headers={"X-CSRF-Token": host_token},
            expected=(200,),
        ).json()
        assert forgotten["success"] is True and forgotten["device"] is None, forgotten
        assert host.request("GET", "/api/remote/device").json()["device"] is None
        step("Host forgot the revoked device")

        logout = relay.request(
            "POST", "/api/account/logout", {}, expected=(200,)
        ).json()
        assert logout.get("ok") is True, logout
        relay.request("GET", "/api/me", expected=(401,))
        step("Relay account logout passed")

        print("\nMOBILE WEB E2E PASSED", flush=True)
        print(f"  device:       {device_id}", flush=True)
        print(f"  conversation: {conversation_id}", flush=True)
        print(f"  task:         {task_id}", flush=True)
        print(f"  static bytes: {len(large.body)}", flush=True)
    finally:
        if host_proc is not None:
            stop_process(host_proc, host_log, "Host")
        if relay_proc is not None:
            stop_process(relay_proc, relay_log, "Relay")
        if proxy is not None:
            proxy.close()
        fixture.shutdown()
        fixture.server_close()
        fixture_thread.join(timeout=10)
        for pid, label, log in LEFTOVER_PROCESSES:
            print(
                f"cleanup required: {label} pid {pid} is still running; "
                f"log: {log}",
                flush=True,
            )


# ---------------------------------------------------------------------------
# Offline self-check (no Rust binaries, no external network)


class _EchoHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self) -> None:
        payload = json.dumps(
            {"host": self.headers.get("Host"), "path": self.path}
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *_args) -> None:
        pass


def self_check() -> None:
    with tempfile.TemporaryDirectory(prefix="astrion-mobile-web-self-check-") as temporary:
        directory = Path(temporary)
        tls = TlsAuthority(directory / "tls")
        upstream = ThreadingHTTPServer(("127.0.0.1", 0), _EchoHandler)
        thread = threading.Thread(target=upstream.serve_forever, daemon=True)
        thread.start()
        proxy = TlsProxy(tls, upstream.server_address[1])
        proxy.start()
        try:
            context = tls.client_context()
            ordinary = Client(
                https=True,
                port=proxy.port,
                host=f"localhost:{proxy.port}",
                origin=f"https://localhost:{proxy.port}",
                server_name="localhost",
                context=context,
            )
            echoed = ordinary.request("GET", "/self-check?plain=1").json()
            assert echoed["host"] == f"localhost:{proxy.port}", echoed
            assert echoed["path"] == "/self-check?plain=1", echoed

            tls.issue(("d-abc.localhost",))
            proxy.reload()
            device = Client(
                https=True,
                port=proxy.port,
                host=f"d-abc.localhost:{proxy.port}",
                origin=f"https://d-abc.localhost:{proxy.port}",
                server_name="d-abc.localhost",
                context=tls.client_context(),
            )
            echoed = device.request("GET", "/self-check?device=1").json()
            assert echoed["host"] == f"d-abc.localhost:{proxy.port}", echoed
            assert echoed["path"] == "/self-check?device=1", echoed
            print("SELF-CHECK PASSED: CA, localhost/*.localhost certificate, SNI and Host preservation")
        finally:
            proxy.close()
            upstream.shutdown()
            upstream.server_close()
            thread.join(timeout=10)


# ---------------------------------------------------------------------------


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
        help="only validate OpenSSL CA/TLS, SNI pinning and Host-preserving proxy",
    )
    parser.add_argument(
        "--desktop-host",
        action="store_true",
        help=(
            "launch the Host with the real ASTRION_DESKTOP_VERSION parent flag "
            "while keeping the full Relay flow; verify direct loopback login is "
            "passwordless while the paired Web origin still requires the Host "
            "password"
        ),
    )
    parser.add_argument(
        "--browser-check",
        type=Path,
        default=None,
        help=(
            "optional node script (for example browser_reopen.mjs) launched after "
            "the task is persisted; receives the synthetic fixture as JSON on stdin"
        ),
    )
    parser.add_argument(
        "--browser-check-timeout",
        type=float,
        default=240.0,
        help="seconds to allow the optional browser check (default: 240)",
    )
    args = parser.parse_args()
    if args.self_check:
        self_check()
        return 0

    root = Path(tempfile.mkdtemp(prefix="astrion-mobile-web-e2e-"))
    keep = args.keep
    print(f"isolated root: {root}", flush=True)
    try:
        run_acceptance(
            root,
            browser_check=args.browser_check,
            browser_check_timeout=args.browser_check_timeout,
            desktop_host=args.desktop_host,
        )
    except Exception:
        keep = True
        print(f"\nFAILED; isolated root kept for inspection: {root}", file=sys.stderr, flush=True)
        traceback.print_exc()
        return 1
    finally:
        if LEFTOVER_PROCESSES:
            keep = True
        if not keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept isolated root: {root}", flush=True)
            for pid, label, _log in LEFTOVER_PROCESSES:
                print(f"  stop {label}: kill -TERM {pid}", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
