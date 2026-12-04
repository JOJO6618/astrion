#!/usr/bin/env python3
"""Delivery-APK acceptance for the in-app WebView surface.

Read-only with respect to product code.  It launches the delivered APK in a
throwaway API 33 emulator, installs the temporary test CA in that emulator's
system store, and points a real ``astrion-relay`` at a loopback TLS proxy.

The test registers a fresh, throwaway Relay account through the WebView UI
(using a one-time invite), logs out, logs back in, force-stops the app, and
reopens it.  It also checks bare-domain input and the explicit external-browser
control.  Credentials are generated in memory and never written to evidence.

Scope guard: this fixture starts Relay and TLS only.  It does not start or pair
an Astrion Host and does not open ``/d/<device-id>/``.  A passed result is
Relay/WebView evidence only; Host-page acceptance needs a separate stage.
"""

from __future__ import annotations

import argparse
import os
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

# Keep every temporary file inside the workspace.  /tmp is not writable in the
# sandbox used by this repository, and the SmokeTest creates its AVD below
# tempfile.gettempdir().
TEST_DIR = Path(__file__).resolve().parent
WORK_ROOT = TEST_DIR / ".work"
WORK_ROOT.mkdir(parents=True, exist_ok=True)
os.environ["TMPDIR"] = str(WORK_ROOT)
tempfile.tempdir = str(WORK_ROOT)

sys.path.insert(0, str(TEST_DIR.parent))
sys.path.insert(0, str(TEST_DIR.parent / "2026-12-02_AstrionRemote"))
sys.path.insert(0, str(TEST_DIR))

import android_emulator_smoke as smoke_mod  # noqa: E402
import android_tls_browser as tls_mod  # noqa: E402
from android_emulator_smoke import APP_ID, Failure, SmokeTest, log, same_origin  # noqa: E402
from mobile_web_e2e import (  # noqa: E402
    Client,
    TlsAuthority,
    TlsProxy,
    free_port,
    locate_binary,
    stop_process,
    wait_port,
)

ROOT = TEST_DIR.parents[1]
DEFAULT_APK = ROOT / "backend-rust/target/remote-single-domain/Astrion-Remote-1.1-debug.apk"
DEFAULT_SDK = smoke_mod.default_sdk()
DEFAULT_JAVA = Path("/Applications/Android Studio.app/Contents/jbr/Contents/Home")
DEFAULT_IMAGE = "system-images;android-33;google_apis;arm64-v8a"
DEFAULT_IMAGE_DIR = "system-images/android-33/google_apis/arm64-v8a"
DEFAULT_RELAY = ROOT / "backend-rust/target/debug/astrion-relay"

ACCOUNT = "probe" + secrets.token_hex(8)
PASSWORD = "RelayProbe" + secrets.token_hex(12)
REDACTIONS = (ACCOUNT, PASSWORD)
# Relay invite and enrollment codes are 43-character URL-safe tokens.
TOKEN_RE = re.compile(r"(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])")


def redact(value):
    """Remove credentials and one-time codes from diagnostics."""
    if isinstance(value, str):
        for secret in REDACTIONS:
            value = value.replace(secret, "<redacted>")
        return TOKEN_RE.sub("<redacted>", value)
    if isinstance(value, list):
        return [redact(item) for item in value]
    if isinstance(value, tuple):
        return tuple(redact(item) for item in value)
    if isinstance(value, dict):
        return {redact(key): redact(item) for key, item in value.items()}
    return value


def node_labels(smoke: SmokeTest) -> list[str]:
    try:
        nodes = smoke.nodes()
    except Exception:  # noqa: BLE001 - diagnostics only
        return []
    result: list[str] = []
    for node in nodes:
        for key in ("text", "desc"):
            text = str(node.get(key, "")).strip()
            if text:
                result.append(text)
    return result


def wait_label(smoke: SmokeTest, needle: str, timeout: float = 45.0) -> list[str]:
    end = min(smoke.deadline, time.monotonic() + timeout)
    last: list[str] = []
    while time.monotonic() < end:
        last = node_labels(smoke)
        if any(needle in value for value in last):
            return last
        time.sleep(1)
    raise Failure(f"label {needle!r} not found; visible={redact(last)[-80:]!r}")


def wait_webview(smoke: SmokeTest, timeout: float = 30.0) -> None:
    """Wait for SiteActivity's real WebView, not just MainActivity's form."""
    end = min(smoke.deadline, time.monotonic() + timeout)
    last_focus = ""
    last_labels: list[str] = []
    while time.monotonic() < end:
        last_focus = smoke.focus_package()
        try:
            nodes = smoke.nodes()
        except Failure:
            nodes = []
        last_labels = [
            str(node.get("desc", "")).strip()
            for node in nodes
            if str(node.get("desc", "")).strip()
        ]
        if last_focus == APP_ID and "Astrion 网页" in last_labels:
            return
        time.sleep(1)
    raise Failure(
        "WebView surface not visible; "
        f"focus={last_focus!r}, labels={redact(last_labels)[:80]!r}"
    )


def find_label(smoke: SmokeTest, needle: str, *, exact: bool = True) -> dict:
    nodes = smoke.nodes()
    for node in nodes:
        for key in ("text", "desc"):
            value = str(node.get(key, "")).strip()
            if (value == needle if exact else needle in value) and node.get("enabled", True):
                return node
    descriptors = [
        {
            "text": node.get("text"),
            "desc": node.get("desc"),
            "class": node.get("class"),
            "clickable": node.get("clickable"),
        }
        for node in nodes
        if node.get("text") or node.get("desc")
    ]
    raise Failure(f"label {needle!r} not tappable; nodes={redact(descriptors)[:80]!r}")


def tap_label(smoke: SmokeTest, needle: str, *, exact: bool = True) -> None:
    smoke.tap(find_label(smoke, needle, exact=exact))


def editable_fields(smoke: SmokeTest) -> list[dict]:
    nodes = smoke.nodes()
    fields = [
        node
        for node in nodes
        if "EditText" in str(node.get("class", ""))
        and node.get("enabled", True)
    ]
    fields.sort(key=lambda node: int(re.match(r"\[\d+,(\d+)\]", node["bounds"]).group(1)))
    return fields


def fill_field(smoke: SmokeTest, node: dict, value: str) -> None:
    smoke.tap(node)
    smoke.adb_shell("input", "text", value, timeout=45)


def fill_registration(smoke: SmokeTest, invite: str) -> list[dict]:
    fields = editable_fields(smoke)
    # Relay page order is name, invite, password once registration is shown.
    if len(fields) < 3:
        raise Failure(
            f"registration expected 3 EditText fields, got {len(fields)}; "
            f"nodes={redact(node_labels(smoke))[-80:]!r}"
        )
    fill_field(smoke, fields[0], ACCOUNT)
    fill_field(smoke, fields[1], invite)
    fill_field(smoke, fields[2], PASSWORD)
    smoke.evidence_data["registration_fields"] = [
        {"resource_id": f.get("resource_id"), "bounds": f.get("bounds")}
        for f in fields[:3]
    ]
    return fields


def fill_login(smoke: SmokeTest) -> list[dict]:
    fields = editable_fields(smoke)
    if len(fields) < 2:
        raise Failure(
            f"login expected 2 EditText fields, got {len(fields)}; "
            f"nodes={redact(node_labels(smoke))[-80:]!r}"
        )
    fill_field(smoke, fields[0], ACCOUNT)
    fill_field(smoke, fields[1], PASSWORD)
    smoke.evidence_data["login_fields"] = [
        {"resource_id": f.get("resource_id"), "bounds": f.get("bounds")}
        for f in fields[:2]
    ]
    return fields


def is_webview_record(record: dict) -> bool:
    agent = str(record.get("user_agent", "")).lower()
    return "android" in agent and "chrome/" in agent and "; wv" in agent


def wait_webview_request(
    proxy: TlsProxy,
    method: str,
    path: str,
    *,
    status: int,
    authenticated: bool | None,
    timeout: float = 45.0,
    start_index: int = 0,
) -> dict:
    end = time.monotonic() + timeout
    last: list[dict] = []
    while time.monotonic() < end:
        last = proxy.requests()[start_index:]
        for record in last:
            if (
                is_webview_record(record)
                and record.get("method") == method
                and record.get("path") == path
                and record.get("status") == status
                and (
                    authenticated is None
                    or record.get("authenticated") is authenticated
                )
            ):
                return record
        time.sleep(0.5)
    raise Failure(
        f"WebView {method} {path} {status} not observed; "
        f"recent={redact([{k: r.get(k) for k in ('method', 'path', 'status', 'authenticated', 'user_agent')} for r in last[-30:]])!r}"
    )


def first_webview_me(proxy: TlsProxy, start_index: int, timeout: float = 40.0) -> dict:
    end = time.monotonic() + timeout
    last: list[dict] = []
    while time.monotonic() < end:
        last = proxy.requests()
        for index in range(start_index, len(last)):
            record = last[index]
            if (
                is_webview_record(record)
                and record.get("method") == "GET"
                and record.get("path") == "/api/me"
                and "status" in record
            ):
                return {**record, "index": index}
        time.sleep(0.5)
    raise Failure(
        f"no WebView /api/me after restart; recent={redact([r.get('path') for r in last[start_index:]][-30:])!r}"
    )


def start_relay_unregistered(work: Path, relay_binary: Path):
    """Start Relay/TLS but do not consume the one-time invite."""
    relay_data = work / "relay-data"
    bootstrap = subprocess.run(
        [str(relay_binary), "bootstrap", str(relay_data)],
        env=os.environ.copy(),
        cwd=work,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=60,
    )
    if bootstrap.returncode != 0:
        raise Failure(f"relay bootstrap failed (exit {bootstrap.returncode})")
    invite = next(
        (line.strip() for line in reversed(bootstrap.stdout.splitlines()) if line.strip()),
        "",
    )
    if len(invite) != 43:
        raise Failure("relay bootstrap did not return a 43-character invite")

    authority = TlsAuthority(work / "tls")
    relay_log = work / "relay.log"
    proxy: TlsProxy | None = None
    relay_proc: subprocess.Popen | None = None
    output = None
    try:
        relay_port = free_port()
        proxy = TlsProxy(authority, relay_port)
        proxy.start()
        relay_origin = f"https://localhost:{proxy.port}"
        relay_log.write_text("", encoding="utf-8")
        output = relay_log.open("w", encoding="utf-8")
        relay_proc = subprocess.Popen(
            [str(relay_binary), "serve", str(relay_data), relay_origin, str(relay_port)],
            env=os.environ.copy(),
            cwd=work,
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
        wait_port(relay_port, relay_proc, relay_log, timeout=30)
        relay = Client(
            https=True,
            port=proxy.port,
            host=f"localhost:{proxy.port}",
            origin=relay_origin,
            server_name="localhost",
            context=authority.client_context(),
        )
        page = relay.request("GET", "/", expected=(200,))
        text = page.body.decode("utf-8", "replace")
        if "Astrion Remote" not in text or "登录中转" not in text:
            raise Failure("real Relay root did not return its login page")
        return authority, proxy, relay_proc, relay_log, relay_origin, invite
    except BaseException:
        if relay_proc is not None:
            stop_process(relay_proc, relay_log, "Relay")
        if output is not None:
            output.close()
        if proxy is not None:
            proxy.close()
        raise


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--apk", type=Path, default=DEFAULT_APK)
    p.add_argument("--sdk-root", type=Path, default=DEFAULT_SDK)
    p.add_argument("--java-home", type=Path, default=DEFAULT_JAVA)
    p.add_argument("--image", default=DEFAULT_IMAGE)
    p.add_argument("--image-dir", default=DEFAULT_IMAGE_DIR)
    p.add_argument("--relay-bin", type=Path, default=None)
    p.add_argument("--timeout", type=float, default=1800)
    p.add_argument("--boot-timeout", type=float, default=180)
    p.add_argument("--relay-timeout", type=float, default=60)
    p.add_argument(
        "--gpu",
        default="swiftshader_indirect",
        help="emulator -gpu mode; use 'off' if SwiftShader crashes during boot",
    )
    p.add_argument("--keep-work", action="store_true")
    return p


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    relay_binary = (
        args.relay_bin.expanduser().resolve()
        if args.relay_bin is not None
        else locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
    )
    work = Path(tempfile.mkdtemp(prefix="astrion-webview-acceptance-", dir=WORK_ROOT))
    authority: TlsAuthority | None = None
    proxy: TlsProxy | None = None
    relay_proc: subprocess.Popen | None = None
    relay_log: Path | None = None
    smoke: SmokeTest | None = None
    evidence: dict = {
        "apk": str(args.apk),
        "relay_binary": str(relay_binary),
        "account": "<generated-and-redacted>",
        "scope": "relay-webview-only",
        "host_page": "not covered: no Host started or paired",
        "work": str(work),
    }
    error: str | None = None

    try:
        (
            authority,
            proxy,
            relay_proc,
            relay_log,
            relay_origin,
            invite,
        ) = start_relay_unregistered(work, Path(relay_binary))
        evidence["relay_origin"] = relay_origin
        evidence["invite_length"] = len(invite)

        smoke_args = argparse.Namespace(
            apk=args.apk,
            sdk_root=args.sdk_root,
            java_home=args.java_home,
            relay_url=relay_origin,
            timeout=args.timeout,
            boot_timeout=args.boot_timeout,
            relay_timeout=args.relay_timeout,
            image=args.image,
            image_dir=args.image_dir,
            gpu=args.gpu,
            writable_system=True,
        )
        smoke = SmokeTest(smoke_args)
        smoke.evidence_data["adb_client"] = str(smoke.adb_bin)

        def after_boot(instance: SmokeTest) -> None:
            tls_mod.install_system_ca(instance, authority)
            tls_mod.set_reverse(instance, proxy.port)
            browser = tls_mod.ensure_browser(instance)
            evidence["browser_package"] = browser

        def before_cleanup(instance: SmokeTest) -> None:
            instance.adb(
                "-s",
                instance.serial,
                "reverse",
                "--remove",
                f"tcp:{proxy.port}",
                timeout=15,
                check=False,
            )

        smoke.add_hook("after_boot", after_boot)
        smoke.add_hook("before_cleanup", before_cleanup)

        smoke.preflight()
        smoke.create_avd()
        smoke.start_emulator()
        smoke.wait_device()
        smoke.wait_boot()
        smoke.run_hook("after_boot")
        smoke.prepare()
        smoke.install()
        smoke.launch()

        # 1) Invalid address is rejected before any network surface opens.
        smoke.invalid_address()
        evidence["invalid_address"] = {
            "status": smoke.evidence_data.get("invalid_status"),
        }
        smoke.force_stop_restart("after-invalid")

        # 2) Bare domain (host:port, no scheme) opens the in-app WebView.
        bare = f"localhost:{proxy.port}"
        smoke.submit(bare)
        saved = tls_mod.wait_for_saved_origin(smoke, relay_origin, 25)
        wait_webview(smoke, 35)
        assert smoke.focus_package() == APP_ID
        wait_label(smoke, "登录中转", 45)
        evidence["bare_domain"] = {
            "input": bare,
            "saved_origin": saved,
            "focus": smoke.focus_package(),
            "default_surface": "WebView",
            "initial_webview_labels": redact(node_labels(smoke))[:80],
        }
        log(f"[bare] {bare!r} -> saved={saved!r}; WebView is foreground")

        # 3) Register a fresh account through the WebView UI with the one-time invite.
        initial_index = len(proxy.requests())
        tap_label(smoke, "使用邀请码注册")
        wait_label(smoke, "注册账号", 30)
        fill_registration(smoke, invite)
        tap_label(smoke, "用密码注册")
        wait_label(smoke, "我的设备", 60)
        registration_post = wait_webview_request(
            proxy,
            "POST",
            "/api/account/password",
            status=200,
            authenticated=None,
            timeout=45,
            start_index=initial_index,
        )
        registration_me = wait_webview_request(
            proxy,
            "GET",
            "/api/me",
            status=200,
            authenticated=True,
            timeout=45,
            start_index=initial_index,
        )
        evidence["registration"] = {
            "password_post": {
                k: registration_post.get(k)
                for k in ("method", "path", "status", "authenticated", "user_agent")
            },
            "authenticated_me": {
                k: registration_me.get(k)
                for k in ("method", "path", "status", "authenticated", "user_agent")
            },
            "dashboard_labels": redact(node_labels(smoke))[:80],
        }
        log("[register] WebView password registration 200; dashboard visible")

        # 4) Log out and log back in, both through the WebView UI.
        login_window = len(proxy.requests())
        tap_label(smoke, "退出账号")
        wait_label(smoke, "登录中转", 30)
        fill_login(smoke)
        tap_label(smoke, "用密码登录")
        wait_label(smoke, "我的设备", 60)
        login_post = wait_webview_request(
            proxy,
            "POST",
            "/api/account/password",
            status=200,
            authenticated=None,
            timeout=45,
            start_index=login_window,
        )
        login_me = wait_webview_request(
            proxy,
            "GET",
            "/api/me",
            status=200,
            authenticated=True,
            timeout=45,
            start_index=login_window,
        )
        evidence["login"] = {
            "password_post": {
                k: login_post.get(k)
                for k in ("method", "path", "status", "authenticated", "user_agent")
            },
            "authenticated_me": {
                k: login_me.get(k)
                for k in ("method", "path", "status", "authenticated", "user_agent")
            },
            "dashboard_labels": redact(node_labels(smoke))[:80],
        }
        log("[login] WebView password login 200; dashboard visible")

        # 5) Force-stop, cold-start, and reopen using the saved origin.
        smoke.force_stop_restart("after-webview-login")
        reopen_window = len(proxy.requests())
        edit, connect, _ = smoke.wait_form(30)
        address_after_restart = edit["text"].strip()
        if not same_origin(address_after_restart, relay_origin):
            raise Failure(
                f"saved address not restored after WebView force-stop: {address_after_restart!r}"
            )
        smoke.tap(connect)
        wait_webview(smoke, 35)
        reopened_me = first_webview_me(proxy, reopen_window, 45)
        if reopened_me.get("status") != 200 or not reopened_me.get("authenticated"):
            raise Failure(
                "WebView session was not restored after force-stop: "
                f"{reopened_me.get('status')!r}, authenticated={reopened_me.get('authenticated')!r}"
            )
        reopened = proxy.requests()[reopen_window:]
        password_posts = [
            r for r in reopened
            if is_webview_record(r)
            and r.get("method") == "POST"
            and r.get("path") == "/api/account/password"
        ]
        if password_posts:
            raise Failure("force-stop reopen submitted a password; session was not restored")
        wait_label(smoke, "我的设备", 45)
        evidence["force_stop_reopen"] = {
            "address": address_after_restart,
            "focus": smoke.focus_package(),
            "first_me": {
                k: reopened_me.get(k)
                for k in ("status", "authenticated", "user_agent")
            },
            "password_posts_after_reopen": len(password_posts),
            "dashboard_labels": redact(node_labels(smoke))[:80],
        }
        log("[reopen] WebView session restored (200 + cookie, no password POST)")

        # 6) The explicit control must leave the app for an external browser.
        tap_label(smoke, "用浏览器打开")
        browser = evidence.get("browser_package", "")
        end = time.monotonic() + 30
        focus = ""
        while time.monotonic() < end:
            focus = smoke.focus_package()
            if focus == browser:
                break
            time.sleep(1)
        if focus != browser:
            raise Failure(
                f"external browser did not take focus; expected={browser!r}, got={focus!r}"
            )
        evidence["external_browser"] = {
            "package": browser,
            "focus": focus,
            "pid": smoke.adb_shell("pidof", browser, timeout=15, check=False).stdout.strip(),
        }
        log(f"[external] explicit control opened {browser!r}")

        evidence["status"] = "passed"
    except Failure as exc:
        error = str(exc)
    except KeyboardInterrupt:
        error = "interrupted"
    except Exception as exc:  # noqa: BLE001
        error = f"{type(exc).__name__}: {exc}"
    finally:
        # Capture failure diagnostics before cleanup removes the SmokeTest
        # temp directory (commands run with that directory as cwd).
        if error is not None and smoke is not None:
            evidence["status"] = "failed"
            evidence["error"] = redact(error)
            try:
                evidence["failure_focus"] = smoke.focus_package()
            except Exception as exc:  # noqa: BLE001
                evidence["failure_focus_error"] = f"{type(exc).__name__}: {exc}"
            try:
                evidence["failure_labels"] = redact(node_labels(smoke))[:120]
            except Exception as exc:  # noqa: BLE001
                evidence["failure_labels_error"] = f"{type(exc).__name__}: {exc}"
            if relay_log is not None and relay_log.is_file():
                evidence["relay_log_tail"] = redact(
                    "\n".join(relay_log.read_text(errors="replace").splitlines()[-60:])
                )
        if smoke is not None:
            try:
                smoke.cleanup_errors = smoke.cleanup()
            except Exception as exc:  # noqa: BLE001
                evidence["cleanup_error"] = f"{type(exc).__name__}: {exc}"
        if relay_proc is not None and relay_log is not None:
            try:
                stop_process(relay_proc, relay_log, "Relay")
            except Exception as exc:  # noqa: BLE001
                evidence["relay_cleanup_error"] = f"{type(exc).__name__}: {exc}"
        if proxy is not None:
            try:
                proxy.close()
            except Exception as exc:  # noqa: BLE001
                evidence["proxy_cleanup_error"] = f"{type(exc).__name__}: {exc}"
        if relay_proc is not None:
            try:
                relay_proc.wait(timeout=10)
            except Exception:
                pass

        if smoke is not None:
            evidence.update(smoke.evidence_data)
        evidence = redact(evidence)
        evidence_path = TEST_DIR / "evidence.json"
        evidence_path.write_text(
            __import__("json").dumps(evidence, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
        print(f"[evidence] {evidence_path}", flush=True)
        if not args.keep_work:
            shutil.rmtree(work, ignore_errors=True)
            evidence["work_removed"] = True
        print(
            f"[result] {evidence.get('status')}"
            + (f": {evidence.get('error')}" if error else ""),
            flush=True,
        )
    return 0 if error is None else 1


if __name__ == "__main__":
    raise SystemExit(main())
