#!/bin/bash
# Simulator-only. Each package uses the same kernel, plugin binaries and fixture.
set -euo pipefail
sim=${SIMULATOR_ID:?Use the dedicated Astrion test simulator}
root="$PWD/mobile/build/thread-split49"
metrics="$PWD/mobile/build/model-layers"
export UI_DERIVED="${UI_DERIVED:-$metrics/ui-overlap}"
suite="$PWD/test/2026-12-29_MobileModelLayers"
bundle=com.cyjai.astrion.astrionMobile
xcrun simctl list devices booted -j | python3 -B -c '
import json,sys
assert any(d["udid"] == sys.argv[1] and d["name"] == "AstrionMobileTests"
           for group in json.load(sys.stdin)["devices"].values() for d in group)
' "$sim"
for group in "$@"; do
  case "$group" in
    merged*) variant=merged; expected=1 ;;
    split*) variant=split; expected=0 ;;
    *) exit 2 ;;
  esac
  log="$root/$group"
  mkdir "$log"
  xcrun simctl install "$sim" "$root/$variant/Runner.app"
  data=$(xcrun simctl get_app_container "$sim" "$bundle" data)
  report="$data/tmp/thread-split.txt"
  printf 'pending\n' >"$report"
  xcrun simctl launch --terminate-running-process --stdout="$log/stdout" --stderr="$log/stderr" "$sim" "$bundle"
  for i in {1..100}; do
    if grep -q '^startup=' "$report"; then break; fi
    sleep .15
  done
  cp "$report" "$log/thread.txt"
  echo "$group $(cat "$log/thread.txt")"
  grep -qx "startup=$expected frame=$expected timer=$expected" "$log/thread.txt" || { tail -20 "$log/stdout" "$log/stderr"; exit 1; }
  bash "$suite/sample.sh" "thread49-$group" toolbar >"$log/test.log" 2>&1 || { tail -18 "$log/test.log"; exit 1; }
  python3 -B "$suite/measure.py" handoff "$metrics/thread49-$group/events.txt"
  grep 'frame_step=' "$log/test.log" | cut -c1-55
done
