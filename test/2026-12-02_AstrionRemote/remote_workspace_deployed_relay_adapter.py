#!/usr/bin/env python3
"""Run the two-Host remote-workspace checks against the deployed Relay over SSH.

This is a **local test adapter only**.  It does not read SSH private keys,
read production credentials, or create a Relay on this Mac.  The user reviews
and executes it; this file by itself does not connect anywhere.

The adapter reuses:

* ``remote_workspace_tool_e2e.py`` for the two Hosts, fake local model, and
  all remote-workspace model assertions (through
  ``remote_workspace_relay_adapter.run_checks``);
* ``remote_workspace_relay_adapter.RelayClient`` for the HTTPS account API;
* ``mobile_web_e2e.TlsAuthority`` / ``TlsProxy`` for the local test CA and the
  local TLS termination.

Runtime topology (review before running):

    two Hosts on this Mac
        -> https://localhost:<local-proxy-port>  (throwaway test CA)
        -> local TLS proxy
        -> ssh -N -L 127.0.0.1:<local-tunnel-port>:127.0.0.1:<remote-port>
           (BatchMode=yes, StrictHostKeyChecking=yes)
        -> runuser -u nobody -- bash -s -- ...
        -> /opt/astrion-relay/0.1.0-device-directory-1/astrion-relay
           serve <fresh remote mktemp data> https://localhost:<proxy-port>
           <remote-port>
        -> remote loopback only

The SSH login is root, but every command that starts, inspects, or cleans the
isolated Relay is executed through ``runuser -u nobody -- bash ...``.  The
Relay itself runs as uid ``nobody``; it refuses any other user.  Root is never
allowed to kill a process from the PID reported by the remote side.

The remote Relay uses a fresh ``mktemp -d /tmp/astrion-relay-adapter-*`` data
directory and ``env -i``.  It never points at a production data directory or
database.  The remote wrapper traps EXIT/HUP/INT/TERM and uses a bounded
SIGTERM cleanup.  Before signalling, it verifies that ``/proc/<pid>/cmdline``
matches the deployed binary and the unique data directory, and that the
process uid is ``nobody``.  There is no unconditional ``kill -KILL``.  The
local adapter also performs an idempotent SSH cleanup as ``nobody`` and
verifies the remote directory is gone.

Bootstrap creates an administrator account/invite.  Since
``remote_workspace_relay_adapter.run_checks`` requires a normal (non-admin)
account, the adapter uses that bootstrap administrator to mint a normal
one-time invite through the isolated Relay API, logs the temporary
administrator out, and passes only the normal invite to the shared checks.
The temporary administrator account is not deleted because the Relay API has
no account-deletion endpoint; it lives only in the throwaway remote data
directory.

Strict SSH host verification is mandatory: the adapter always passes
``StrictHostKeyChecking=yes`` and ``BatchMode=yes``.  The target must already
be present in the user's SSH known_hosts (or in ``--ssh-known-hosts``).
``ServerAliveInterval`` / ``ServerAliveCountMax`` and the bounded cleanup
SSH command provide timeout coverage if the session drops abruptly.

Example (review before running; this adapter itself does not connect)::

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_deployed_relay_adapter.py \\
        --self-check

    python3 -B test/2026-12-02_AstrionRemote/remote_workspace_deployed_relay_adapter.py \\
        --ssh-target root@59.110.19.30 \\
        --ssh-known-hosts ~/.ssh/known_hosts \\
        --evidence test/2026-12-02_AstrionRemote/evidence/deployed-relay-{run_id}.txt

Do not put the Relay invite or any credential in command-line arguments or
evidence.  Invite values are read from remote bootstrap stdout, used in
memory, and never printed or written to local logs/evidence.  The remote
bootstrap output file exists only inside the throwaway remote data directory
and is removed with that directory.
"""
from __future__ import annotations

import argparse
import os
import queue
import re
import secrets
import shlex
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import traceback
from argparse import Namespace
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import mobile_web_e2e as base  # noqa: E402
import remote_workspace_relay_adapter as external  # noqa: E402
import remote_workspace_tool_e2e as fixture  # noqa: E402

DEFAULT_SSH_TARGET = "root@59.110.19.30"
DEFAULT_REMOTE_RELAY = "/opt/astrion-relay/0.1.0-device-directory-1/astrion-relay"
DEFAULT_HOST_BINARY = ROOT / "backend-rust" / "target" / "debug" / "astrion-headless"
REMOTE_TMP_PREFIX = "/tmp/astrion-relay-adapter-"
REMOTE_USER = "nobody"
READY_KEYS = ("ASTRION_ROOT", "ASTRION_PORT", "ASTRION_INVITE", "ASTRION_PID")

# This Python fragment is shared by the remote wrapper and the local cleanup
# command.  It is deliberately silent: no cmdline, account name, or invite is
# printed.  Exit codes: 0 = exact match, 3 = already gone/zombie, 4 = refuse.
PROCESS_MATCH_PY = r"""
import os
import sys

pid = int(sys.argv[1])
expected_bin = os.path.realpath(sys.argv[2])
expected_data = os.path.realpath(sys.argv[3])
expected_uid = int(sys.argv[4])
proc = f"/proc/{pid}"
try:
    with open(f"{proc}/status", encoding="utf-8", errors="replace") as handle:
        status = handle.read()
except FileNotFoundError:
    raise SystemExit(3)
except OSError:
    raise SystemExit(4)

state = ""
uids = []
for line in status.splitlines():
    if line.startswith("State:"):
        fields = line.split()
        if len(fields) >= 2:
            state = fields[1]
    elif line.startswith("Uid:"):
        try:
            uids = [int(field) for field in line.split()[1:5]]
        except ValueError:
            uids = []
if state == "Z":
    raise SystemExit(3)
if not uids or any(uid != expected_uid for uid in uids):
    raise SystemExit(4)

try:
    with open(f"{proc}/cmdline", "rb") as handle:
        raw = handle.read()
except FileNotFoundError:
    raise SystemExit(3)
except OSError:
    raise SystemExit(4)
args = [
    part.decode("utf-8", "surrogateescape")
    for part in raw.split(b"\0")
    if part
]
if not args:
    raise SystemExit(3)
if "serve" not in args:
    raise SystemExit(4)
if os.path.realpath(args[0]) != expected_bin:
    raise SystemExit(4)
try:
    exe = os.path.realpath(os.readlink(f"{proc}/exe"))
except OSError:
    raise SystemExit(4)
if exe != expected_bin:
    raise SystemExit(4)
if expected_data not in [os.path.realpath(arg) for arg in args]:
    raise SystemExit(4)
raise SystemExit(0)
"""

# Fed to ``runuser -u nobody -- bash -s -- BIN ORIGIN TEMPLATE PORT`` on the
# remote host.  It starts a fresh mktemp data directory, runs the Relay with
# env -i, watches the SSH session, and cleans up with a verified SIGTERM only.
REMOTE_SCRIPT = (
    r"""
set -eu
umask 077
PATH="${PATH:-/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin}"
export PATH

bin="$1"
origin="$2"
template="$3"
requested_port="$4"

if [ "$(id -un)" != "nobody" ]; then
  echo "refusing: remote Relay wrapper must run as nobody" >&2
  exit 64
fi

command -v python3 >/dev/null 2>&1 || {
  echo "remote python3 is required for loopback port selection/probing" >&2
  exit 69
}
python_bin=$(command -v python3)

case "$bin" in
  /*) ;;
  *)
    echo "remote Relay binary must be an absolute path" >&2
    exit 66
    ;;
esac

root=
data=
relay_pid=
watchdog_pid=

check_relay() {
  "$python_bin" - "$relay_pid" "$bin" "$data" "$(id -u)" <<'PY'
__PROCESS_MATCH__
PY
}

stop_relay() {
  if [ -z "${relay_pid:-}" ]; then
    return 0
  fi
  if check_relay; then
    :
  else
    rc=$?
    if [ "$rc" -eq 3 ]; then
      return 0
    fi
    echo "refusing to signal: relay process does not match its data/binary" >&2
    return 1
  fi

  kill -TERM "$relay_pid" 2>/dev/null || true
  i=0
  while [ "$i" -lt 50 ]; do
    if [ ! -e "/proc/$relay_pid" ]; then
      return 0
    fi
    sleep 0.1
    i=$((i + 1))
  done
  if check_relay; then
    echo "relay stayed alive after SIGTERM; refusing SIGKILL" >&2
    return 1
  else
    rc=$?
    if [ "$rc" -eq 3 ]; then
      return 0
    fi
    echo "refusing to signal: relay process changed during cleanup" >&2
    return 1
  fi
}

cleanup() {
  status=$?
  trap - EXIT HUP INT TERM
  if [ -n "${watchdog_pid:-}" ]; then
    kill -TERM "$watchdog_pid" 2>/dev/null || true
  fi
  safe=0
  case "${root:-}" in
    /tmp/astrion-relay-adapter-*) safe=1 ;;
  esac
  stopped=0
  if [ "$safe" -eq 1 ]; then
    if [ -z "${relay_pid:-}" ]; then
      stopped=1
    else
      if stop_relay; then
        stopped=1
      fi
    fi
    if [ "$stopped" -eq 1 ]; then
      rm -rf -- "$root" || status=1
    fi
  fi
  if [ "$status" -eq 0 ] && [ "$stopped" -ne 1 ]; then
    status=1
  fi
  exit "$status"
}
trap cleanup EXIT HUP INT TERM

root=$(mktemp -d "$template")
case "$root" in
  /tmp/astrion-relay-adapter-*) ;;
  *)
    echo "refusing an unexpected temporary path" >&2
    exit 64
    ;;
esac
data="$root/data"
mkdir -p -- "$data"
cd -- "$root"

if [ "$requested_port" -ne 0 ]; then
  port="$requested_port"
  "$python_bin" - "$port" <<'PY'
import socket
import sys
sock = socket.socket()
try:
    sock.bind(("127.0.0.1", int(sys.argv[1])))
except OSError:
    raise SystemExit(1)
finally:
    sock.close()
PY
  if [ "$?" -ne 0 ]; then
    echo "requested remote loopback port is not free" >&2
    exit 72
  fi
else
  port=$("$python_bin" - <<'PY'
import socket
sock = socket.socket()
sock.bind(("127.0.0.1", 0))
print(sock.getsockname()[1])
sock.close()
PY
  )
fi

[ -x "$bin" ] || {
  echo "deployed Relay is not executable by nobody" >&2
  exit 66
}

env -i PATH="$PATH" HOME="$root" "$bin" bootstrap "$data" > "$root/bootstrap.out" 2>&1
invite=$(tail -n 1 "$root/bootstrap.out" | tr -d '\r\n')
if [ "${#invite}" -ne 43 ]; then
  echo "deployed Relay bootstrap failed" >&2
  exit 65
fi

env -i PATH="$PATH" HOME="$root" "$bin" serve "$data" "$origin" "$port" > "$root/relay.log" 2>&1 &
relay_pid=$!

# Watch the wrapper's SSH parent without ps.  On Linux, /proc/<pid>/stat
# gives the current parent; if the SSH/runuser parent disappears or the
# wrapper is reparented, signal only this wrapper (never a raw relay PID).
session_parent=$PPID
if [ -z "$session_parent" ] || [ "$session_parent" = "1" ]; then
  echo "refusing: SSH session parent is not available" >&2
  exit 70
fi
"$python_bin" - "$relay_pid" "$$" "$session_parent" <<'PY' &
import os
import signal
import sys
import time

relay_pid = int(sys.argv[1])
wrapper_pid = int(sys.argv[2])
initial_parent = int(sys.argv[3])
while True:
    if not os.path.exists(f"/proc/{relay_pid}"):
        break
    try:
        with open(f"/proc/{wrapper_pid}/stat", encoding="utf-8") as handle:
            stat = handle.read()
        tail = stat.rsplit(")", 1)[1].split()
        current_parent = int(tail[1])
    except Exception:
        break
    if current_parent != initial_parent:
        try:
            os.kill(wrapper_pid, signal.SIGTERM)
        except OSError:
            pass
        break
    time.sleep(2)
PY
watchdog_pid=$!

if ! "$python_bin" - "$port" <<'PY'
import socket
import sys
import time
port = int(sys.argv[1])
deadline = time.monotonic() + 15.0
while time.monotonic() < deadline:
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=0.2):
            raise SystemExit(0)
    except OSError:
        time.sleep(0.05)
raise SystemExit(1)
PY
then
  echo "deployed Relay did not open its loopback port" >&2
  exit 71
fi

printf 'ASTRION_ROOT=%s\n' "$root"
printf 'ASTRION_PORT=%s\n' "$port"
printf 'ASTRION_INVITE=%s\n' "$invite"
printf 'ASTRION_PID=%s\n' "$relay_pid"
wait "$relay_pid"
"""
).replace("__PROCESS_MATCH__", PROCESS_MATCH_PY)

CLEANUP_SCRIPT = r"""
set -eu
PATH="${PATH:-/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin}"
export PATH

if [ "$(id -un)" != "nobody" ]; then
  echo "refusing: cleanup must run as nobody" >&2
  exit 64
fi
command -v python3 >/dev/null 2>&1 || {
  echo "remote python3 is required for cleanup" >&2
  exit 69
}
python_bin=$(command -v python3)

root=__ROOT__
data=__DATA__
bin=__BIN__
pid=__PID__

case "$root" in
  /tmp/astrion-relay-adapter-*) ;;
  *)
    echo "refusing cleanup of an unexpected path" >&2
    exit 64
    ;;
esac

check_relay() {
  "$python_bin" - "$pid" "$bin" "$data" "$(id -u)" <<'PY'
__PROCESS_MATCH__
PY
}

if [ -z "$pid" ]; then
  echo "refusing cleanup without a verified PID" >&2
  exit 64
fi

if check_relay; then
  kill -TERM "$pid" 2>/dev/null || true
  i=0
  while [ "$i" -lt 50 ]; do
    if [ ! -e "/proc/$pid" ]; then
      break
    fi
    sleep 0.1
    i=$((i + 1))
  done
  if check_relay; then
    echo "relay stayed alive after SIGTERM; refusing SIGKILL" >&2
    exit 75
  else
    rc=$?
    if [ "$rc" -ne 3 ]; then
      echo "refusing cleanup: relay process changed during cleanup" >&2
      exit 76
    fi
  fi
else
  rc=$?
  if [ "$rc" -ne 3 ]; then
    echo "refusing cleanup: relay process does not match its data/binary" >&2
    exit 76
  fi
fi

rm -rf -- "$root"
test ! -e "$root"
""".replace("__PROCESS_MATCH__", PROCESS_MATCH_PY)


def new_run_id() -> str:
    return external.new_run_id()


def validate_target(target: str) -> str:
    if not target or target.startswith("-"):
        raise ValueError("--ssh-target must be a host or user@host, not an option")
    if any(character in target for character in "\r\n\t\0 "):
        raise ValueError("--ssh-target must not contain whitespace or control characters")
    return target


def ssh_options(args) -> list[str]:
    command = [
        "ssh",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "TCPKeepAlive=yes",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        "-o",
        "RequestTTY=no",
        "-o",
        "LogLevel=ERROR",
    ]
    if args.ssh_port:
        command += ["-p", str(args.ssh_port)]
    if args.ssh_known_hosts:
        command += ["-o", f"UserKnownHostsFile={args.ssh_known_hosts}"]
    return command


def drain_stdout(stream, lines: queue.Queue) -> None:
    try:
        for line in stream:
            lines.put(line)
    finally:
        lines.put(None)


def tail(path: Path, limit: int = 6000) -> str:
    try:
        return path.read_text(errors="replace")[-limit:]
    except OSError:
        return "<no log>"


def terminate_process(process: subprocess.Popen | None, timeout: float = 8.0) -> None:
    if process is None or process.poll() is not None:
        return
    try:
        process.terminate()
    except OSError:
        # The local command may already be gone or sandboxed against signals;
        # remote cleanup still must run through the independent SSH command.
        return
    try:
        process.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        try:
            process.kill()
        except OSError:
            pass
        try:
            process.wait(timeout=timeout)
        except (subprocess.TimeoutExpired, OSError):
            pass
    except OSError:
        # The local waiter may be gone; the independent remote cleanup below
        # still has to run.
        pass


def start_proxy(proxy: base.TlsProxy) -> None:
    """Start both proxy servers immediately after construction.

    ``TlsProxy.close`` calls ``shutdown()`` unconditionally, which hangs if the
    ``serve_forever`` thread was never started.  Start here, and close only
    processes that were actually started.
    """
    try:
        for thread in proxy.threads:
            thread.start()
    except BaseException:
        close_proxy(proxy)
        raise


def close_proxy(proxy: base.TlsProxy | None) -> None:
    if proxy is None:
        return
    for server, thread in zip((proxy.httpd4, proxy.httpd6), proxy.threads):
        if thread.ident is not None:
            try:
                server.shutdown()
            except Exception:
                pass
        try:
            server.server_close()
        except Exception:
            pass


def _relay_call(client, method: str, path: str, payload=None):
    try:
        return client.request(method, path, payload)
    except BaseException:
        raise RuntimeError(f"isolated Relay API {method} {path} failed") from None


def mint_normal_invite(
    origin: str,
    ca_file: Path,
    bootstrap_invite: str,
    run_id: str,
) -> str:
    """Use the bootstrap admin to mint a normal-account invite, then logout.

    No account name, password, or invite is printed or written.  The temporary
    admin account remains only inside the isolated Relay data directory, which
    is removed by the SSH cleanup.
    """
    admin = external.RelayClient(origin, ca_file)
    admin_name = f"bootstrap-{run_id}@test"
    password = secrets.token_urlsafe(24)
    result = ""
    failed = False
    try:
        registered = _relay_call(
            admin,
            "POST",
            "/api/account/password",
            {"name": admin_name, "password": password, "invite": bootstrap_invite},
        ).json()
        if registered.get("ok") is not True:
            failed = True
        else:
            profile = _relay_call(admin, "GET", "/api/me").json()
            if profile.get("admin") is not True:
                failed = True
            else:
                reply = _relay_call(admin, "POST", "/api/invites", {}).json()
                code = reply.get("code")
                if (
                    not isinstance(code, str)
                    or len(code) != 43
                    or re.fullmatch(r"[A-Za-z0-9_-]{43}", code) is None
                ):
                    failed = True
                else:
                    result = code
    except BaseException:
        failed = True
    finally:
        try:
            _relay_call(admin, "POST", "/api/account/logout", None)
        except BaseException:
            failed = True
    if failed or not result:
        raise RuntimeError("temporary bootstrap admin provisioning failed")
    return result


class RemoteRelaySession:
    def __init__(
        self,
        process: subprocess.Popen,
        root: str,
        port: int,
        invite: str,
        pid: int,
        log: Path,
        args,
    ):
        self.process = process
        self.root = root
        self.port = port
        self.invite = invite
        self.pid = pid
        self.log = log
        self.args = args

    @property
    def data(self) -> str:
        return f"{self.root}/data"

    def stop(self, cleanup_log: Path) -> None:
        # A failed local wait/terminate must never skip the independent remote
        # cleanup: the cleanup command is the authoritative non-root cleanup.
        try:
            terminate_process(self.process)
        except BaseException:
            pass
        cleanup_script = (
            CLEANUP_SCRIPT.replace("__ROOT__", shlex.quote(self.root))
            .replace("__DATA__", shlex.quote(self.data))
            .replace("__BIN__", shlex.quote(self.args.remote_relay_bin))
            .replace("__PID__", shlex.quote(str(self.pid)))
        )
        command = ssh_options(self.args) + [
            self.args.ssh_target,
            f"runuser -u {REMOTE_USER} -- bash -s",
        ]
        result = subprocess.run(
            command,
            input=cleanup_script,
            cwd=ROOT,
            stdin=None,
            capture_output=True,
            text=True,
            timeout=45,
        )
        cleanup_log.write_text(
            f"remote cleanup exit={result.returncode}\n{result.stdout}{result.stderr}\n",
            encoding="utf-8",
        )
        if result.returncode != 0:
            raise RuntimeError(
                f"remote Relay cleanup failed (exit {result.returncode})"
            )


def start_remote_relay(args, origin: str, run_id: str, log: Path) -> RemoteRelaySession:
    template = f"{REMOTE_TMP_PREFIX}{run_id}-XXXXXX"
    remote_command = (
        f"runuser -u {REMOTE_USER} -- bash -s -- "
        + " ".join(
            shlex.quote(value)
            for value in (
                args.remote_relay_bin,
                origin,
                template,
                str(args.remote_port),
            )
        )
    )
    command = ssh_options(args) + [args.ssh_target, remote_command]
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("wb") as error_log:
        process = subprocess.Popen(
            command,
            cwd=ROOT,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=error_log,
            text=True,
            bufsize=1,
        )
    values: dict[str, str] = {}
    try:
        assert process.stdin is not None
        process.stdin.write(REMOTE_SCRIPT)
        process.stdin.close()
        assert process.stdout is not None
        lines: queue.Queue = queue.Queue()
        threading.Thread(
            target=drain_stdout, args=(process.stdout, lines), daemon=True
        ).start()

        deadline = time.monotonic() + 30.0
        while len(values) < len(READY_KEYS):
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            try:
                line = lines.get(timeout=min(remaining, 0.5))
            except queue.Empty:
                continue
            if line is None:
                break
            line = line.strip()
            if not line:
                continue
            key, separator, value = line.partition("=")
            if separator and key in READY_KEYS:
                values[key] = value
        if len(values) != len(READY_KEYS):
            raise RuntimeError(
                "remote Relay session did not report readiness; "
                f"ssh log:\n{tail(log)}"
            )

        root = values["ASTRION_ROOT"]
        if not root.startswith(REMOTE_TMP_PREFIX) or ".." in root:
            raise RuntimeError("remote Relay reported an unexpected data path")
        try:
            port = int(values["ASTRION_PORT"])
            pid = int(values["ASTRION_PID"])
        except ValueError as error:
            raise RuntimeError("remote Relay reported invalid port/pid metadata") from error
        invite = values["ASTRION_INVITE"]
        if not (1 <= port <= 65535) or not (0 < pid < 2**31):
            raise RuntimeError("remote Relay reported out-of-range port/pid metadata")
        if len(invite) != 43:
            raise RuntimeError("remote Relay reported an invalid invite length")
        return RemoteRelaySession(process, root, port, invite, pid, log, args)
    except BaseException as error:
        terminate_process(process)
        # If the remote wrapper already reported its verified root/PID, run
        # the same non-root cleanup even on a failed start.  This covers a
        # readiness/validation failure after the remote Relay was created.
        root = values.get("ASTRION_ROOT", "")
        pid_text = values.get("ASTRION_PID", "")
        if root.startswith(REMOTE_TMP_PREFIX) and ".." not in root and pid_text:
            try:
                pid = int(pid_text)
                RemoteRelaySession(process, root, 0, "", pid, log, args).stop(
                    log.parent / "remote-relay-start-cleanup.log"
                )
            except BaseException as cleanup_error:
                raise RuntimeError(
                    "remote Relay start failed and its non-root cleanup also failed: "
                    f"{cleanup_error}"
                ) from error
        raise


def start_tunnel(args, local_port: int, remote_port: int, log: Path) -> subprocess.Popen:
    command = ssh_options(args) + [
        "-o",
        "ExitOnForwardFailure=yes",
        "-N",
        "-L",
        f"127.0.0.1:{local_port}:127.0.0.1:{remote_port}",
        args.ssh_target,
    ]
    log.parent.mkdir(parents=True, exist_ok=True)
    with log.open("wb") as output:
        process = subprocess.Popen(
            command,
            cwd=ROOT,
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    return process


def stop_process_quick(process: subprocess.Popen | None) -> None:
    terminate_process(process)


def self_check(args) -> int:
    validate_target(args.ssh_target)
    if not args.remote_relay_bin or any(c in args.remote_relay_bin for c in "\r\n\0"):
        raise AssertionError("--remote-relay-bin is invalid")
    if args.remote_port < 0 or args.remote_port > 65535:
        raise AssertionError("--remote-port must be 0 or 1..65535")
    if args.ssh_known_hosts and not Path(args.ssh_known_hosts).is_file():
        raise AssertionError(f"--ssh-known-hosts is not a file: {args.ssh_known_hosts}")
    if not shutil.which("ssh"):
        raise AssertionError("ssh is required")
    if not shutil.which("openssl"):
        raise AssertionError("openssl is required for the local test CA")
    if not args.host_binary.is_file() or not os.access(args.host_binary, os.X_OK):
        raise AssertionError(f"Host binary is missing or not executable: {args.host_binary}")
    if not callable(external.run_checks):
        raise AssertionError("remote_workspace_relay_adapter.run_checks is unavailable")
    if not callable(fixture.run_acceptance):
        raise AssertionError("remote_workspace_tool_e2e.run_acceptance is unavailable")
    options = ssh_options(args)
    if "StrictHostKeyChecking=yes" not in options or "BatchMode=yes" not in options:
        raise AssertionError("strict SSH host verification options are missing")
    print("self-check: ok")
    print("reuse: remote_workspace_relay_adapter.run_checks -> remote_workspace_tool_e2e")
    print("ssh target: " + args.ssh_target)
    print("remote relay: " + args.remote_relay_bin)
    print("remote wrapper: runuser -u nobody -- bash -s")
    print("ssh options: " + " ".join(options))
    print("remote data: fresh mktemp under " + REMOTE_TMP_PREFIX)
    print("local proxy: 127.0.0.1 TLS -> 127.0.0.1 SSH local forward -> remote loopback")
    return 0


def run(args, run_id: str) -> list[str]:
    fixture.TMP_ROOT.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="astrion-remote-deployed-", dir=fixture.TMP_ROOT))
    keep = args.keep
    report: list[str] = []
    body_error: BaseException | None = None
    cleanup_errors: list[str] = []
    proxy = None
    tunnel = None
    remote = None
    tls = None
    print(f"run_id: {run_id}", flush=True)
    print(f"isolated local root: {root}", flush=True)
    try:
        # Allocate the proxy port before the remote Relay starts, because the
        # deployed Relay must be configured with the exact HTTPS origin the
        # two Hosts will use.
        tls = base.TlsAuthority(root / "tls")
        local_tunnel_port = base.free_port()
        proxy = base.TlsProxy(tls, local_tunnel_port)
        # Start both proxy servers immediately: TlsProxy.close() calls
        # shutdown() and would block forever if serve_forever never started.
        start_proxy(proxy)
        origin = f"https://localhost:{proxy.port}"
        print(f"local TLS origin: {origin}", flush=True)

        remote = start_remote_relay(
            args, origin, run_id, root / "remote-relay-session.log"
        )
        print(
            f"remote Relay: ssh target={args.ssh_target} loopback_port={remote.port} "
            f"data={remote.root}",
            flush=True,
        )
        tunnel = start_tunnel(
            args, local_tunnel_port, remote.port, root / "ssh-tunnel.log"
        )
        base.wait_port(local_tunnel_port, tunnel, root / "ssh-tunnel.log")
        base.step(f"Local TLS proxy on https://localhost:{proxy.port} -> SSH tunnel")

        relay = external.RelayClient(origin, tls.ca_cert)
        normal_invite = mint_normal_invite(
            origin, tls.ca_cert, remote.invite, run_id
        )
        remote.invite = ""
        base.step("Bootstrap admin minted a normal-account invite and logged out")
        check_args = Namespace(ca_file=tls.ca_cert, wait_timeout=args.wait_timeout)
        evidence = external.run_checks(
            relay,
            run_id,
            f"rwx-{run_id}@test",
            secrets.token_urlsafe(24),
            normal_invite,
            root,
            args.host_binary,
            check_args,
        )
        normal_invite = ""
        report = [
            f"run_id={run_id}",
            f"relay_origin={origin}",
            "relay_transport=local-tls-proxy+ssh-local-forward",
            f"ssh_target={args.ssh_target}",
            f"remote_relay_bin={args.remote_relay_bin}",
            f"remote_relay_loopback_port={remote.port}",
            f"remote_relay_data={remote.root}",
            "remote_relay_user=nobody",
            "remote_relay_non_root=ok",
            "relay_bootstrap_admin_normal_invite=ok",
            "relay_bootstrap_admin_logout=ok",
            "ssh_strict_host_key=yes",
            "ssh_batch_mode=yes",
        ] + evidence
        report.append("result=PASS")
    except BaseException as error:
        body_error = error
        traceback.print_exc()
    finally:
        try:
            close_proxy(proxy)
        except BaseException:
            pass
        try:
            stop_process_quick(tunnel)
        except BaseException:
            pass
        if remote is not None:
            try:
                remote.stop(root / "remote-relay-cleanup.log")
            except BaseException as error:
                cleanup_errors.append(f"remote Relay cleanup failed: {error!r}")
        if not keep and not cleanup_errors:
            shutil.rmtree(root, ignore_errors=True)
        elif keep:
            print(f"kept isolated local root: {root}", flush=True)
        else:
            print(f"retained isolated local root after cleanup failure: {root}", flush=True)

    if cleanup_errors:
        raise RuntimeError("; ".join(cleanup_errors)) from body_error
    if body_error is not None:
        raise body_error
    report.append("remote_relay_instance_cleanup=ok")
    report.append("remote_relay_temp_data_cleanup=ok")
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-check", action="store_true", help="validate local prerequisites only")
    parser.add_argument(
        "--ssh-target",
        default=DEFAULT_SSH_TARGET,
        help="SSH host or user@host; must already be in known_hosts",
    )
    parser.add_argument("--ssh-port", type=int, default=None, help="SSH port (default: ssh config)")
    parser.add_argument(
        "--ssh-known-hosts",
        type=Path,
        default=None,
        help="known_hosts file; default uses the user's SSH configuration",
    )
    parser.add_argument(
        "--remote-relay-bin",
        default=DEFAULT_REMOTE_RELAY,
        help="deployed Relay binary on the remote host",
    )
    parser.add_argument(
        "--remote-port",
        type=int,
        default=0,
        help="remote loopback port; 0 asks the adapter to pick a free one",
    )
    parser.add_argument(
        "--host-binary",
        type=Path,
        default=DEFAULT_HOST_BINARY,
        help="local Host binary",
    )
    parser.add_argument("--run-id", default=None, help="lowercase run label")
    parser.add_argument("--wait-timeout", type=float, default=60.0)
    parser.add_argument("--evidence", type=Path, default=None)
    parser.add_argument("--keep", action="store_true", help="keep the local isolated root")
    args = parser.parse_args()

    args.host_binary = args.host_binary.expanduser().resolve()
    if args.ssh_known_hosts is not None:
        args.ssh_known_hosts = args.ssh_known_hosts.expanduser().resolve()
    if args.ssh_port is not None and not (1 <= args.ssh_port <= 65535):
        parser.error("--ssh-port must be 1..65535")
    if not (0 <= args.remote_port <= 65535):
        parser.error("--remote-port must be 0 or 1..65535")
    if not args.remote_relay_bin:
        parser.error("--remote-relay-bin must not be empty")
    try:
        validate_target(args.ssh_target)
    except ValueError as error:
        parser.error(str(error))
    if args.wait_timeout <= 0:
        parser.error("--wait-timeout must be positive")
    run_id = (args.run_id or new_run_id()).lower()
    if not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,39}", run_id):
        parser.error("--run-id must match [a-z0-9][a-z0-9-]{0,39}")

    if args.self_check:
        return self_check(args)

    try:
        report = run(args, run_id)
    except BaseException:
        return 1
    if args.evidence:
        target = Path(str(args.evidence).format(run_id=run_id))
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text("\n".join(report) + "\n", encoding="utf-8")
        print(f"evidence: {target}", flush=True)
    print("\n".join(report), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
