#!/usr/bin/env bash
set -euo pipefail
mode="$1" user="$2" uid="$3" root_dir="$4"
base=/usr/local/libexec/astrion-browser
config="/etc/astrion-browser/$uid"
state="/var/lib/astrion-browser-$uid"
socket="astrion-browser-$uid.socket"
service="astrion-browser-$uid.service"
if [[ "$mode" == --dry-run ]]; then
  printf 'Would install Chrome at %s/chrome-linux64/chrome and vault socket at /run/astrion-browser-%s/vault.sock\n' "$base" "$uid"
  printf '%s\n' 'Would install system dependencies, an AppArmor profile, and per-user systemd socket and service.'
  exit
fi
if [[ "$mode" == --status ]]; then
  result=0
  paths=("$base/chrome-linux64/chrome" "$base/astrion-browser-vault" "$base/chrome-version" "/run/astrion-browser-$uid/vault.sock")
  if ((EUID == 0)); then paths+=("$config/vault-key.cred" "$state/vault.sqlite3" "$state/vault.initialized"); fi
  for path in "${paths[@]}"; do
    if [[ -e "$path" ]]; then printf 'OK: %s\n' "$path"; else printf 'MISSING: %s\n' "$path"; result=1; fi
  done
  if command -v systemctl >/dev/null && systemctl is-active --quiet "$socket"; then
    printf 'OK: %s active\n' "$socket"
  else printf 'MISSING: %s inactive\n' "$socket"; result=1; fi
  exit "$result"
fi
[[ "$mode" == --install && $(id -u) == 0 ]] || exit 2
[[ $(id -u -- "$user") == "$uid" && "$uid" =~ ^[1-9][0-9]*$ ]] || exit 2
[[ $(uname -m) == x86_64 && -d /run/systemd/system ]] || { echo 'Requires x86_64 and systemd.' >&2; exit 1; }
# The supported package names and AppArmor policy are specific to Noble.
if ! (source /etc/os-release; [[ $ID == ubuntu && $VERSION_ID == 24.04 ]]); then
  echo 'Browser installation currently supports Ubuntu 24.04.' >&2; exit 1
fi
exec 9>/run/astrion-browser-install.lock
flock -n 9 || { echo 'Browser installation is already running.' >&2; exit 1; }
# Refuse to silently replace a key or create a fresh empty store after an incomplete install.
if [[ -e "$config/vault-key.cred" && ! -d "$state" ]] || [[ ! -e "$config/vault-key.cred" && -e "$state" ]]; then
  echo 'Vault key and state directory do not match. Restore the missing original before continuing.' >&2
  exit 1
fi
if [[ -e "$config/vault-key.cred" && ( ! -f "$state/vault.sqlite3" || ! -f "$state/vault.initialized" ) ]]; then
  if [[ ! -f "$config/initializing" || -e "$state/vault.sqlite3" || -e "$state/vault.initialized" ]]; then
    echo 'The existing vault database or initialization marker is missing. Restore both before continuing.' >&2
    exit 1
  fi
fi
[[ -f "$root_dir/scripts/chrome-linux.json" ]] || { echo 'Pinned Chrome manifest is missing.' >&2; exit 1; }
[[ -f "$root_dir/backend-rust/target/release/astrion-browser-vault" && ! -L "$root_dir/backend-rust/target/release/astrion-browser-vault" ]] || {
  echo 'Build the vault as the ordinary user first: cargo build --locked --release --manifest-path backend-rust/Cargo.toml' >&2; exit 1;
}
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y apparmor apparmor-utils systemd python3 ca-certificates fonts-liberation fonts-noto-cjk \
  libasound2t64 libatk-bridge2.0-0t64 libatk1.0-0t64 libatspi2.0-0t64 libcups2t64 \
  libdbus-1-3 libdrm2 libgbm1 libglib2.0-0t64 libnspr4 libnss3 libx11-6 libxcb1 \
  libxcomposite1 libxdamage1 libxext6 libxfixes3 libxkbcommon0 libxrandr2
command -v systemd-creds >/dev/null || { echo 'systemd-creds is required.' >&2; exit 1; }
install -d -o root -g root -m 0755 "$base"
staging="$(mktemp -d "$base/.install.XXXXXXXX")"
cleanup() {
  local result=$?
  if ((result == 0)); then
    rm -rf -- "$staging"
  else
    printf 'Installation failed; root-only recovery files retained at %s\n' "$staging" >&2
  fi
}
trap cleanup EXIT
# The preparation script is never run as root, and stdout contains only the ZIP path.
home_dir="$(getent passwd "$user" | cut -d: -f6)"
archive="$(runuser -u "$user" -- env HOME="$home_dir" ASTRION_CHROME_SOURCE="${ASTRION_CHROME_SOURCE:-}" \
  ASTRION_CHROME_URL="${ASTRION_CHROME_URL:-}" "${ASTRION_BROWSER_NODE:-node}" "$root_dir/scripts/prepare-linux-browser.mjs")"
[[ "$archive" == /* && "$archive" != *$'\n'* ]] || { echo 'Invalid Chrome archive path.' >&2; exit 1; }
version="$(python3 "$root_dir/scripts/linux-browser/unpack.py" "$archive" "$root_dir/scripts/chrome-linux.json" "$staging")"
# Avoid following a substituted symlink when copying the user-built service.
python3 - "$root_dir/backend-rust/target/release/astrion-browser-vault" "$staging/vault" <<'PY'
import os, shutil, stat, sys
fd = os.open(sys.argv[1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
with os.fdopen(fd, 'rb') as source:
    if not stat.S_ISREG(os.fstat(source.fileno()).st_mode):
        raise ValueError('Vault binary must be a regular file')
    with open(sys.argv[2], 'xb') as target:
        shutil.copyfileobj(source, target)
os.chmod(sys.argv[2], 0o755)
PY
install -d -o root -g root -m 0700 "$config"
if [[ ! -e "$config/vault-key.cred" ]]; then
  (umask 077; head -c 32 /dev/urandom | systemd-creds encrypt --name=vault-key - "$staging/vault-key.cred")
  touch "$config/initializing"
  install -d -o root -g root -m 0700 "$state"
  install -o root -g root -m 0600 "$staging/vault-key.cred" "$config/vault-key.cred"
fi
[[ ! -f "$base/astrion-browser-vault" ]] || cp -p -- "$base/astrion-browser-vault" "$staging/previous-vault"
[[ ! -f "$base/chrome-version" ]] || cp -p -- "$base/chrome-version" "$staging/previous-version"
install -o root -g root -m 0755 "$staging/vault" "$base/astrion-browser-vault.new"
# Keep a copy of the previous browser until the replacement is in place.
if [[ -e "$base/chrome-linux64" ]]; then mv -T "$base/chrome-linux64" "$staging/previous-chrome"; fi
if ! mv -T "$staging/contents/chrome-linux64" "$base/chrome-linux64"; then
  [[ ! -e "$staging/previous-chrome" ]] || mv -T "$staging/previous-chrome" "$base/chrome-linux64"
  exit 1
fi
mv -T "$base/astrion-browser-vault.new" "$base/astrion-browser-vault"
printf '%s\n' "$version" > "$staging/chrome-version"
install -o root -g root -m 0644 "$staging/chrome-version" "$base/chrome-version"
cat > /etc/apparmor.d/astrion-browser-chrome <<'EOF'
abi <abi/4.0>,
include <tunables/global>
profile astrion-browser-chrome /usr/local/libexec/astrion-browser/chrome-linux64/chrome flags=(unconfined) {
  userns,
}
EOF
apparmor_parser -r /etc/apparmor.d/astrion-browser-chrome
cat > "/etc/tmpfiles.d/astrion-browser-$uid.conf" <<EOF
d /run/astrion-browser-$uid 0755 root root -
EOF
cat > "/etc/systemd/system/$socket" <<EOF
[Unit]
Description=Astrion browser vault socket for uid $uid
[Socket]
ListenStream=/run/astrion-browser-$uid/vault.sock
SocketUser=$uid
SocketGroup=0
SocketMode=0600
Accept=no
Service=$service
[Install]
WantedBy=sockets.target
EOF
cat > "/etc/systemd/system/$service" <<EOF
[Unit]
Description=Astrion browser vault for uid $uid
Requires=$socket
After=$socket
[Service]
DynamicUser=yes
StateDirectory=astrion-browser-$uid
StateDirectoryMode=0700
LoadCredentialEncrypted=vault-key:$config/vault-key.cred
ExecStart=$base/astrion-browser-vault
NoNewPrivileges=yes
PrivateTmp=yes
ProtectSystem=strict
ProtectHome=yes
EOF
systemd-tmpfiles --create "/etc/tmpfiles.d/astrion-browser-$uid.conf"
systemctl daemon-reload
systemctl enable --now "$socket"
systemctl try-restart "$service"
# Trigger socket activation and verify that the key and persistent database open.
python3 - "$uid" <<'PYHEALTH'
import json, socket, sys
with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
    s.settimeout(15)
    s.connect('/run/astrion-browser-' + sys.argv[1] + '/vault.sock')
    s.sendall(b'{"action":"settings"}\n')
    response = bytearray()
    while not response.endswith(b'\n') and len(response) < 65536:
        chunk = s.recv(4096)
        if not chunk:
            break
        response.extend(chunk)
    if not json.loads(response).get('success'):
        raise RuntimeError('Vault health check failed')
PYHEALTH
rm -f -- "$config/initializing"
printf 'Installed Chrome %s and browser vault for %s (uid %s).\n' "$version" "$user" "$uid"
