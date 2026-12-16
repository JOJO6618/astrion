#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
native=../../desktop-electron/native/speech
cache=../../desktop-electron/.cache
app="$cache/SpeechPauseCheck.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
cat > "$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.cyjai.astrion.speechpausecheck</string>
  <key>CFBundleName</key><string>SpeechPauseCheck</string>
  <key>CFBundleDisplayName</key><string>听写停顿测试</string>
  <key>CFBundleExecutable</key><string>SpeechPauseCheck</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSUIElement</key><true/>
  <key>NSSpeechRecognitionUsageDescription</key><string>仅在本机转写随附的合成普通话样本，验证停顿后能否保留文字。不录音。</string>
</dict></plist>
PLIST
say -v Tingting -o "$app/Resources/sample.aiff" '先检查后端。[[slnc 3000]]暂时不要修改代码。[[slnc 2500]]最后检查前端。'
swiftc -swift-version 5 -module-cache-path "$cache/speech-modules" main.swift "$native/Transcript.swift" -o "$app/MacOS/SpeechPauseCheck"
codesign --force --sign - "$app/.."
