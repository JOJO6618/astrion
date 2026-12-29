#!/bin/bash
# From mobile/, pass a dedicated booted simulator and an existing debug Runner.app.
set -eu
sim=${1:?simulator UDID}
source_app=${2:?simulator Debug Runner.app}
probe=$(dirname "$0")/scroll_probe.dart
bundle=com.cyjai.astrion.astrionMobile
out=$(mktemp -d "$PWD/build/settings-scroll.XXXXXX")
echo "$out"
app="$out/Runner.app"
flutter_root=${FLUTTER_ROOT:-$(dirname "$(dirname "$(command -v flutter)")")}
dart="$flutter_root/bin/cache/dart-sdk/bin"
ditto "$source_app" "$app"
"$dart/dartaotruntime" "$dart/snapshots/frontend_server_aot.dart.snapshot" \
  --sdk-root "$flutter_root/bin/cache/artifacts/engine/common/flutter_patched_sdk/" \
  --target=flutter --no-print-incremental-dependencies \
  --packages "${PROBE_PACKAGES:-$PWD/.dart_tool/package_config.json}" \
  --output-dill "$app/Frameworks/App.framework/flutter_assets/kernel_blob.bin" \
  --no-link-platform --filesystem-scheme org-dartlang-root "$probe" >"$out/compile.log" 2>&1 || { tail -20 "$out/compile.log"; exit 1; }
codesign --force --deep --sign - "$app" 2>"$out/sign.log"
xcrun simctl install "$sim" "$app"
xcrun simctl launch --terminate-running-process --stdout="$out/out" --stderr="$out/err" "$sim" "$bundle"
report=$(xcrun simctl get_app_container "$sim" "$bundle" data)/tmp/settings-scroll.txt
for i in {1..45}; do
  sleep 1
  if [[ "$report" -nt "$out/compile.log" ]] && grep -qs '^done' "$report"; then
    cp "$report" "$out/results.txt"
    cat "$out/results.txt"
    exit 0
  fi
done
tail -20 "$out/err"
exit 1
