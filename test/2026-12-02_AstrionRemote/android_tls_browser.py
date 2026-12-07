#!/usr/bin/env python3
"""Android delivered-APK Relay TLS/browser acceptance.

This is a test driver only.  It uses the delivered APK unchanged, installs the
throwaway CA in a temporary AVD's real system CA store, and forwards the Relay
through a loopback TLS terminator that verifies certificates normally.  There
is no test-build APK and no certificate-ignore flag.

The real ``astrion-relay`` binary is started with a temporary data directory,
a controlled password account and one synthetic paired device.  Android
Chrome must:

  * finish its first-run welcome without an account;
  * load the real Relay page over HTTPS;
  * log in with the controlled password;
  * show the Relay dashboard and the paired device.

The existing SmokeTest still asserts the app connection and the saved address
after force-stop/cold-start.  On failure the driver records the foreground
package, read-only visible texts, Relay log tail, and unauthenticated request
paths seen by the TLS proxy.

Both the app and Chrome trust the same temporary system CA.  The production APK
is not modified and no TLS downgrade is used.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import android_emulator_smoke as smoke_mod
from android_emulator_smoke import APP_ID, Failure, SmokeTest, log, same_origin
from mobile_web_e2e import (
    Client,
    TlsAuthority,
    TlsProxy,
    free_port,
    locate_binary,
    stop_process,
    tail,
    wait_port,
)

ACCOUNT = "probe" + secrets.token_hex(8)
# Generated in memory for each run.  It is never written into this source file,
# the evidence JSON, or a command line; the only persisted copy is the
# throwaway Relay database / AVD profile under the temporary root.
PASSWORD = "RelayProbe" + secrets.token_hex(12)
DEVICE_NAME = "Android Relay Probe"
REDACTIONS = (PASSWORD, ACCOUNT)
# Relay invite and enrollment codes are 43-character URL-safe tokens.
TOKEN_RE = re.compile(r"(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])")
CHROME_FLAGS = "chrome --disable-fre --no-first-run --no-default-browser-check"
CHROME_FLAGS_PATH = "/data/local/tmp/chrome-command-line"
# First-run action metadata from Chrome's accessibility tree.  A static
# title such as "Welcome to Chrome" is deliberately not a tappable token.
CHROME_ACCEPT_IDS = {"terms_accept"}
CHROME_SKIP_IDS = {
    "terms_cancel",
    "negative_button",
    "no_thanks",
    "skip",
    "skip_button",
    "dismiss_button",
    "button_secondary",
    "use_without_account",
    "continue_without_account",
    "not_now",
    "cancel",
}
CHROME_ACTION_LABELS = (
    "accept & continue",
    "接受并继续",
    "use without an account",
    "continue without an account",
    "不使用账号",
    "继续而不使用账号",
    "no thanks",
    "no, thanks",
    "not now",
    "maybe later",
    "暂不",
    "以后再说",
    "稍后",
    "不用了，谢谢",
    "不用，谢谢",
    "skip",
    "跳过",
    "got it",
    "知道了",
)
CHROME_UNSAFE_ID_PARTS = ("checkbox", "check_box", "switch", "toggle", "sync")
CHROME_OMNIBOX_ID_PARTS = ("url_bar", "omnibox", "location_bar", "search_box")
CUSTOM_TAB_CLOSE_IDS = {
    "close_button",
    "close_tab_button",
    "close_tab",
}
CUSTOM_TAB_CLOSE_LABELS = {"close", "close tab", "关闭", "关闭标签页"}
CHROME_LOGIN_TOKENS = ("登录中转", "账号", "密码", "用密码登录")
RELAY_PAGE_TOKENS = ("登录中转", "用密码登录")
BROWSER_PACKAGES = (
    "com.android.chrome",
    "com.google.android.apps.chrome",
    "org.chromium.chrome",
    "com.android.browser",
)


def redact(value):
    """Remove credentials and one-time codes from output and evidence."""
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


def sha256_file(path: Path) -> str:
    import hashlib

    return hashlib.sha256(path.read_bytes()).hexdigest()


def android_ca_hash(ca_cert: Path) -> str:
    """Android system CA file name: OpenSSL subject_hash_old + '.0'."""
    result = subprocess.run(
        [
            TlsAuthority._openssl(),
            "x509",
            "-in",
            str(ca_cert),
            "-subject_hash_old",
            "-noout",
        ],
        capture_output=True,
        text=True,
        timeout=30,
    )
    value = (result.stdout or "").strip().splitlines()
    if result.returncode != 0 or not value:
        raise Failure(
            "cannot compute Android CA hash: "
            f"{(result.stderr or result.stdout or '').strip()[-500:]}"
        )
    digest = value[-1].strip()
    if not re.fullmatch(r"[0-9a-f]{8}", digest):
        raise Failure(f"unexpected Android CA hash: {digest!r}")
    return digest


def install_system_ca(smoke: SmokeTest, authority: TlsAuthority) -> None:
    debuggable = smoke.adb_shell(
        "getprop", "ro.debuggable", timeout=15, check=False
    ).stdout.strip()
    smoke.evidence_data["ro_debuggable"] = debuggable
    if debuggable != "1":
        raise Failure(
            "system CA mode needs a userdebug image (ro.debuggable=1); "
            f"got ro.debuggable={debuggable!r}"
        )

    root = smoke.adb("-s", smoke.serial, "root", timeout=60, check=False)
    root_output = (root.stdout or "").strip()
    if root.returncode != 0 or "cannot run as root" in root_output.lower():
        raise Failure(f"adb root failed on this image:\n{root_output[-1000:]}")
    smoke.wait_device()
    # ``adb root`` restarts adbd.  A stale device record can make the first
    # remount race the restart and report "device offline".
    end = time.monotonic() + 30
    root_id = ""
    while time.monotonic() < end:
        root_id = smoke.adb_shell("id", timeout=10, check=False).stdout.strip()
        if "uid=0" in root_id:
            break
        time.sleep(1)
    if "uid=0" not in root_id:
        raise Failure(f"adbd did not restart as root; id={root_id!r}")

    remount = None
    fallback = None
    for _ in range(3):
        remount = smoke.adb("-s", smoke.serial, "remount", timeout=90, check=False)
        if remount.returncode == 0:
            break
        fallback = smoke.adb_shell(
            "mount", "-o", "rw,remount", "/system", timeout=30, check=False
        )
        if fallback.returncode == 0:
            break
        time.sleep(2)
    if remount is None or (remount.returncode != 0 and (fallback is None or fallback.returncode != 0)):
        raise Failure(
            "cannot make /system writable for the temporary CA:\n"
            f"{(remount.stdout if remount else '').strip()[-1000:]}\n"
            f"{(fallback.stdout if fallback else '').strip()[-1000:]}"
        )

    digest = android_ca_hash(authority.ca_cert)
    # API 33 (and most older images) use the standard path first.  Android
    # 14+ may move the live store into the Conscrypt APEX; keep that as a
    # compatibility fallback rather than assuming it.
    candidates = [
        directory
        for directory in (
            "/system/etc/security/cacerts",
            "/apex/com.android.conscrypt/cacerts",
        )
        if smoke.adb_shell("test", "-d", directory, timeout=15, check=False).returncode
        == 0
    ]
    if not candidates:
        candidates = ["/system/etc/security/cacerts"]

    remote = ""
    attempts: list[str] = []
    for directory in candidates:
        target = f"{directory}/{digest}.0"
        push = smoke.adb(
            "-s", smoke.serial, "push", str(authority.ca_cert), target, timeout=60
        )
        if push.returncode != 0:
            attempts.append(f"{target}: {(push.stdout or '').strip()[-300:]}")
            continue
        smoke.adb_shell("chmod", "644", target, timeout=15)
        smoke.adb_shell("restorecon", "-RF", target, timeout=15, check=False)
        listing = smoke.adb_shell("ls", "-l", target, timeout=15, check=False).stdout
        if digest in listing:
            remote = target
            break
        attempts.append(f"{target}: not visible after push: {listing[-300:]!r}")
    if not remote:
        raise Failure("cannot write the temporary system CA:\n" + "\n".join(attempts))

    smoke.adb("-s", smoke.serial, "reboot", timeout=30, check=False)
    smoke.wait_device()
    smoke.wait_boot()
    after = smoke.adb_shell("ls", "-l", remote, timeout=15, check=False).stdout
    if digest not in after:
        raise Failure(f"system CA file did not persist across reboot: {after[-1000:]!r}")

    smoke.evidence_data["system_ca"] = {
        "hash": digest,
        "remote": remote,
        "sha256": sha256_file(authority.ca_cert),
    }
    log(f"[tls] system CA installed in temporary AVD: {remote}")


def set_reverse(smoke: SmokeTest, port: int) -> None:
    smoke.adb(
        "-s",
        smoke.serial,
        "reverse",
        "--remove",
        f"tcp:{port}",
        timeout=15,
        check=False,
    )
    done = smoke.adb(
        "-s",
        smoke.serial,
        "reverse",
        f"tcp:{port}",
        f"tcp:{port}",
        timeout=30,
        check=False,
    )
    listing = smoke.adb(
        "-s", smoke.serial, "reverse", "--list", timeout=15, check=False
    ).stdout
    if done.returncode != 0 or f"tcp:{port}" not in listing:
        raise Failure(f"adb reverse tcp:{port} failed:\n{listing[-1000:]}")
    smoke.evidence_data["adb_reverse"] = listing.strip()
    log(f"[tls] adb reverse tcp:{port} -> host tcp:{port}")


def ensure_browser(smoke: SmokeTest) -> str:
    found = []
    for package in BROWSER_PACKAGES:
        path = smoke.adb_shell("pm", "path", package, timeout=15, check=False).stdout
        if path.startswith("package:"):
            found.append(package)
    if not found:
        raise Failure(
            "no system browser installed; cannot verify the browser step "
            f"(looked for {', '.join(BROWSER_PACKAGES)})"
        )
    for package in found:
        smoke.adb_shell(
            "cmd",
            "role",
            "add-role-holder",
            "android.app.role.BROWSER",
            package,
            timeout=15,
            check=False,
        )
    smoke.evidence_data["browser_packages"] = found
    log(f"[tls] browser package(s) found: {', '.join(found)}")
    return found[0]


def _node_labels(smoke: SmokeTest) -> list[str]:
    try:
        nodes = smoke.nodes()
    except Exception:  # noqa: BLE001 - diagnostics must never hide the real error
        return []
    labels: list[str] = []
    for node in nodes:
        for key in ("text", "desc"):
            value = str(node.get(key, "")).strip()
            if value:
                labels.append(value)
    return labels


def _resource_name(node: dict) -> str:
    value = str(node.get("resource_id", "")).strip()
    return value.rsplit("/", 1)[-1].casefold()


def _node_label(node: dict) -> str:
    return " ".join(
        str(node.get(key, "")).strip()
        for key in ("text", "desc")
        if str(node.get(key, "")).strip()
    ).casefold()


def _is_tappable_action(node: dict) -> bool:
    """Only real clickable Buttons; never titles, checkboxes or switches."""
    if not node.get("clickable") or not node.get("enabled", True):
        return False
    if node.get("checkable") or node.get("checked"):
        return False
    cls = str(node.get("class", "")).casefold()
    if not (cls.endswith("button") or cls.endswith("imagebutton")):
        return False
    if cls.endswith(("checkbox", "switch", "togglebutton")):
        return False
    resource = _resource_name(node)
    if any(part in resource for part in CHROME_UNSAFE_ID_PARTS):
        return False
    label = _node_label(node)
    if any(token in label for token in ("turn on sync", "开启同步")):
        return False
    return True


def _action_descriptor(node: dict) -> str:
    resource = str(node.get("resource_id", "")).strip()
    label = str(node.get("text", "")).strip() or str(node.get("desc", "")).strip()
    return f"{resource or '<no-id>'} {label!r}".strip()


def _find_chrome_action(smoke: SmokeTest) -> tuple[dict, str] | None:
    """Pick a first-run action by explicit ID first, then exact label."""
    try:
        nodes = smoke.nodes()
    except Exception:  # noqa: BLE001
        return None
    actions = [node for node in nodes if _is_tappable_action(node)]

    # Prefer the exact terms button.  This is the node observed on the
    # dedicated adb tree: terms_accept / "Accept & continue".
    for node in actions:
        if _resource_name(node) in CHROME_ACCEPT_IDS:
            return node, _action_descriptor(node)
    for node in actions:
        if _node_label(node) in ("accept & continue", "接受并继续"):
            return node, _action_descriptor(node)

    # Then known skip buttons (No thanks / not now / skip / use without account).
    for node in actions:
        if _resource_name(node) in CHROME_SKIP_IDS:
            return node, _action_descriptor(node)
    for node in actions:
        if _node_label(node) in CHROME_ACTION_LABELS:
            return node, _action_descriptor(node)
    return None


def _button_descriptors(smoke: SmokeTest, limit: int = 80) -> list[dict]:
    """Non-sensitive clickable/button metadata for failure diagnostics."""
    try:
        nodes = smoke.nodes()
    except Exception:  # noqa: BLE001
        return []
    result: list[dict] = []
    for node in nodes:
        cls = str(node.get("class", ""))
        resource = str(node.get("resource_id", ""))
        if "EditText" in cls:
            # Never place form-field values in diagnostics.
            continue
        if not (
            node.get("clickable")
            or cls.endswith("Button")
            or cls.endswith("ImageButton")
        ):
            continue
        result.append(
            {
                "text": str(node.get("text", "")),
                "desc": str(node.get("desc", "")),
                "resource_id": resource,
                "class": cls,
                "clickable": bool(node.get("clickable")),
                "enabled": bool(node.get("enabled", True)),
                "checkable": bool(node.get("checkable")),
                "checked": bool(node.get("checked")),
            }
        )
        if len(result) >= limit:
            break
    return result


def _wait_labels(smoke: SmokeTest, tokens: tuple[str, ...], timeout: float) -> list[str]:
    end = time.monotonic() + timeout
    last: list[str] = []
    lowered = tuple(token.lower() for token in tokens)
    while time.monotonic() < end:
        last = _node_labels(smoke)
        if any(token in label.lower() for label in last for token in lowered):
            return last
        time.sleep(1)
    raise Failure(
        f"visible text {tokens!r} not found; visible={last!r}"
    )


def _dismiss_chrome_first_run(
    smoke: SmokeTest, timeout: float = 30.0
) -> list[str]:
    """Tap only welcome/onboarding controls; never touch TLS settings."""
    taps: list[str] = []
    seen: set[tuple[str, str]] = set()
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        labels = _node_labels(smoke)
        if any(
            token.lower() in label.lower()
            for token in RELAY_PAGE_TOKENS
            for label in labels
        ):
            return taps
        action = _find_chrome_action(smoke)
        if action is not None:
            node, descriptor = action
            key = (str(node.get("resource_id", "")), _node_label(node))
            if key in seen:
                # A repeated dump means the page did not advance.  Never
                # hammer the same static-looking control again.
                time.sleep(1)
                continue
            seen.add(key)
            smoke.tap(node)
            taps.append(descriptor)
            log(f"[chrome] tapped first-run action {descriptor!r}")
            time.sleep(2)
            continue
        time.sleep(1)
    return taps


def _wait_chrome_focus(smoke: SmokeTest, package: str, timeout: float = 20.0) -> str:
    end = time.monotonic() + timeout
    focus = ""
    while time.monotonic() < end:
        focus = smoke.focus_package()
        if package.lower() in focus.lower() or "chrome" in focus.lower():
            return focus
        time.sleep(1)
    raise Failure(f"Chrome did not come to foreground; focus={focus!r}")


def _pidof(smoke: SmokeTest, package: str) -> str:
    return smoke.adb_shell("pidof", package, timeout=15, check=False).stdout.strip()


def _wait_pid_gone(smoke: SmokeTest, package: str, timeout: float = 15.0) -> str:
    end = time.monotonic() + timeout
    last = _pidof(smoke, package)
    while time.monotonic() < end:
        last = _pidof(smoke, package)
        if not last:
            return ""
        time.sleep(0.5)
    raise Failure(f"{package} process survived force-stop: {last!r}")


def _find_custom_tab_close(smoke: SmokeTest) -> tuple[dict, str] | None:
    """Find a real Chrome Custom Tab Close control, never a page title."""
    try:
        nodes = smoke.nodes()
    except Exception:  # noqa: BLE001
        return None
    for node in nodes:
        if not node.get("clickable") or not node.get("enabled", True):
            continue
        if node.get("checkable") or node.get("checked"):
            continue
        cls = str(node.get("class", "")).casefold()
        if not (cls.endswith("button") or cls.endswith("imagebutton")):
            continue
        resource = _resource_name(node)
        label = _node_label(node)
        if resource in CUSTOM_TAB_CLOSE_IDS or label in CUSTOM_TAB_CLOSE_LABELS:
            return node, _action_descriptor(node)
    return None


def _return_from_chrome_to_app(smoke: SmokeTest, timeout: float = 30.0) -> dict:
    """Close the real Custom Tab and prove MainActivity is foreground again."""
    focus_before = smoke.focus_package()
    back_presses = 0
    close_tapped = ""
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        focus = smoke.focus_package()
        if APP_ID in focus:
            smoke.wait_form(20)
            return {
                "focus_before": focus_before,
                "focus_after": focus,
                "back_presses": back_presses,
                "close_tapped": close_tapped,
            }
        if "chrome" in focus.lower() or "browser" in focus.lower():
            if not close_tapped:
                action = _find_custom_tab_close(smoke)
                if action is not None:
                    node, close_tapped = action
                    smoke.tap(node)
                    time.sleep(2)
                    continue
            if back_presses < 3:
                smoke.adb_shell(
                    "input", "keyevent", "4", timeout=10, check=False
                )
                back_presses += 1
                time.sleep(1)
                continue
        time.sleep(1)
    raise Failure(
        "Could not return from Chrome Custom Tab to MainActivity; "
        f"focus={smoke.focus_package()!r}; "
        f"visible={_node_labels(smoke)[:40]!r}"
    )


def _stop_chrome_and_prove_gone(
    smoke: SmokeTest, package: str, timeout: float = 15.0
) -> dict:
    before = _pidof(smoke, package)
    if not before:
        raise Failure(f"Chrome was not running before the extra stop: {package}")
    smoke.adb_shell("am", "force-stop", package, timeout=30, check=False)
    after = _wait_pid_gone(smoke, package, timeout)
    return {
        "package": package,
        "pid_before": before,
        "pid_after": after,
        "stopped": after == "",
    }


def _launch_chrome(smoke: SmokeTest, package: str) -> str:
    smoke.adb_shell(
        "monkey",
        "-p",
        package,
        "-c",
        "android.intent.category.LAUNCHER",
        "1",
        timeout=30,
        check=False,
    )
    try:
        return _wait_chrome_focus(smoke, package, 20)
    except Failure:
        resolved = smoke.adb_shell(
            "cmd", "package", "resolve-activity", "--brief", package,
            timeout=20,
            check=False,
        ).stdout
        activity = next(
            (line.strip() for line in resolved.splitlines() if "/" in line),
            "",
        )
        if activity:
            smoke.adb_shell(
                "am", "start", "-W", "-n", activity, timeout=60, check=False
            )
        return _wait_chrome_focus(smoke, package, 20)


def prepare_chrome_first_run(smoke: SmokeTest, package: str) -> None:
    """Start Chrome once in the throwaway AVD and dismiss welcome only."""
    smoke.adb_shell("am", "force-stop", package, timeout=20, check=False)
    # A fresh AVD already has a fresh Chrome profile; clearing makes the
    # one-time welcome deterministic if the image pre-created profile data.
    smoke.adb_shell("pm", "clear", package, timeout=30, check=False)
    smoke.adb_shell(
        "sh",
        "-c",
        f"printf '%s\\n' '{CHROME_FLAGS}' > {CHROME_FLAGS_PATH}",
        timeout=15,
        check=False,
    )
    smoke.adb_shell("chmod", "644", CHROME_FLAGS_PATH, timeout=15, check=False)
    # Chrome reads the command line file for a debuggable/test application.
    # This only disables first-run UI; it does not change certificate checks.
    smoke.adb_shell(
        "am", "set-debug-app", "--persistent", package, timeout=15, check=False
    )
    focus = _launch_chrome(smoke, package)
    taps = _dismiss_chrome_first_run(smoke, 35)
    # On some API 33 boots the standalone new-tab activity crashes after
    # onboarding. Only its OS dialog may be closed here, before the APK is
    # launched. A crash during the actual Custom Tab flow must still fail.
    nodes = smoke.nodes()
    startup_crash = any(
        node.get("text") in {"Chrome keeps stopping", "Chrome has stopped"}
        for node in nodes
    )
    if startup_crash:
        close = next((node for node in nodes if node.get("resource_id") == "android:id/aerr_close"), None)
        if close is None:
            raise Failure("Chrome crashed before the APK launch and Android offered no Close app control")
        smoke.tap(close)
        log("[chrome] closed Android's pre-login Chrome crash dialog before launching the APK")
    smoke.evidence_data["chrome_first_run"] = {
        "package": package,
        "pre_login_crash_dialog": startup_crash,
        "focus": focus,
        "flags": CHROME_FLAGS,
        "taps": taps,
        "visible_texts": _node_labels(smoke)[:80],
        "buttons": _button_descriptors(smoke),
    }
    log(
        f"[chrome] first-run preparation done; focus={focus!r}; "
        f"dismissed={taps!r}"
    )


def wait_for_proxy_request(proxy: TlsProxy, predicate, timeout: float, label: str, *, start_index: int = 0):
    end = time.monotonic() + timeout
    last: list[dict] = []
    while time.monotonic() < end:
        last = proxy.requests()[start_index:]
        for record in last:
            if predicate(record):
                return record
        time.sleep(0.5)
    paths = [record.get("path") for record in last[-40:]]
    raise Failure(f"{label} not observed; proxy paths={paths!r}")


def wait_for_saved_origin(
    smoke: SmokeTest, relay_url: str, timeout: float = 20.0
) -> str:
    end = time.monotonic() + timeout
    saved = ""
    while time.monotonic() < end:
        saved = smoke.pref_origin()
        if same_origin(saved, relay_url):
            return saved
        time.sleep(1)
    raise Failure(f"origin was not saved: {saved!r}")


def _is_chrome_record(record: dict) -> bool:
    agent = str(record.get("user_agent", "")).lower()
    return "android" in agent and "chrome/" in agent


def _indexed_record(proxy: TlsProxy, record: dict) -> dict:
    """Attach the proxy-list index so initial and reopen requests are distinct."""
    for index, candidate in enumerate(proxy.requests()):
        if candidate == record:
            return {**record, "index": index}
    return {**record, "index": None}


def _request_summary(record: dict | None) -> dict:
    if not isinstance(record, dict):
        return {}
    return {
        key: record.get(key)
        for key in (
            "index",
            "time",
            "method",
            "path",
            "status",
            "authenticated",
            "user_agent",
        )
    }


def chrome_response(
    proxy: TlsProxy,
    method: str,
    path: str,
    *,
    authenticated: bool | None,
    start_index: int = 0,
) -> dict:
    def matches(record: dict) -> bool:
        return (
            _is_chrome_record(record)
            and record.get("method") == method
            and record.get("path") == path
            and record.get("status") == 200
            and (
                authenticated is None
                or record.get("authenticated") is authenticated
            )
        )

    return wait_for_proxy_request(
        proxy, matches, 35, f"Android Chrome {method} {path} 200", start_index=start_index
    )


def _first_chrome_me(
    proxy: TlsProxy, start_index: int, timeout: float = 35.0
) -> dict:
    """Return the first real Chrome GET /api/me after start_index, 200 or 401."""
    end = time.monotonic() + timeout
    last: list[dict] = []
    while time.monotonic() < end:
        last = proxy.requests()
        for index in range(start_index, len(last)):
            record = last[index]
            if (
                _is_chrome_record(record)
                and record.get("method") == "GET"
                and record.get("path") == "/api/me"
                and "status" in record
            ):
                return {**record, "index": index}
        time.sleep(0.5)
    recent = [
        _request_summary(record)
        for record in last[start_index:]
        if _is_chrome_record(record) and record.get("path") == "/api/me"
    ][-10:]
    raise Failure(f"no Chrome /api/me request after reopen; recent={recent!r}")


def _top_of_bounds(node: dict) -> int:
    match = re.match(r"\[\d+,(\d+)\]", str(node.get("bounds", "")))
    return int(match.group(1)) if match else 0


def _is_omnibox_field(node: dict) -> bool:
    resource = _resource_name(node)
    return any(part in resource for part in CHROME_OMNIBOX_ID_PARTS)


def _field_hint(node: dict) -> str:
    return " ".join(
        str(node.get(key, ""))
        for key in ("text", "desc", "hint", "resource_id")
    ).casefold()


def _form_fields(smoke: SmokeTest) -> tuple[dict | None, dict | None]:
    """Return (username, password) EditTexts, excluding Chrome's omnibox."""
    nodes = smoke.nodes()
    edits = [
        node
        for node in nodes
        if "EditText" in str(node.get("class", ""))
        and not _is_omnibox_field(node)
    ]
    below_omnibox = [node for node in edits if _top_of_bounds(node) > 250]
    candidates = below_omnibox or edits
    if not candidates:
        return None, None

    password_fields = [
        node
        for node in candidates
        if node.get("password") or "password" in _field_hint(node)
    ]
    username_fields = [node for node in candidates if node not in password_fields]
    username = next(
        (
            node
            for node in username_fields
            if any(
                token in _field_hint(node)
                for token in ("账号", "用户名", "user", "email", "name")
            )
        ),
        username_fields[0] if username_fields else None,
    )
    password = password_fields[0] if password_fields else None
    if password is None and len(username_fields) >= 2:
        password = username_fields[1]
    if username is password:
        password = None
    return username, password


def _field_descriptor(node: dict | None) -> dict | None:
    if node is None:
        return None
    return {
        "resource_id": str(node.get("resource_id", "")),
        "class": str(node.get("class", "")),
        "password": bool(node.get("password")),
        "bounds": str(node.get("bounds", "")),
    }


def _find_login_button(smoke: SmokeTest) -> dict | None:
    try:
        nodes = smoke.nodes()
    except Exception:  # noqa: BLE001
        return None
    for node in nodes:
        if not node.get("clickable") or not node.get("enabled", True):
            continue
        cls = str(node.get("class", "")).casefold()
        if not (cls.endswith("button") or cls.endswith("imagebutton")):
            continue
        labels = {
            str(node.get(key, "")).strip().casefold()
            for key in ("text", "desc")
            if str(node.get(key, "")).strip()
        }
        if labels & {"用密码登录", "登录", "sign in", "log in", "login"}:
            return node
    return None


def fill_relay_login(smoke: SmokeTest) -> None:
    """Fill the real Relay login form using the correct EditText pair."""
    username, password = _form_fields(smoke)
    if username is None or password is None:
        raise Failure(
            "Relay login form fields not found (need username + password); "
            f"fields={[_field_descriptor(n) for n in smoke.nodes() if 'EditText' in str(n.get('class', ''))]!r}; "
            f"buttons={_button_descriptors(smoke, 20)!r}"
        )
    smoke.evidence_data["login_form"] = {
        "username": _field_descriptor(username),
        "password": _field_descriptor(password),
    }

    smoke.tap(username)
    smoke.adb_shell("input", "text", ACCOUNT, timeout=30)
    # Re-read after the IME opens: a keyboard/suggestion panel can shift the
    # bounds and reorder nodes.  Select the password field by its password
    # attribute, not merely by list position.
    _, password_after = _form_fields(smoke)
    password_node = password_after or password
    smoke.tap(password_node)
    smoke.adb_shell("input", "text", PASSWORD, timeout=30)

    button = _find_login_button(smoke)
    if button is not None:
        smoke.tap(button)
    else:
        # The submit control is not always exposed by Chrome's WebView
        # accessibility bridge; Enter is a safe fallback only after both
        # explicitly selected fields were filled.
        smoke.adb_shell("input", "keyevent", "66", timeout=10, check=False)

    dashboard = _wait_labels(smoke, ("我的设备",), 45)
    labels = _wait_labels(smoke, (DEVICE_NAME,), 30)
    if not any(DEVICE_NAME.lower() in label.lower() for label in labels):
        raise Failure(
            f"Relay dashboard loaded without {DEVICE_NAME!r}: "
            f"dashboard={dashboard!r}; visible={labels!r}"
        )


def start_relay_fixture(
    work: Path,
    relay_binary: Path,
) -> tuple[TlsAuthority, TlsProxy, subprocess.Popen, Path, str, str, dict]:
    """Bootstrap real Relay, register a controlled account, pair one device."""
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
        # Do not echo bootstrap output: it can contain an invite code.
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
        registered = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD, "invite": invite},
            expected=(200,),
        ).json()
        if registered.get("ok") is not True:
            raise Failure("Relay account registration failed")
        logged_in = relay.request(
            "POST",
            "/api/account/password",
            {"name": ACCOUNT, "password": PASSWORD},
            expected=(200,),
        ).json()
        if logged_in.get("ok") is not True:
            raise Failure("Relay account login failed")

        enrollment = relay.request(
            "POST", "/api/enrollments", {}, expected=(200,)
        ).json()
        code = enrollment.get("code", "")
        if len(code) != 43:
            raise Failure("Relay enrollment did not return a 43-character code")
        public_key = base64.urlsafe_b64encode(secrets.token_bytes(32)).rstrip(b"=").decode()
        enrolled = relay.request(
            "POST",
            "/device/enroll",
            {
                "name": DEVICE_NAME,
                "kind": "host",
                "code": code,
                "public_key": public_key,
            },
            expected=(200,),
        ).json()
        device_id = enrolled.get("id", "")
        if not re.fullmatch(r"[0-9a-f]{32}", device_id):
            raise Failure("Relay enrollment returned an invalid device id")
        approved = relay.request(
            "POST", f"/api/devices/{device_id}/approve", {}, expected=(200,)
        ).json()
        if approved.get("ok") is not True:
            raise Failure("Relay device approval failed")

        page = relay.request("GET", "/", expected=(200,))
        text = page.body.decode("utf-8", "replace")
        if "Astrion Remote" not in text or "登录中转" not in text:
            raise Failure("real Relay root did not return its login page")

        profile = relay.request("GET", "/api/me").json()
        if not any(item.get("id") == device_id for item in profile.get("devices", [])):
            raise Failure("enrolled device is not visible in the Relay account")

        return authority, proxy, relay_proc, relay_log, relay_origin, ACCOUNT, {
            "device_id": device_id,
            "device_name": DEVICE_NAME,
        }
    except BaseException:
        cleanup_error: BaseException | None = None
        try:
            if relay_proc is not None:
                stop_process(relay_proc, relay_log, "Relay")
        except BaseException as exc:  # noqa: BLE001 - keep cleanup best-effort
            cleanup_error = exc
        finally:
            if output is not None:
                try:
                    output.close()
                except Exception:
                    pass
            if proxy is not None:
                try:
                    proxy.close()
                except Exception:
                    pass
        if cleanup_error is not None:
            print(
                f"warning: Relay fixture cleanup failed: {redact(str(cleanup_error))}",
                flush=True,
            )
        raise


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--apk", type=Path, default=smoke_mod.DEFAULT_APK)
    p.add_argument("--sdk-root", type=Path, default=smoke_mod.default_sdk())
    p.add_argument("--java-home", type=Path, default=smoke_mod.default_java())
    p.add_argument("--image", default=smoke_mod.IMAGE)
    p.add_argument("--image-dir", type=Path, default=None)
    p.add_argument("--relay-bin", type=Path, default=None)
    p.add_argument("--timeout", type=int, default=1800)
    p.add_argument("--boot-timeout", type=int, default=600)
    p.add_argument("--relay-timeout", type=int, default=90)
    p.add_argument(
        "--also-stop-chrome",
        action="store_true",
        help="also force-stop the temporary AVD's system Chrome before reopening",
    )
    p.add_argument(
        "--require-browser-session",
        action="store_true",
        help="require the full-stop reopen to preserve the Chrome session",
    )
    p.add_argument("--keep", action="store_true")
    return p


def main(argv: list[str] | None = None) -> int:
    arg_parser = parser()
    args = arg_parser.parse_args(argv)
    if args.require_browser_session and not args.also_stop_chrome:
        arg_parser.error("--require-browser-session requires --also-stop-chrome")
    work = Path(tempfile.mkdtemp(prefix="astrion-tls-browser-"))
    authority: TlsAuthority | None = None
    proxy: TlsProxy | None = None
    relay_proc: subprocess.Popen | None = None
    relay_log: Path | None = None
    smoke: SmokeTest | None = None
    evidence: dict = {}
    error: str | None = None
    cleanup_errors: list[str] = []
    relay_output = None

    try:
        relay_binary = (
            args.relay_bin.expanduser().resolve()
            if args.relay_bin is not None
            else locate_binary("ASTRION_RELAY_BIN", "astrion-relay")
        )
        evidence["relay_binary"] = str(relay_binary)
        (
            authority,
            proxy,
            relay_proc,
            relay_log,
            relay_url,
            account,
            device,
        ) = start_relay_fixture(work, Path(relay_binary))
        relay_output = relay_proc.stdout
        evidence.update(
            {
                "relay_origin": relay_url,
                "relay_account": account,
                "relay_device": device,
                "ca_sha256": sha256_file(authority.ca_cert),
            }
        )

        smoke_args = argparse.Namespace(
            apk=args.apk,
            sdk_root=args.sdk_root,
            java_home=args.java_home,
            relay_url=relay_url,
            timeout=args.timeout,
            boot_timeout=args.boot_timeout,
            relay_timeout=args.relay_timeout,
            image=args.image,
            image_dir=args.image_dir,
            writable_system=True,
        )
        smoke = SmokeTest(smoke_args)
        browser_package = ""
        evidence["reopen_mode"] = "also-stop-chrome" if args.also_stop_chrome else "app-only"
        evidence["require_browser_session"] = bool(args.require_browser_session)

        def after_boot(instance: SmokeTest) -> None:
            nonlocal browser_package
            install_system_ca(instance, authority)
            set_reverse(instance, proxy.port)
            browser_package = ensure_browser(instance)
            prepare_chrome_first_run(instance, browser_package)

        def after_relay(instance: SmokeTest, current_url: str) -> None:
            saved = wait_for_saved_origin(instance, current_url, 20)
            manifest = _indexed_record(
                proxy,
                wait_for_proxy_request(
                    proxy,
                    lambda item: (
                        item.get("path") == "/.well-known/astrion-remote"
                        and item.get("method") == "GET" and item.get("status") == 200
                        and "android" in item.get("user_agent", "").lower()
                    ),
                    15,
                    "app Relay manifest request",
                ),
            )
            # The installed APK must be the component that opens the Relay URL.
            initial_login_start = len(proxy.requests())
            root = _indexed_record(
                proxy, chrome_response(proxy, "GET", "/", authenticated=False)
            )
            _wait_labels(instance, CHROME_LOGIN_TOKENS, 35)
            fill_relay_login(instance)
            login = _indexed_record(
                proxy,
                chrome_response(
                    proxy,
                    "POST",
                    "/api/account/password",
                    authenticated=None,
                    start_index=initial_login_start,
                ),
            )
            login_index = login.get("index")
            after_login = (
                login_index + 1
                if isinstance(login_index, int)
                else initial_login_start + 1
            )
            session = _indexed_record(
                proxy,
                chrome_response(
                    proxy,
                    "GET",
                    "/api/me",
                    authenticated=True,
                    start_index=after_login,
                ),
            )
            log(f"[login] Chrome password login returned 200; dashboard displays {DEVICE_NAME!r}")
            evidence.update(
                {
                    "recent_address": saved,
                    "app_manifest": manifest,
                    "browser_root": root,
                    "browser_password_post": login,
                    "browser_authenticated_me": session,
                    "browser_tls": "verified-system-ca",
                    "initial_login": {
                        "window_start_index": initial_login_start,
                        "password_post": _request_summary(login),
                        "authenticated_me": _request_summary(session),
                    },
                    "browser_login": {
                        "account": ACCOUNT,
                        "device": DEVICE_NAME,
                        "visible_texts": _node_labels(instance)[:80],
                    },
                }
            )
            if args.also_stop_chrome:
                chrome_stop = _stop_chrome_and_prove_gone(instance, browser_package)
                evidence["chrome_stop_before_reopen"] = chrome_stop
                log(
                    "[reopen] extra Chrome force-stop: pid_before="
                    f"{chrome_stop['pid_before']!r}; pid_after={chrome_stop['pid_after']!r}"
                )
            else:
                returned = _return_from_chrome_to_app(instance)
                evidence["custom_tab_return"] = returned
                chrome_pid = _pidof(instance, browser_package)
                if not chrome_pid:
                    raise Failure("Chrome was not running after returning to MainActivity")
                evidence["chrome_pid_before_app_restart"] = chrome_pid
                log(
                    "[reopen] returned from Custom Tab to MainActivity without stopping Chrome; "
                    f"chrome_pid={chrome_pid!r}"
                )

        def after_relay_restart(instance: SmokeTest, current_url: str) -> None:
            edit, connect, _ = instance.wait_form(30)
            address = edit["text"].strip()
            saved = instance.pref_origin()
            if not same_origin(address, current_url):
                raise Failure(f"recent address not restored after force-stop: {address!r}")
            if not same_origin(saved, current_url):
                raise Failure(f"saved origin mismatch after force-stop: {saved!r}")
            evidence["restart_form"] = {"address": address, "saved_origin": saved}
            reopen_start = len(proxy.requests())
            evidence["reopen_window_start_index"] = reopen_start
            instance.tap(connect)
            _wait_chrome_focus(instance, browser_package)
            first_me = _first_chrome_me(proxy, reopen_start)
            evidence["reopen_first_me"] = _request_summary(first_me)

            status = first_me.get("status")
            if status == 200 and first_me.get("authenticated"):
                evidence["reopen_authentication"] = "session-restored"
                _wait_labels(instance, ("我的设备",), 30)
                labels = _wait_labels(instance, (DEVICE_NAME,), 30)
                reopened = proxy.requests()[reopen_start:]
                if any(
                    r.get("method") == "POST"
                    and r.get("path") == "/api/account/password"
                    for r in reopened
                ):
                    raise Failure(
                        "session-restored reopen also submitted a password; "
                        "cannot claim a passwordless recovery"
                    )
                evidence["reopened_session"] = first_me
                evidence["reopen_device_visible"] = bool(labels)
                chrome_pid = _pidof(instance, browser_package)
                evidence["chrome_pid_reopened"] = chrome_pid
                if not chrome_pid:
                    raise Failure("Chrome process is not running after session-restored reopen")
                log(
                    "[reopen] session-restored (200 + session cookie), no password POST; "
                    f"device_visible={bool(labels)!r}"
                )
                return

            if status != 401:
                evidence["reopen_authentication"] = "unexpected-status"
                raise Failure(
                    "first Chrome /api/me after reopen was not 200-with-session or 401: "
                    f"{_request_summary(first_me)!r}"
                )

            evidence["reopen_authentication"] = "password-required"
            evidence["reopen_401_session_header"] = bool(first_me.get("authenticated"))
            log(
                "[reopen] password-required: first Chrome /api/me was 401 "
                f"(session_header={bool(first_me.get('authenticated'))!r})"
            )
            _wait_labels(instance, CHROME_LOGIN_TOKENS, 35)
            login_start = len(proxy.requests())
            fill_relay_login(instance)
            reopened_login = _indexed_record(
                proxy,
                chrome_response(
                    proxy,
                    "POST",
                    "/api/account/password",
                    authenticated=None,
                    start_index=login_start,
                ),
            )
            login_index = reopened_login.get("index")
            after_login = (
                login_index + 1
                if isinstance(login_index, int)
                else login_start + 1
            )
            reopened_me = _indexed_record(
                proxy,
                chrome_response(
                    proxy,
                    "GET",
                    "/api/me",
                    authenticated=True,
                    start_index=after_login,
                ),
            )
            labels = _wait_labels(instance, (DEVICE_NAME,), 30)
            evidence["reopen_password_post"] = _request_summary(reopened_login)
            evidence["reopen_authenticated_me"] = _request_summary(reopened_me)
            evidence["reopened_session"] = reopened_me
            evidence["reopen_device_visible"] = bool(labels)
            evidence["reopen_login_visible_texts"] = _node_labels(instance)[:80]
            chrome_pid = _pidof(instance, browser_package)
            evidence["chrome_pid_reopened"] = chrome_pid
            if not chrome_pid:
                raise Failure("Chrome process is not running after password-required reopen")
            log(
                "[reopen] password-required (not session-restored): new UI password POST 200; "
                "subsequent /api/me 200 with session and same device visible"
            )
            if args.require_browser_session:
                raise Failure(
                    "full stop + Chrome stop required a new password; "
                    "browser session was not preserved (password-required)"
                )
            if not args.also_stop_chrome:
                raise Failure(
                    "App-only restart required a new password; "
                    "no passwordless session was proven (password-required)"
                )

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
        smoke.add_hook("after_relay", after_relay)
        smoke.add_hook("after_relay_restart", after_relay_restart)
        smoke.add_hook("before_cleanup", before_cleanup)
        smoke.run_all()
    except Failure as exc:
        error = str(exc)
    except KeyboardInterrupt:
        error = "interrupted"
    except Exception as exc:  # noqa: BLE001
        error = f"{type(exc).__name__}: {exc}"
    finally:
        if error and smoke is not None:
            failure = {
                "foreground_package": "",
                "visible_texts": [],
                "buttons": [],
                "proxy_requests": [],
                "unauthenticated_paths": [],
            }
            try:
                failure["foreground_package"] = smoke.focus_package()
            except Exception as exc:  # noqa: BLE001
                failure["foreground_package"] = f"<error: {type(exc).__name__}>"
            try:
                failure["visible_texts"] = _node_labels(smoke)[:120]
            except Exception as exc:  # noqa: BLE001
                failure["visible_texts"] = [f"<error: {type(exc).__name__}>"]
            try:
                failure["buttons"] = _button_descriptors(smoke)
            except Exception as exc:  # noqa: BLE001
                failure["buttons"] = [f"<error: {type(exc).__name__}>"]
            if proxy is not None:
                records = proxy.requests()
                failure["proxy_requests"] = records[-80:]
                paths: list[str] = []
                for record in records:
                    if not record.get("authenticated"):
                        path = record.get("path", "")
                        if path not in paths:
                            paths.append(path)
                failure["unauthenticated_paths"] = paths[-80:]
            if relay_log is not None and relay_log.is_file():
                failure["relay_log_tail"] = tail(relay_log, 4000)
            evidence["failure"] = failure
        if smoke is not None:
            try:
                cleanup_errors = smoke.cleanup()
            except Exception as exc:  # noqa: BLE001
                cleanup_errors = [f"cleanup crashed: {type(exc).__name__}: {exc}"]
            evidence.update(smoke.evidence_data)
        if relay_proc is not None and relay_log is not None:
            stop_process(relay_proc, relay_log, "Relay")
        if relay_output is not None:
            try:
                relay_output.close()
            except Exception:
                pass
        if proxy is not None:
            proxy.close()
        if not args.keep:
            shutil.rmtree(work, ignore_errors=True)
        else:
            log(f"[keep] isolated work kept: {work}")

    log("EVIDENCE: " + json.dumps(redact(evidence), ensure_ascii=False, sort_keys=True))
    if error:
        if smoke is not None:
            log("[emulator log tail]\n" + redact(smoke.emulator_tail()))
        log(f"RESULT: FAIL - {redact(error)}")
        return 130 if error == "interrupted" else 1
    if cleanup_errors:
        log("RESULT: FAIL - cleanup: " + redact("; ".join(cleanup_errors)))
        return 1
    log("RESULT: PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
