#!/bin/bash
# Run on the dedicated simulator with thread_probe.dart already installed.
set -euo pipefail
sim=${SIMULATOR_ID:?Use AstrionMobileTests}
[[ ${1:-} =~ ^[a-zA-Z0-9_-]+$ ]] || exit 2
xcrun simctl list devices booted -j | python3 -B -c '
import sys,json
assert any(d["name"] == "AstrionMobileTests" and d["udid"] == sys.argv[1]
           for group in json.load(sys.stdin)["devices"].values() for d in group)
' "$sim"
bundle=com.cyjai.astrion.astrionMobile
app=$(xcrun simctl get_app_container "$sim" "$bundle" app)
grep -aFq 'thread-split.txt' "$app/Frameworks/App.framework/flutter_assets/kernel_blob.bin"
root="$PWD/mobile/build/thread-split49/$1"
mkdir "$root"
xcrun simctl ui "$sim" appearance light
args=(-project mobile/build/ToolbarOnly.xcodeproj -scheme NativeMenuUITests
  -destination "platform=iOS Simulator,id=$sim" -parallel-testing-enabled NO
  -derivedDataPath "$PWD/mobile/build/model-layers/ui-first-frame")
xcodebuild "${args[@]}" build-for-testing >"$root/build.log" 2>&1 || { tail -15 "$root/build.log"; exit 1; }
stop_recording() {
  if [[ -n ${recorder:-} ]]; then
    kill -INT "$recorder" 2>/dev/null || true
    wait "$recorder" || true
    recorder=''
  fi
}
trap stop_recording EXIT
for kind in Menu Composer; do
  out="$root/$kind"
  mkdir "$out"
  method="testModel${kind}First"
  xcrun simctl io "$sim" recordVideo --codec=h264 "$out/sample.mp4" >"$out/record.log" 2>&1 &
  recorder=$!
  xcodebuild "${args[@]}" -only-testing:"NativeMenuUITests/ToolbarOnly/$method" test-without-building >"$out/ui.log" 2>&1 || { grep -E 'error:|failed' "$out/ui.log" | head -6; exit 1; }
  stop_recording
  grep -F "ToolbarOnly $method]' passed" "$out/ui.log"
  data=$(xcrun simctl get_app_container "$sim" "$bundle" data)
  cp "$data/tmp/entry-frame.txt" "$out/events.txt"
  grep -E '^menu | firstMs=' "$out/events.txt"
  test "$(grep -c ' firstMs=' "$out/events.txt")" = 4
  test "$(grep -c '^menu ' "$out/events.txt")" = 2
done
