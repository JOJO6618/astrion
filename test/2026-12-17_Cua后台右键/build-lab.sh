#!/bin/bash
# Run from the Astrion worktree. Use an extracted Cua source copy, never an installed app.
set -euo pipefail
root=_experiments/cu-menu-lab
lab="$PWD/$root"
tests=test/2026-12-17_Cua后台右键
rust=libs/cua-driver/rust
patch_file="$tests/cua-0.76.3-lab.patch"
export CARGO_BUILD_JOBS=5 CARGO_PROFILE_DEV_DEBUG=0
if [[ -d "$lab/build-cache/registry" ]]; then export CARGO_HOME="$lab/build-cache"; fi
case "${1:-}" in
  fixtures)
    bin="$lab/MenuLab.app/Contents/MacOS"
    mkdir -p "$bin"
    for name in MenuLab FrontProbe WordProbe FocusMeter SystemClick; do
      dst="$lab/$name"
      if [[ "$name" == MenuLab ]]; then dst="$bin/$name"; fi
      swiftc -swift-version 5 -module-cache-path "$lab/swift-cache" "$tests/$name.swift" -o "$dst"
    done
    if [[ ! -f "$bin/../Info.plist" ]]; then
      plutil -create xml1 "$bin/../Info.plist"
      plutil -insert CFBundleIdentifier -string org.astrion.test.MenuLab "$bin/../Info.plist"
      plutil -insert CFBundleExecutable -string MenuLab "$bin/../Info.plist"
      plutil -insert CFBundlePackageType -string APPL "$bin/../Info.plist"
      plutil -insert LSUIElement -bool YES "$bin/../Info.plist"
    fi
    plutil -lint "$bin/../Info.plist"
    ;;
  base|experiment)
    if [[ "$1" == base ]]; then
      git apply --check --directory="$root/src" "$patch_file"
    else
      test -x "$lab/cua-driver-base"
      if git apply --check --directory="$root/src" "$patch_file" 2>/dev/null; then
        git apply --directory="$root/src" "$patch_file"
      else
        git apply --reverse --check --directory="$root/src" "$patch_file"
      fi
    fi
    cd "$root/src/$rust"
    cargo +stable build --locked --offline -p cua-driver --bin cua-driver
    cp target/debug/cua-driver "$lab/cua-driver-$1"
    shasum -a 256 "$lab/cua-driver-$1"
    if [[ "$1" == experiment ]]; then
      for filter in key_focus_guard menu_raise; do
        cargo +stable test --locked --offline -p platform-macos --lib "$filter" -- --test-threads=1
      done
    fi
    ;;
  *) echo 'Usage: build-lab.sh fixtures|base|experiment' >&2; exit 2 ;;
esac
