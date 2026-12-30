#!/usr/bin/env bash
# System installation entry point. Resource downloads and builds run as the target user.
set -euo pipefail
root_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
user="${SUDO_USER:-}"
browser=1
sandbox=1
selected_browser_only=0
selected_skip_browser=0
dry_run=0
status=0
while (($#)); do
  case "$1" in
    --user) (($# >= 2)) || { echo '--user requires an account' >&2; exit 2; }; user="$2"; shift 2 ;;
    --browser) selected_browser_only=1; sandbox=0; shift ;;
    --skip-browser) selected_skip_browser=1; browser=0; shift ;;
    --dry-run) dry_run=1; shift ;;
    --status) status=1; shift ;;
    -h|--help) printf '%s\n' 'Usage: sudo bash scripts/setup-linux.sh [--user USER] [--browser | --skip-browser] [--dry-run | --status]'; exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done
if ((selected_browser_only && selected_skip_browser)); then
  echo '--browser and --skip-browser cannot be combined.' >&2
  exit 2
fi
if [[ -z "$user" && $(id -u) != 0 ]]; then user="$(id -un)"; fi
[[ -n "$user" ]] || { echo 'Specify an ordinary account using --user.' >&2; exit 2; }
uid="$(id -u -- "$user")" || exit 2
[[ "$uid" =~ ^[0-9]+$ && "$uid" != 0 ]] || { echo 'The target must be an ordinary user.' >&2; exit 2; }
if ((status)); then
  result=0
  if ((sandbox)); then bash "$root_dir/scripts/setup-linux-sandbox.sh" --status || result=1; fi
  if ((browser)); then bash "$root_dir/scripts/linux-browser/install.sh" --status "$user" "$uid" "$root_dir" || result=1; fi
  exit "$result"
fi
if ((dry_run)); then
  printf 'Target account: %s (uid %s)\n' "$user" "$uid"
  if ((sandbox)); then printf '%s\n' 'Would install the existing Linux sandbox.'; fi
  if ((browser)); then bash "$root_dir/scripts/linux-browser/install.sh" --dry-run "$user" "$uid" "$root_dir"; fi
  exit
fi
[[ $(id -u) == 0 ]] || { echo 'Run installation with sudo.' >&2; exit 1; }
if ((sandbox)); then bash "$root_dir/scripts/setup-linux-sandbox.sh" --user "$user"; fi
if ((browser)); then bash "$root_dir/scripts/linux-browser/install.sh" --install "$user" "$uid" "$root_dir"; fi
