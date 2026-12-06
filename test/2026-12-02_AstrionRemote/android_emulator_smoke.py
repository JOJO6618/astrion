#!/usr/bin/env python3
"""Astrion Remote Android emulator smoke test.

Isolation contract:
  * ANDROID_USER_HOME / ANDROID_AVD_HOME / HOME / Java user.home are all
    temporary; the test creates and deletes only its own AVD.
  * adb runs on a non-default port; every device command carries -s <serial>.
  * The default adb server and any real device are never addressed.

Checks:
  1. install the debug APK and launch MainActivity
  2. connection form exists (title, address field, connect button)
  3. a non-HTTPS address shows the exact local validation error
  4. force-stop then cold-start shows the form again
  5. optional --relay-url: a reachable HTTPS Relay origin is accepted
     (saved origin preference and/or a browser intent)

No sdkmanager, no downloads. The requested system image must already exist.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path
from urllib.parse import urlsplit

APP_ID = "com.cyjai.astrion.remote"
ACTIVITY = ".MainActivity"
IMAGE = "system-images;android-36.1;google_apis_playstore;arm64-v8a"
IMAGE_DIR = Path("system-images/android-36.1/google_apis_playstore/arm64-v8a")
IMAGE_REL = IMAGE_DIR.as_posix() + "/"
TARGET = IMAGE.split(";")[1]
DEFAULT_JBR = Path("/Applications/Android Studio.app/Contents/jbr/Contents/Home")
SCRIPT_DIR = Path(__file__).resolve().parent
DEFAULT_APK = SCRIPT_DIR.parents[1] / "android-remote/app/build/outputs/apk/debug/app-debug.apk"
VALIDATION_ERROR = "连接失败。请输入 HTTPS 服务器地址，可包含端口"


class Failure(RuntimeError):
    pass


def log(message: str) -> None:
    print(message, flush=True)


def port_free(port: int) -> bool:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            sock.bind(("127.0.0.1", port))
            return True
        except OSError:
            return False


def port_open(port: int) -> bool:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.settimeout(0.3)
        return sock.connect_ex(("127.0.0.1", port)) == 0


def pick_port(start: int, count: int) -> int:
    for port in range(start, start + count):
        if port_free(port):
            return port
    raise Failure(f"no free port in {start}..{start + count - 1}")


def pick_emulator_port() -> int:
    for port in range(5576, 5585, 2):
        if port_free(port) and port_free(port + 1):
            return port
    raise Failure("no free emulator console port pair in 5576..5584")


def default_sdk() -> Path:
    for key in ("ANDROID_SDK_ROOT", "ANDROID_HOME"):
        value = os.environ.get(key)
        if value:
            return Path(value)
    return Path.home() / "Library/Android/sdk"


def default_java() -> Path:
    value = os.environ.get("JAVA_HOME")
    if value and (Path(value) / "bin/java").is_file():
        return Path(value)
    return DEFAULT_JBR


def relay_origin(value: str) -> str:
    raw = value.strip()
    try:
        parsed = urlsplit(raw)
        host = parsed.hostname
        parsed.port
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"invalid --relay-url: {exc}")
    if (
        parsed.scheme != "https"
        or not host
        or parsed.username is not None
        or parsed.password is not None
        or parsed.query
        or parsed.fragment
        or parsed.path not in ("", "/")
        or any(ch.isspace() for ch in raw)
    ):
        raise argparse.ArgumentTypeError("--relay-url must be a bare HTTPS origin")
    return raw[:-1] if raw.endswith("/") else raw


def same_origin(left: str, right: str) -> bool:
    try:
        a = urlsplit(left)
        b = urlsplit(right)
        return (
            a.scheme,
            a.hostname,
            a.port or 443,
            a.path.rstrip("/"),
        ) == (
            b.scheme,
            b.hostname,
            b.port or 443,
            b.path.rstrip("/"),
        )
    except ValueError:
        return False


class SmokeTest:
    def __init__(self, args: argparse.Namespace):
        self.args = args
        self.deadline = time.monotonic() + args.timeout
        self.sdk = args.sdk_root.expanduser().resolve()
        self.java_home = args.java_home.expanduser().resolve()
        self.apk = args.apk.expanduser().resolve()
        self.adb_bin = self.sdk / "platform-tools/adb"
        self.emulator_bin = self.sdk / "emulator/emulator"
        # Derive the image path from the package name so a userdebug Google
        # APIs image can be tested without touching the Play Store default.
        self.image = getattr(args, "image", None) or IMAGE
        parts = self.image.split(";")
        if len(parts) != 4:
            raise Failure(f"invalid system image package: {self.image!r}")
        self.target = parts[1]
        self.tag_id = parts[2]
        image_dir = getattr(args, "image_dir", None)
        self.image_rel = Path(image_dir) if image_dir else Path("/".join(parts))
        self.image_dir = self.sdk / self.image_rel

        self.adb_port = pick_port(5137, 100)
        self.console_port = pick_emulator_port()
        self.serial = f"emulator-{self.console_port}"
        self.avd_name = f"astrion_smoke_{os.getpid()}"
        self.tmp = Path(tempfile.mkdtemp(prefix="astrion-android-smoke-"))
        self.home = self.tmp / "home"
        # Official hierarchy: HOME/.android -> EMULATOR_HOME -> avd/.
        # Keeping it under HOME also covers tools that ignore ANDROID_AVD_HOME
        # and fall back to $HOME/.android/avd.
        self.user_home = self.home / ".android"
        self.emulator_home = self.user_home
        self.avd_home = self.user_home / "avd"
        self.tmpdir = self.tmp / "tmp"
        for directory in (self.home, self.user_home, self.avd_home, self.tmpdir):
            directory.mkdir(parents=True, exist_ok=True)
        self.avd_dir = self.avd_home / f"{self.avd_name}.avd"
        self.avd_ini = self.avd_home / f"{self.avd_name}.ini"

        self.proc: subprocess.Popen | None = None
        self.emulator_log = self.tmp / "emulator.log"
        self.log_file = None
        self.adb_started = False
        # Optional test-driver hooks; the smoke test itself registers none.
        self.hooks: dict[str, object] = {}
        self.evidence_data = {
            "serial": self.serial,
            "adb_port": self.adb_port,
            "avd_name": self.avd_name,
            "apk": str(self.apk),
        }
        self.env = self._env()

    def _env(self) -> dict:
        env = os.environ.copy()
        for key in (
            "ANDROID_SERIAL",
            "ANDROID_ADB_SERVER_PORT",
            "ADB_SERVER_SOCKET",
            "ADB_VENDOR_KEYS",
            "ANDROID_USER_HOME",
            "ANDROID_AVD_HOME",
            "ANDROID_EMULATOR_HOME",
            "ANDROID_PREFS_ROOT",
            "ANDROID_SDK_HOME",
            "ANDROID_SDK_ROOT",
            "ANDROID_HOME",
            "JAVA_HOME",
            "JAVA_OPTS",
            "JAVA_TOOL_OPTIONS",
            "JDK_JAVA_OPTIONS",
            "_JAVA_OPTIONS",
            "HOME",
            "TMPDIR",
        ):
            env.pop(key, None)
        env.update(
            {
                "HOME": str(self.home),
                "TMPDIR": str(self.tmpdir),
                "JAVA_HOME": str(self.java_home),
                # Pin Java tools' user.home to the temp dir as well.
                "JAVA_TOOL_OPTIONS": f"-Duser.home={self.home}",
                "JAVA_OPTS": f"-Duser.home={self.home}",
                "ANDROID_SDK_ROOT": str(self.sdk),
                "ANDROID_HOME": str(self.sdk),
                "ANDROID_USER_HOME": str(self.user_home),
                "ANDROID_EMULATOR_HOME": str(self.emulator_home),
                "ANDROID_AVD_HOME": str(self.avd_home),
                "ANDROID_PREFS_ROOT": str(self.user_home),
                "ANDROID_ADB_SERVER_PORT": str(self.adb_port),
                # Safety net: even an adb call without -s targets our emulator.
                "ANDROID_SERIAL": self.serial,
            }
        )
        env["PATH"] = os.pathsep.join(
            [
                str(self.sdk / "platform-tools"),
                str(self.sdk / "emulator"),
                str(self.sdk / "cmdline-tools/latest/bin"),
                str(self.java_home / "bin"),
                env.get("PATH", ""),
            ]
        )
        return env

    def run(
        self,
        cmd: list,
        timeout: float,
        *,
        check: bool = True,
        input_text: str | None = None,
        ignore_deadline: bool = False,
    ) -> subprocess.CompletedProcess:
        cmd = [str(part) for part in cmd]
        if not ignore_deadline:
            remaining = self.deadline - time.monotonic()
            if remaining <= 0:
                raise Failure(f"overall timeout ({self.args.timeout}s) exceeded")
            timeout = min(timeout, max(1.0, remaining))
        try:
            done = subprocess.run(
                cmd,
                env=self.env,
                cwd=str(self.tmp),
                input=input_text,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout,
            )
        except subprocess.TimeoutExpired:
            raise Failure(f"timeout: {' '.join(cmd)}")
        except OSError as exc:
            raise Failure(f"cannot run {cmd[0]}: {exc}")
        if check and done.returncode != 0:
            raise Failure(
                f"command failed ({done.returncode}): {' '.join(cmd)}\n"
                f"{(done.stdout or '').strip()[-1500:]}"
            )
        return done

    def adb(
        self,
        *args,
        timeout: float = 30,
        check: bool = True,
        ignore_deadline: bool = False,
    ):
        return self.run(
            [self.adb_bin, "-P", str(self.adb_port), *args],
            timeout,
            check=check,
            ignore_deadline=ignore_deadline,
        )

    def adb_shell(self, *args, timeout: float = 30, check: bool = True):
        return self.run(
            [
                self.adb_bin,
                "-P",
                str(self.adb_port),
                "-s",
                self.serial,
                "shell",
                *args,
            ],
            timeout,
            check=check,
        )

    def add_hook(self, name: str, callback) -> None:
        self.hooks[name] = callback

    def run_hook(self, name: str, *args) -> None:
        callback = self.hooks.get(name)
        if callback is not None:
            callback(self, *args)

    def cmdline_tools_versions(self) -> list[str]:
        root = self.sdk / "cmdline-tools"
        found = []
        if not root.is_dir():
            return found
        for directory in sorted(root.iterdir()):
            if not directory.is_dir():
                continue
            if not any(
                (directory / f"bin/{name}").is_file()
                for name in ("avdmanager", "sdkmanager")
            ):
                continue
            revision = "?"
            props = directory / "source.properties"
            if props.is_file():
                text = props.read_text(encoding="utf-8", errors="replace")
                match = re.search(r"^\s*Pkg\.Revision\s*=\s*(.+)$", text, re.MULTILINE)
                if match:
                    revision = match.group(1).strip()
            found.append(f"{directory.name} (Pkg.Revision={revision})")
        return found

    def preflight(self) -> None:
        for path, label in (
            (self.adb_bin, "adb"),
            (self.emulator_bin, "emulator"),
        ):
            if not path.is_file():
                raise Failure(f"{label} not found: {path}")
        if not self.image_dir.is_dir():
            raise Failure(f"system image not installed: {self.image_dir}")
        if not (self.image_dir / "build.prop").is_file():
            raise Failure(f"system image is incomplete (no build.prop): {self.image_dir}")
        if not any(
            (self.image_dir / name).is_file()
            for name in ("system.img", "system-qemu.img", "system.img.qcow2")
        ):
            raise Failure(f"system image has no system.img: {self.image_dir}")
        if not self.apk.is_file():
            raise Failure(f"APK not found: {self.apk}")

        tools = self.cmdline_tools_versions()
        self.evidence_data["cmdline_tools"] = tools
        log("[tools] " + ("; ".join(tools) if tools else "<no cmdline-tools>"))
        self.evidence_data["avd_creation"] = "manual-temp"
        log("[avd] creation=manual-temp (avoids SDK XML v4 avdmanager issue)")

        with zipfile.ZipFile(self.apk) as archive:
            names = set(archive.namelist())
        if "AndroidManifest.xml" not in names or "classes.dex" not in names:
            raise Failure(f"not a complete APK: {self.apk}")
        digest = hashlib.sha256(self.apk.read_bytes()).hexdigest()
        self.evidence_data["apk_sha256"] = digest
        self.evidence_data["apk_size"] = self.apk.stat().st_size
        log(f"[apk] {self.apk} ({self.apk.stat().st_size} bytes, sha256={digest})")

        java = self.java_home / "bin/java"
        if not java.is_file():
            raise Failure(f"java not found: {java}")
        props = self.run(
            [java, "-XshowSettings:properties", "-version"], 30, check=False
        ).stdout
        match = re.search(r"^\s*user\.home = (.+)$", props, re.MULTILINE)
        if not match:
            raise Failure(f"cannot read java user.home:\n{props[-1000:]}")
        java_home_value = Path(match.group(1).strip()).resolve()
        if java_home_value != self.home.resolve():
            raise Failure(
                f"java user.home is not isolated: {java_home_value} != {self.home}"
            )
        log(f"[java] user.home={java_home_value}")
        log(f"[avd] ANDROID_USER_HOME={self.user_home}")
        log(f"[avd] ANDROID_EMULATOR_HOME={self.emulator_home}")
        log(f"[avd] ANDROID_AVD_HOME={self.avd_home}")

        self.adb_started = True
        self.adb("start-server", timeout=60)
        if not port_open(self.adb_port):
            raise Failure(f"isolated adb server did not bind port {self.adb_port}")
        log(f"[adb] isolated server on 127.0.0.1:{self.adb_port}")
        devices = self.adb("devices", timeout=30).stdout.strip()
        log(f"[adb] devices before test:\n{devices}")
        self.evidence_data["adb_devices_before"] = devices

    def create_avd(self) -> None:
        log(f"[avd] creating minimal AVD {self.avd_name} from {self.image}")
        if self.avd_dir.exists():
            shutil.rmtree(self.avd_dir)
        self.avd_dir.mkdir(parents=True)

        # The root ini points at the content dir by absolute path. Intentionally
        # no path.rel: some emulator versions resolve path.rel against
        # $HOME/.android and ignore ANDROID_AVD_HOME.
        self.avd_ini.write_text(
            "\n".join(
                [
                    "avd.ini.encoding=UTF-8",
                    f"path={self.avd_dir}",
                    f"target={self.target}",
                    "",
                ]
            ),
            encoding="utf-8",
        )

        playstore = self.tag_id == "google_apis_playstore"
        tag_display = "Google Play" if playstore else "Google APIs"
        image_rel = self.image_rel.as_posix() + "/"
        config = f"""AvdId={self.avd_name}
PlayStore.enabled={str(playstore).lower()}
abi.type=arm64-v8a
avd.ini.displayname={self.avd_name}
avd.ini.encoding=UTF-8
disk.dataPartition.size=6G
fastboot.forceColdBoot=yes
fastboot.forceFastBoot=no
hw.accelerometer=yes
hw.arc=false
hw.audioInput=no
hw.audioOutput=no
hw.battery=yes
hw.camera.back=none
hw.camera.front=none
hw.cpu.arch=arm64
hw.cpu.ncore=4
hw.dPad=no
hw.device.manufacturer=Google
hw.device.name=pixel_6
hw.gps=yes
hw.gpu.enabled=yes
hw.gpu.mode=auto
hw.initialOrientation=Portrait
hw.keyboard=yes
hw.lcd.density=420
hw.lcd.height=2400
hw.lcd.width=1080
hw.mainKeys=no
hw.ramSize=2048
hw.sdCard=no
hw.sensors.orientation=yes
hw.sensors.proximity=yes
hw.trackBall=no
image.sysdir.1={image_rel}
runtime.network.latency=none
runtime.network.speed=full
showDeviceFrame=no
skin.dynamic=yes
skin.name=1080x2400
skin.path=_no_skin
tag.display={tag_display}
tag.displaynames={tag_display}
tag.id={self.tag_id}
tag.ids={self.tag_id}
target={self.target}
vm.heapSize=256
"""
        config_path = self.avd_dir / "config.ini"
        config_path.write_text(config, encoding="utf-8")

        ini_text = self.avd_ini.read_text(encoding="utf-8")
        config_text = config_path.read_text(encoding="utf-8")
        if f"path={self.avd_dir}" not in ini_text:
            raise Failure(f"AVD ini has no absolute path: {self.avd_ini}")
        if f"image.sysdir.1={image_rel}" not in config_text:
            raise Failure(f"AVD config has wrong image.sysdir.1: {config_path}")
        if not (self.sdk / self.image_rel).is_dir():
            raise Failure(f"image.sysdir.1 does not resolve: {self.sdk / self.image_rel}")

        log(f"[avd] ini: {self.avd_ini}")
        log(f"[avd] config: {config_path} (image.sysdir.1={image_rel})")
        self.evidence_data["avd_dir"] = str(self.avd_dir)
        self.evidence_data["avd_ini"] = str(self.avd_ini)
        self.evidence_data["avd_image"] = f"image.sysdir.1={image_rel}"

    def start_emulator(self) -> None:
        cmd = [
            self.emulator_bin,
            "-avd",
            self.avd_name,
            "-port",
            str(self.console_port),
            "-no-window",
            "-no-audio",
            "-no-boot-anim",
            "-no-snapshot",
            "-wipe-data",
            "-gpu",
            getattr(self.args, "gpu", "swiftshader_indirect"),
            "-camera-back",
            "none",
            "-camera-front",
            "none",
            "-no-metrics",
        ]
        if getattr(self.args, "writable_system", False):
            # Needed only for the throwaway system CA in the TLS driver.
            cmd.append("-writable-system")
        log(f"[emulator] {self.serial} (console {self.console_port})")
        self.log_file = open(self.emulator_log, "w", encoding="utf-8", errors="replace")
        self.proc = subprocess.Popen(
            [str(part) for part in cmd],
            env=self.env,
            cwd=str(self.tmp),
            stdout=self.log_file,
            stderr=subprocess.STDOUT,
            start_new_session=True,
        )

    def wait_device(self) -> None:
        end = min(self.deadline, time.monotonic() + 120)
        while time.monotonic() < end:
            if self.proc and self.proc.poll() is not None:
                raise Failure(f"emulator exited early\n{self.emulator_tail()}")
            out = self.adb("devices", timeout=15, check=False).stdout
            if re.search(rf"^{re.escape(self.serial)}\s+device\b", out, re.MULTILINE):
                log(f"[adb] {self.serial} online")
                return
            time.sleep(2)
        raise Failure(f"{self.serial} did not become an adb device")

    def wait_boot(self) -> None:
        end = min(self.deadline, time.monotonic() + self.args.boot_timeout)
        started = time.monotonic()
        while time.monotonic() < end:
            if self.proc and self.proc.poll() is not None:
                raise Failure(f"emulator exited during boot\n{self.emulator_tail()}")
            boot = self.adb_shell(
                "getprop", "sys.boot_completed", timeout=15, check=False
            ).stdout.strip()
            if boot == "1":
                log(f"[boot] completed in {time.monotonic() - started:.1f}s")
                self.evidence_data["boot_seconds"] = round(
                    time.monotonic() - started, 1
                )
                break
            time.sleep(3)
        else:
            raise Failure(f"boot timeout\n{self.emulator_tail()}")

        for _ in range(30):
            if "package:" in self.adb_shell(
                "pm", "path", "android", timeout=15, check=False
            ).stdout:
                break
            time.sleep(2)
        else:
            raise Failure("package manager did not become ready")

        for prop in ("ro.build.version.release", "ro.build.version.sdk"):
            value = self.adb_shell(
                "getprop", prop, timeout=15, check=False
            ).stdout.strip()
            self.evidence_data[prop] = value
            log(f"[device] {prop}={value}")

    def prepare(self) -> None:
        commands = [
            ("input", "keyevent", "224"),
            ("wm", "dismiss-keyguard"),
            ("settings", "put", "global", "device_provisioned", "1"),
            ("settings", "put", "secure", "user_setup_complete", "1"),
            ("settings", "put", "secure", "show_ime_with_hard_keyboard", "0"),
            ("pm", "disable-user", "--user", "0", "com.google.android.setupwizard"),
            ("am", "force-stop", "com.google.android.setupwizard"),
        ]
        for command in commands:
            self.adb_shell(*command, timeout=20, check=False)
        ime_list = self.adb_shell("ime", "list", "-s", timeout=15, check=False).stdout
        for line in ime_list.splitlines():
            if "/" in line:
                self.adb_shell("ime", "disable", line.strip(), timeout=15, check=False)

    def install(self) -> None:
        out = self.adb(
            "-s", self.serial, "install", "-r", "-t", str(self.apk), timeout=300
        ).stdout.strip()
        if "Success" not in out:
            raise Failure(f"adb install failed:\n{out}")
        path = self.adb_shell("pm", "path", APP_ID, timeout=30).stdout.strip()
        if not path.startswith("package:"):
            raise Failure(f"package not installed: {path!r}")
        log(f"[install] Success; {path}")
        self.evidence_data["install"] = "Success"
        self.evidence_data["package_path"] = path

    def ui_xml(self) -> str:
        remote = "/sdcard/astrion_smoke_ui.xml"
        for _ in range(3):
            self.adb_shell("rm", "-f", remote, timeout=10, check=False)
            self.adb_shell("uiautomator", "dump", remote, timeout=30, check=False)
            xml = self.adb(
                "-s", self.serial, "exec-out", "cat", remote, timeout=30, check=False
            ).stdout.lstrip("\ufeff \r\n\t")
            if xml.startswith("<?xml"):
                return xml
            time.sleep(1)
        raise Failure("uiautomator dump failed")

    def nodes(self) -> list[dict]:
        try:
            root = ET.fromstring(self.ui_xml())
        except ET.ParseError as exc:
            raise Failure(f"cannot parse UI XML: {exc}")
        return [
            {
                "text": node.get("text", ""),
                "desc": node.get("content-desc", ""),
                "class": node.get("class", ""),
                "resource_id": node.get("resource-id", ""),
                "bounds": node.get("bounds", ""),
                "enabled": node.get("enabled", "true") != "false",
                "clickable": node.get("clickable", "false") == "true",
                "password": node.get("password", "false") == "true",
                "checkable": node.get("checkable", "false") == "true",
                "checked": node.get("checked", "false") == "true",
                "focusable": node.get("focusable", "false") == "true",
            }
            for node in root.iter("node")
        ]

    def form(self, nodes: list[dict]):
        edits = [
            node
            for node in nodes
            if node["class"].endswith("EditText")
            and node["desc"].strip() == "Astrion 服务器地址"
        ]
        buttons = [
            node
            for node in nodes
            if node["class"].endswith("Button") and node["text"].strip() == "连接"
        ]
        heading = any(node["text"].strip() == "Astrion Remote" for node in nodes)
        return edits, buttons, heading

    def wait_form(self, timeout: float):
        end = min(self.deadline, time.monotonic() + timeout)
        last_texts: list[str] = []
        while time.monotonic() < end:
            try:
                nodes = self.nodes()
            except Failure:
                time.sleep(1)
                continue
            last_texts = [node["text"] for node in nodes if node["text"].strip()]
            edits, buttons, heading = self.form(nodes)
            if edits and buttons and heading:
                return edits[0], buttons[0], last_texts
            time.sleep(1)
        raise Failure(f"connection form not found; last texts={last_texts!r}")

    def tap(self, node: dict) -> None:
        match = re.match(r"\[(\d+),(\d+)\]\[(\d+),(\d+)\]", node["bounds"])
        if not match:
            raise Failure(f"bad bounds: {node['bounds']!r}")
        x1, y1, x2, y2 = map(int, match.groups())
        self.adb_shell(
            "input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2), timeout=15
        )

    def submit(self, value: str) -> None:
        edit, _, _ = self.wait_form(30)
        self.tap(edit)
        self.adb_shell("input", "text", value, timeout=30)
        self.adb_shell("input", "keyevent", "111", timeout=10, check=False)

        nodes = self.nodes()
        edits, buttons, _ = self.form(nodes)
        if not edits or value not in edits[0]["text"]:
            raise Failure(
                f"input text not observed: expected {value!r}, "
                f"got {edits[0]['text'] if edits else None!r}"
            )
        if not buttons:
            raise Failure("connect button disappeared after input")
        self.tap(buttons[0])

    def texts(self) -> list[str]:
        return [node["text"] for node in self.nodes() if node["text"].strip()]

    def wait_text(self, needle: str, timeout: float) -> list[str]:
        end = min(self.deadline, time.monotonic() + timeout)
        last: list[str] = []
        while time.monotonic() < end:
            try:
                last = self.texts()
            except Failure:
                time.sleep(1)
                continue
            if any(needle in text for text in last):
                return last
            time.sleep(1)
        raise Failure(f"text {needle!r} not found; last texts={last!r}")

    def launch(self) -> None:
        out = self.adb_shell(
            "am", "start", "-W", "-n", f"{APP_ID}/{ACTIVITY}", timeout=120
        ).stdout
        if "Status: ok" not in out:
            raise Failure(f"am start failed:\n{out.strip()[-1000:]}")
        self.wait_form(30)
        log("[launch] MainActivity is foreground and form is visible")

    def invalid_address(self) -> None:
        self.submit("http://example.com")
        found = self.wait_text("请输入 HTTPS 服务器地址", 20)
        status = next(text for text in found if "请输入 HTTPS 服务器地址" in text)
        if status != VALIDATION_ERROR:
            raise Failure(f"unexpected validation status: {status!r}")
        log(f"[invalid] exact status={status!r}")
        self.evidence_data["invalid_status"] = status

    def pidof(self) -> str:
        return self.adb_shell("pidof", APP_ID, timeout=15, check=False).stdout.strip()

    def force_stop_restart(self, label: str) -> None:
        before = self.pidof()
        if not before:
            raise Failure(f"{label}: app not running before force-stop")
        self.adb_shell("am", "force-stop", APP_ID, timeout=30)
        end = min(self.deadline, time.monotonic() + 10)
        after = before
        while time.monotonic() < end:
            after = self.pidof()
            if not after:
                break
            time.sleep(0.5)
        if after:
            raise Failure(f"{label}: process {after} survived force-stop")
        self.run_hook("while_app_stopped", label)

        self.adb_shell(
            "am", "start", "-W", "-n", f"{APP_ID}/{ACTIVITY}", timeout=120
        )
        self.wait_form(30)
        restarted = self.pidof()
        if not restarted:
            raise Failure(f"{label}: app did not start again")
        log(f"[restart] {label}: pid {before} -> none -> {restarted}; form visible")
        self.evidence_data[f"restart_{label}"] = {
            "pid_before": before,
            "pid_restarted": restarted,
        }

    def pref_origin(self) -> str:
        out = self.adb_shell(
            "run-as",
            APP_ID,
            "cat",
            "shared_prefs/MainActivity.xml",
            timeout=15,
            check=False,
        ).stdout
        match = re.search(r'name="origin">([^<]*)<', out)
        return match.group(1) if match else ""

    def focus_package(self) -> str:
        out = self.adb_shell("dumpsys", "window", timeout=30, check=False).stdout
        for line in out.splitlines():
            if "mCurrentFocus=" in line:
                match = re.search(r"u0 ([A-Za-z0-9_.]+)/", line)
                if match:
                    return match.group(1)
        return ""

    def relay(self, url: str) -> None:
        self.submit(url)
        end = min(self.deadline, time.monotonic() + self.args.relay_timeout)
        last_texts: list[str] = []
        last_focus = ""
        while time.monotonic() < end:
            try:
                last_texts = self.texts()
            except Failure:
                last_texts = []
            errors = [
                text
                for text in last_texts
                if text.startswith("连接失败。") or "请安装支持 HTTPS 的浏览器" in text
            ]
            if errors:
                raise Failure(f"relay rejected: {errors[0]!r}")

            saved = self.pref_origin()
            last_focus = self.focus_package()
            if saved and same_origin(saved, url):
                log(f"[relay] accepted; saved origin={saved!r}; focus={last_focus!r}")
                self.evidence_data["relay"] = {
                    "saved_origin": saved,
                    "focus": last_focus,
                }
                return
            if last_focus != APP_ID and (
                "chrome" in last_focus.lower() or "browser" in last_focus.lower()
            ):
                log(f"[relay] accepted; browser focus={last_focus!r}")
                self.evidence_data["relay"] = {
                    "saved_origin": saved,
                    "focus": last_focus,
                }
                return
            time.sleep(2)
        raise Failure(
            f"relay success not observed; focus={last_focus!r}, "
            f"last texts={last_texts!r}"
        )

    def emulator_tail(self, lines: int = 40) -> str:
        try:
            if self.emulator_log.is_file():
                return "\n".join(
                    self.emulator_log.read_text(errors="replace").splitlines()[-lines:]
                )
        except OSError:
            pass
        return "<no emulator log>"

    def run_all(self) -> None:
        self.preflight()
        self.create_avd()
        self.start_emulator()
        self.wait_device()
        self.wait_boot()
        self.run_hook("after_boot")
        self.prepare()
        self.install()
        self.launch()
        self.invalid_address()
        self.force_stop_restart("after-invalid")
        if self.args.relay_url:
            self.relay(self.args.relay_url)
            self.run_hook("after_relay", self.args.relay_url)
            self.force_stop_restart("after-relay")
            self.run_hook("after_relay_restart", self.args.relay_url)
        else:
            log("[relay] skipped (no --relay-url)")
            self.evidence_data["relay"] = "skipped"

    def cleanup(self) -> list[str]:
        errors = []
        try:
            self.run_hook("before_cleanup")
        except Exception as exc:  # noqa: BLE001 - cleanup continues
            errors.append(f"before_cleanup hook: {type(exc).__name__}: {exc}")
        log("[cleanup] removing test emulator, AVD and isolated adb server")
        if self.proc and self.proc.poll() is None:
            # Host command, not `adb shell`: adb -s <serial> emu kill
            self.adb(
                "-s",
                self.serial,
                "emu",
                "kill",
                timeout=15,
                check=False,
                ignore_deadline=True,
            )
            try:
                self.proc.wait(timeout=15)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(os.getpgid(self.proc.pid), signal.SIGTERM)
                    self.proc.wait(timeout=8)
                except (OSError, subprocess.TimeoutExpired):
                    try:
                        os.killpg(os.getpgid(self.proc.pid), signal.SIGKILL)
                        self.proc.wait(timeout=5)
                    except (OSError, subprocess.TimeoutExpired):
                        errors.append("emulator did not exit")

        if self.log_file:
            self.log_file.close()
            self.log_file = None

        if self.adb_started:
            done = self.adb(
                "kill-server", timeout=30, check=False, ignore_deadline=True
            )
            if done.returncode != 0:
                errors.append("adb kill-server failed")

        for path in (self.avd_dir, self.avd_ini):
            try:
                if path.is_dir():
                    shutil.rmtree(path, ignore_errors=True)
                elif path.exists():
                    path.unlink()
            except OSError as exc:
                errors.append(f"cannot remove {path}: {exc}")

        try:
            if self.tmp.exists():
                shutil.rmtree(self.tmp, ignore_errors=True)
        except OSError as exc:
            errors.append(f"cannot remove temp dir: {exc}")
        if self.tmp.exists():
            errors.append(f"temp dir remains: {self.tmp}")

        ports = (self.adb_port, self.console_port, self.console_port + 1)
        end = time.monotonic() + 10
        while time.monotonic() < end and any(port_open(p) for p in ports):
            time.sleep(0.5)
        for port in ports:
            if port_open(port):
                errors.append(f"port {port} still open")

        if errors:
            log("[cleanup] FAILED: " + "; ".join(errors))
        else:
            log("[cleanup] emulator stopped, AVD deleted, adb stopped, temp dir removed")
        self.evidence_data["cleanup"] = errors or "ok"
        return errors


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--apk", type=Path, default=DEFAULT_APK)
    p.add_argument("--sdk-root", type=Path, default=default_sdk())
    p.add_argument("--java-home", type=Path, default=default_java())
    p.add_argument("--relay-url", type=relay_origin, default=None)
    p.add_argument("--gpu", default="swiftshader_indirect")
    p.add_argument("--image", default=IMAGE)
    p.add_argument("--image-dir", type=Path, default=None)
    p.add_argument("--writable-system", action="store_true")
    p.add_argument("--timeout", type=int, default=900)
    p.add_argument("--boot-timeout", type=int, default=600)
    p.add_argument("--relay-timeout", type=int, default=45)
    return p


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    smoke: SmokeTest | None = None
    error = None
    try:
        smoke = SmokeTest(args)
        smoke.run_all()
    except Failure as exc:
        error = str(exc)
    except KeyboardInterrupt:
        error = "interrupted"
    except Exception as exc:  # noqa: BLE001
        error = f"{type(exc).__name__}: {exc}"

    cleanup_errors: list[str] = []
    if smoke:
        try:
            cleanup_errors = smoke.cleanup()
        except Exception as exc:  # noqa: BLE001
            cleanup_errors = [f"cleanup crashed: {type(exc).__name__}: {exc}"]

    if smoke:
        log("EVIDENCE: " + json.dumps(smoke.evidence_data, ensure_ascii=False, sort_keys=True))

    if error:
        if smoke:
            log("[emulator log tail]\n" + smoke.emulator_tail())
        log(f"RESULT: FAIL - {error}")
        return 130 if error == "interrupted" else 1
    if cleanup_errors:
        log("RESULT: FAIL - cleanup: " + "; ".join(cleanup_errors))
        return 1
    log("RESULT: PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
