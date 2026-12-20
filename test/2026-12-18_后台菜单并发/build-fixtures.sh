#!/bin/bash
# Build local fixtures only. Run from the root of a clean Astrion checkout.
set -euo pipefail
here=test/2026-12-18_后台菜单并发
old=test/2026-12-17_Cua后台右键
lab=_experiments/cu-menu-lab
out=_experiments/cu-menu-matrix
variant=${1:-regular}
[[ "$variant" == regular || "$variant" == accessory ]]
# An optional output suffix allows a compile-only check without touching live fixtures.
if [[ -n ${2:-} ]]; then
  [[ "$2" =~ ^[a-z0-9-]+$ ]]
  out="_experiments/cu-menu-build-$2"
else
  test ! -e "$lab/MenuLab417.rtf" && test ! -e "$out/Matrix.app" || { echo 'Use a fresh fixture directory.' >&2; exit 1; }
  bash "$old/build-lab.sh" fixtures
  cp -n "$old/MenuLab417.rtf" "$lab/MenuLab417.rtf"
fi
bin="$out/Matrix.app/Contents/MacOS"
test ! -e "$bin/Matrix"
mkdir -p "$bin" "$out/swift-cache"
cp -n "$here/Matrix.swift" "$old/SystemClick.swift" "$out/"
git apply --directory="$out" "$here/system-click.patch"
if [[ "$variant" == regular ]]; then
  git apply --directory="$out" "$here/fixture-variants.patch"
fi
function compile_menu_fixture() {
  swiftc -swift-version 5 -module-cache-path "$out/swift-cache" "$1" -o "$2"
}
compile_menu_fixture "$out/Matrix.swift" "$bin/Matrix"
compile_menu_fixture "$out/SystemClick.swift" "$out/SystemClick"
for name in Monitor KeySample ReturnFocus; do
  compile_menu_fixture "$here/$name.swift" "$out/$name"
done
info="$out/Matrix.app/Contents/Info.plist"
plutil -create xml1 "$info"
plutil -insert CFBundleIdentifier -string org.astrion.test.MenuLab "$info"
plutil -insert CFBundleExecutable -string Matrix "$info"
plutil -insert CFBundlePackageType -string APPL "$info"
plutil -insert LSUIElement -bool YES "$info"
plutil -lint "$info"
