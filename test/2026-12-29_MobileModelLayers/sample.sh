#!/bin/bash
# Run from the worktree root after installing the menu probe. No device builds.
set -euo pipefail
sim=${SIMULATOR_ID:?Select the dedicated iOS simulator}
xcrun simctl list devices booted -j | python3 -B -c '
import json, sys
devices = json.load(sys.stdin)["devices"]
if not any(d["udid"] == sys.argv[1] and d["name"].startswith("Astrion")
           for group in devices.values() for d in group):
    sys.exit("Use a booted Astrion test simulator")
' "$sim"
root="$PWD/mobile/build/model-layers"
out="$root/${1:?Use a unique sample label}"
mkdir "$out"
bundle=com.cyjai.astrion.astrionMobile
suite="$PWD/test/2026-12-29_MobileModelLayers"
xcrun simctl ui "$sim" appearance light
if [[ $2 == locked || $2 == editable ]]; then
  data=$(xcrun simctl get_app_container "$sim" "$bundle" data)
  echo "$2" >"$data/tmp/model-panel-once"
  xcrun simctl launch --terminate-running-process --stdout="$out/stdout" --stderr="$out/stderr" "$sim" "$bundle"
  report="$data/tmp/model-layers.txt"
  sleep 2
  for ((i=0; i<100; i++)); do
    if grep -qs '^settled' "$report"; then break; fi
    sleep .15
  done
  grep -q '^settled' "$report" || { tail -30 "$out/stdout" "$out/stderr"; exit 1; }
  xcrun simctl io "$sim" screenshot "$out/panel.png"
  sleep 6
  cp "$report" "$out/panel.txt"
  tail -6 "$out/panel.txt"
  python3 -B "$suite/measure.py" labels "$out/panel.png"
  grep -q '^stable=true' "$out/panel.txt"
  exit 0
fi
case "$2" in
  toolbar) method=testToolbarSheetTransitions ;;
  settings) method=testSettingsFromToolbarAndSidebar ;;
  controls) method=testModelControls ;;
  cancel) method=testComposerModelAfterToolbarDismissal ;;
  *) exit 1 ;;
esac
if [[ $2 == toolbar || $2 == settings ]]; then
  xcrun simctl io "$sim" recordVideo --codec=h264 "$out/sample.mp4" >"$out/record.log" 2>&1 &
  recorder=$!
  stop_recording() { kill -INT "$recorder" 2>/dev/null || true; wait "$recorder" || true; }
  trap stop_recording EXIT
fi
xcodebuild -project mobile/build/NativeMenuUITests.xcodeproj -scheme NativeMenuUITests \
  -destination "platform=iOS Simulator,id=$sim" -derivedDataPath "${UI_DERIVED:-$root/ui}" \
  -parallel-testing-enabled NO -only-testing:"NativeMenuUITests/GlassInteractions/$method" \
  test-without-building >"$out/ui.log" 2>&1 || { tail -30 "$out/ui.log"; exit 1; }
grep -Fq "GlassInteractions $method]' passed" "$out/ui.log" || { tail -20 "$out/ui.log"; exit 1; }
if [[ -n ${recorder:-} ]]; then stop_recording; trap - EXIT; fi
tail -9 "$out/ui.log"
report="$(xcrun simctl get_app_container "$sim" "$bundle" data)/tmp/entry-frame.txt"
cp "$report" "$out/events.txt"
# In the cancellation test the next sheet comes from a direct composer tap.
# Its timing must never be attributed to the earlier cancelled command.
if [[ $2 == toolbar || $2 == settings ]]; then
  python3 -B "$suite/measure.py" times "$out/events.txt"
fi
if [[ $2 == toolbar ]]; then python3 -B "$suite/measure.py" video "$out/sample.mp4"; fi
